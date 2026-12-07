//! The browser's shared model: both panels' state, the loader that fills them and the persisted
//! layout and locations, behind one cheap-to-clone handle (`BrowseStore`) the phase 3b views hold.
//!
//! Public API for the views:
//! - read: `read(|state| ..)` (no copy), `snapshot()`, `version()`;
//! - change: `update(|state| ..)` for every pure action of `BrowseState` (selection, cursor, sort,
//!   marks, active panel, buckets), `set_split_ratio` / `set_column_width` / `reset_column_width`
//!   (clamped and persisted);
//! - load: `open_path`, `open_source`, `open_location`, `reload_panel`, `load_more`, `load_all`,
//!   `enter_dir`, `go_up`, `open_row_at`, `go_to_location`, `recents_for`;
//! - session: `choose_default_profile`, `load_profile_buckets`, `restore_local_panels`,
//!   `restore_server_panels`, `lock`;
//! - lifecycle: `set_listener` (called after every change, outside the lock: call `cx.notify`),
//!   `tick` (call about every 250 ms: writes the delayed saves), `shutdown` (flush on exit).
//!
//! Loads are async and never hold the lock across an await; a response that arrives after the panel
//! moved on (another source, request or profile) is dropped.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use s3_commander_core::unlock_throttle::{Clock, SystemClock};

use super::browse_api::BrowseApi;
use super::browse_state::BrowseState;
use super::last_location::LocationSaver;
use super::location_memory::{LocationMemory, Memory, PendingWrite};
use super::panel_columns::{ColumnKey, save_columns};
use super::panel_split::save_split;
use super::prefs_store::PrefsStore;
use super::types::Side;

pub type ChangeListener = Arc<dyn Fn() + Send + Sync>;

pub(super) struct Core {
    pub(super) state: BrowseState,
    /// Newest request number per panel; an older response is stale.
    pub(super) requests: [u64; 2],
    pub(super) saver: LocationSaver,
    /// The user's home directory once known ("" until then).
    pub(super) home: String,
}

pub(super) struct Inner {
    pub(super) core: Mutex<Core>,
    pub(super) api: Arc<dyn BrowseApi>,
    prefs: Arc<dyn PrefsStore>,
    clock: Arc<dyn Clock + Send + Sync>,
    listener: Mutex<Option<ChangeListener>>,
    version: AtomicU64,
}

#[derive(Clone)]
pub struct BrowseStore {
    pub(super) inner: Arc<Inner>,
}

pub(super) fn side_index(side: Side) -> usize {
    usize::from(side == Side::Right)
}

impl BrowseStore {
    pub fn new(api: Arc<dyn BrowseApi>, prefs: Arc<dyn PrefsStore>) -> Self {
        Self::with_clock(api, prefs, Arc::new(SystemClock))
    }

    /// Like `new` with an injectable clock (the delayed saves run on it).
    pub fn with_clock(api: Arc<dyn BrowseApi>, prefs: Arc<dyn PrefsStore>, clock: Arc<dyn Clock + Send + Sync>) -> Self {
        let state = BrowseState::initial(prefs.as_ref());
        let saver = LocationSaver::new(LocationMemory::new(prefs.clone()), &state);
        let core = Core { state, requests: [0, 0], saver, home: String::new() };
        Self { inner: Arc::new(Inner { core: Mutex::new(core), api, prefs, clock, listener: Mutex::new(None), version: AtomicU64::new(0) }) }
    }

    pub(super) fn core(&self) -> MutexGuard<'_, Core> {
        self.inner.core.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn now(&self) -> u64 {
        self.inner.clock.now_ms()
    }

    /// Calls `listener` after every change; replaces an earlier one.
    pub fn set_listener(&self, listener: ChangeListener) {
        *self.inner.listener.lock().unwrap_or_else(PoisonError::into_inner) = Some(listener);
    }

    /// Counts the changes so far.
    pub fn version(&self) -> u64 {
        self.inner.version.load(Ordering::SeqCst)
    }

    pub(super) fn changed(&self) {
        self.inner.version.fetch_add(1, Ordering::SeqCst);
        let listener = self.inner.listener.lock().unwrap_or_else(PoisonError::into_inner).clone();
        if let Some(listener) = listener {
            listener();
        }
    }

    /// Reads the state without copying it. Do not call the store from inside `f`.
    pub fn read<R>(&self, f: impl FnOnce(&BrowseState) -> R) -> R {
        f(&self.core().state)
    }

    pub fn snapshot(&self) -> BrowseState {
        self.read(BrowseState::clone)
    }

    /// Changes the state; the saved locations and the listeners follow. Do not call the store from inside `f`.
    pub fn update<R>(&self, f: impl FnOnce(&mut BrowseState) -> R) -> R {
        let now = self.now();
        let result = {
            let mut guard = self.core();
            let core = &mut *guard;
            let result = f(&mut core.state);
            core.saver.observe(&core.state, now);
            result
        };
        self.changed();
        result
    }

    /// Like `update`, but only while `holds` is true under the same lock; false when it did not apply.
    pub(super) fn apply_if(&self, holds: impl FnOnce(&Core) -> bool, f: impl FnOnce(&mut BrowseState)) -> bool {
        let now = self.now();
        let applied = {
            let mut guard = self.core();
            let core = &mut *guard;
            let applies = holds(core);
            if applies {
                f(&mut core.state);
                core.saver.observe(&core.state, now);
            }
            applies
        };
        if applied {
            self.changed();
        }
        applied
    }

    /// Changes the remembered locations (recents and the like); saved a moment later by `tick`.
    pub fn remember(&self, change: impl FnOnce(Memory) -> Memory) {
        let now = self.now();
        self.core().saver.memory().update(change, now);
    }

    /// Writes what is due: call about every 250 ms.
    pub fn tick(&self) {
        let now = self.now();
        let writes = {
            let mut guard = self.core();
            let core = &mut *guard;
            core.saver.poll_writes(&core.state, now)
        };
        writes.into_iter().for_each(PendingWrite::run); // disk access outside the lock
    }

    /// Stops watching and writes everything pending (on exit).
    pub fn shutdown(&self) {
        let writes = {
            let mut guard = self.core();
            let core = &mut *guard;
            core.saver.stop_writes(&core.state)
        };
        writes.into_iter().for_each(PendingWrite::run);
    }

    /// Lock: the server side and the profile go, Local stays.
    pub fn lock(&self) {
        self.update(BrowseState::lock);
    }

    /// Clamps, stores and persists the left panel's share of the width; returns the stored ratio.
    pub fn set_split_ratio(&self, ratio: f64) -> f64 {
        let stored = self.update(|state| state.set_split_ratio(ratio));
        save_split(self.inner.prefs.as_ref(), stored);
        stored
    }

    /// While a drag runs: the new ratio goes to the state only; `commit_layout` writes it on release.
    pub fn preview_split_ratio(&self, ratio: f64) -> f64 {
        self.update(|state| state.set_split_ratio(ratio))
    }

    pub fn preview_column_width(&self, side: Side, col: ColumnKey, px: f64) {
        self.update(|state| state.set_column_width(side, col, px));
    }

    /// Persists the split ratio and the column widths (a drag ended).
    pub fn commit_layout(&self) {
        save_split(self.inner.prefs.as_ref(), self.read(|state| state.split_ratio));
        self.save_columns();
    }

    pub fn set_column_width(&self, side: Side, col: ColumnKey, px: f64) {
        self.update(|state| state.set_column_width(side, col, px));
        self.save_columns();
    }

    pub fn reset_column_width(&self, side: Side, col: ColumnKey) {
        self.update(|state| state.reset_column_width(side, col));
        self.save_columns();
    }

    fn save_columns(&self) {
        let widths = self.read(|state| state.column_widths);
        save_columns(self.inner.prefs.as_ref(), &widths);
    }

    /// After the profile list loads: keep the current profile if it is listed, else take the first (or none).
    pub fn choose_default_profile(&self, profile_ids: &[String]) {
        self.update(|state| {
            if !state.profile_id.as_ref().is_some_and(|current| profile_ids.contains(current)) {
                state.set_profile(profile_ids.first().map(String::as_str));
            }
        });
    }

    /// Loads the bucket list of `profile_id`, stores it and opens the server panels' remembered
    /// locations. An answer for a profile that is no longer current is dropped (`Ok`); an error is the
    /// text for the top bar.
    pub async fn load_profile_buckets(&self, profile_id: &str) -> Result<(), String> {
        let holds = |core: &Core| core.state.profile_id.as_deref() == Some(profile_id);
        match self.inner.api.list_buckets(profile_id.to_string()).await {
            Ok(names) => {
                if self.apply_if(holds, |state| state.set_buckets(names.clone())) {
                    self.restore_server_panels(profile_id, &names).await;
                }
                Ok(())
            }
            Err(err) => if holds(&self.core()) { Err(err) } else { Ok(()) },
        }
    }
}

#[cfg(test)]
#[path = "browse_store_tests.rs"]
mod tests;
