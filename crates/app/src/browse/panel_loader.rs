//! Loads listings into the store. Responses that arrive after the panel moved on (other source,
//! other request, other profile) are dropped; a panel is never left stuck on `loading`.

use super::browse_api::{DirPage, LocalListing};
use super::browse_state::{Listing, ListingOptions};
use super::browse_store::{BrowseStore, Core, side_index};
use super::last_location::{plan_local_restore, plan_server_restore};
use super::navigation::{child_path, parent_of, same_source};
use super::types::{PanelSource, Side};

pub const LOAD_ALL_CAP: usize = 20_000;

/// `fallback`: a Local folder that no longer lists shows its nearest parent (restore at launch); a reload does the same.
#[derive(Debug, Default)]
struct LoadOptions {
    focus_name: Option<String>,
    reload: bool,
    silent: bool,
    fallback: bool,
}

/// What a request was started for. It holds while it is the panel's newest request and the panel
/// still shows that source (a Local listing does not depend on the profile, a bucket one does).
struct Ticket {
    side: Side,
    number: u64,
    source: PanelSource,
    profile_id: Option<String>,
}

impl Ticket {
    fn holds(&self, core: &Core) -> bool {
        core.requests[side_index(self.side)] == self.number
            && (self.source == PanelSource::Local || core.state.profile_id == self.profile_id)
            && same_source(core.state.panel(self.side).source.as_ref(), Some(&self.source))
    }

    fn is_newest(&self, core: &Core) -> bool {
        core.requests[side_index(self.side)] == self.number
    }
}

impl BrowseStore {
    /// Starts a request for the panel's source; `None` when there is nothing to load (no source, or a bucket without a profile).
    fn begin(&self, side: Side) -> Option<Ticket> {
        let mut core = self.core();
        let source = core.state.panel(side).source.clone()?;
        let profile_id = core.state.profile_id.clone();
        if source.is_bucket() && profile_id.is_none() {
            return None;
        }
        core.requests[side_index(side)] += 1;
        Some(Ticket { side, number: core.requests[side_index(side)], source, profile_id })
    }

    /// A dropped response must not leave loading=true unless a newer request owns the panel.
    fn drop_stale(&self, ticket: &Ticket) {
        self.apply_if(|core| ticket.is_newest(core), |state| state.set_loading(ticket.side, false));
    }

    /// Nearest folder above `path` that lists, with its listing; `None` when none does (not even "/").
    async fn list_nearest_parent(&self, path: &str, ticket: &Ticket) -> Option<LocalListing> {
        let mut parent = parent_of(&PanelSource::Local, path);
        while let Some(current) = parent {
            if !ticket.holds(&self.core()) {
                return None;
            }
            if let Ok(listing) = self.inner.api.list_local_dir(current.path.clone()).await {
                return Some(listing);
            }
            parent = parent_of(&PanelSource::Local, &current.path);
        }
        None
    }

    async fn load(&self, side: Side, path: String, options: LoadOptions) {
        let Some(ticket) = self.begin(side) else { return };
        // The old rows stay in the store while loading; only the flag changes. A silent reload does not even show it.
        if !options.silent {
            self.update(|state| state.set_loading(side, true));
        }
        let failure = match &ticket.source {
            PanelSource::Local => self.load_local(&ticket, &path, &options).await,
            PanelSource::Bucket(bucket) => self.load_bucket(&ticket, bucket, &path, &options).await,
        };
        let Err(err) = failure else { return };
        if !ticket.holds(&self.core()) {
            self.drop_stale(&ticket);
        } else if options.silent {
            self.update(|state| state.set_loading(side, false)); // a background reload never shows an error
        } else {
            self.update(|state| state.set_error(side, &err));
        }
    }

    async fn load_local(&self, ticket: &Ticket, path: &str, options: &LoadOptions) -> Result<(), String> {
        let side = ticket.side;
        match self.inner.api.list_local_dir(path.to_string()).await {
            Ok(listing) => {
                let applied = self.apply_if(
                    |core| ticket.holds(core),
                    |state| state.set_listing(side, Listing { path: listing.path, entries: listing.entries, next_token: None }, ListingOptions { focus_name: options.focus_name.clone(), keep: options.reload, append: false }),
                );
                if !applied {
                    self.drop_stale(ticket);
                }
                Ok(())
            }
            Err(err) => {
                if !options.reload && !options.fallback {
                    return Err(err);
                }
                // The folder is gone or unreadable: show the nearest parent that lists.
                let parent = self.list_nearest_parent(path, ticket).await;
                if !ticket.holds(&self.core()) {
                    self.drop_stale(ticket);
                    return Ok(());
                }
                let Some(parent) = parent else { return Err(err) };
                let notice = format!("Folder no longer exists, showing {}", parent.path);
                self.apply_if(
                    |core| ticket.holds(core),
                    |state| {
                        state.set_listing(side, Listing { path: parent.path, entries: parent.entries, next_token: None }, ListingOptions::default());
                        state.set_notice(side, &notice);
                    },
                );
                Ok(())
            }
        }
    }

    async fn load_bucket(&self, ticket: &Ticket, bucket: &str, path: &str, options: &LoadOptions) -> Result<(), String> {
        let profile_id = ticket.profile_id.clone().unwrap_or_default();
        let DirPage { entries, next_token } = self.inner.api.list_bucket_dir(profile_id, bucket.to_string(), path.to_string(), None).await?;
        let applied = self.apply_if(
            |core| ticket.holds(core),
            |state| state.set_listing(ticket.side, Listing { path: path.to_string(), entries, next_token }, ListingOptions { focus_name: options.focus_name.clone(), keep: options.reload, append: false }),
        );
        if !applied {
            self.drop_stale(ticket);
        }
        Ok(())
    }

    pub async fn open_path(&self, side: Side, path: &str, focus_name: Option<&str>) {
        self.load(side, path.to_string(), LoadOptions { focus_name: focus_name.map(String::from), ..Default::default() }).await;
    }

    /// Reload the panel's current path, keeping the user's context (rows stay while loading; cursor,
    /// marks, anchor and scroll are kept by name). Server listings restart from the first page.
    /// `silent` (the window-focus reload) shows no loading state and no error.
    pub async fn reload_panel(&self, side: Side, silent: bool) {
        let path = self.read(|state| state.panel(side).path.clone());
        self.load(side, path, LoadOptions { reload: true, silent, ..Default::default() }).await;
    }

    /// Switch the panel to `source` and list `path` there in one request (no extra root listing).
    pub async fn open_location(&self, side: Side, source: PanelSource, path: &str) {
        self.update(|state| state.set_source(side, Some(source)));
        self.open_path(side, path, None).await;
    }

    /// Open a remembered location. A Local folder that vanished shows its nearest parent that lists;
    /// when nothing lists, the default start (home directory / bucket root) is opened instead.
    pub async fn restore_location(&self, side: Side, source: PanelSource, path: &str) {
        self.update(|state| state.set_source(side, Some(source)));
        self.load(side, path.to_string(), LoadOptions { fallback: true, ..Default::default() }).await;
        if !path.is_empty() && !self.read(|state| state.panel(side).error.is_empty()) {
            self.open_path(side, "", None).await;
        }
    }

    pub async fn open_source(&self, side: Side, source: Option<PanelSource>) {
        self.update(|state| state.set_source(side, source));
        self.open_path(side, "", None).await;
    }

    /// The next page of a server listing, appended.
    pub async fn load_more(&self, side: Side) {
        // Check `loading`, take the request number and set `loading` under one lock, so two callers cannot both start.
        let (profile_id, source, path, token, number) = {
            let mut core = self.core();
            let panel = core.state.panel(side);
            let (Some(profile_id), Some(source @ PanelSource::Bucket(_)), Some(token)) = (core.state.profile_id.clone(), panel.source.clone(), panel.next_token.clone()) else { return };
            if panel.loading {
                return;
            }
            let path = panel.path.clone();
            core.requests[side_index(side)] += 1;
            let number = core.requests[side_index(side)];
            core.state.set_loading(side, true);
            (profile_id, source, path, token, number)
        };
        self.changed();
        let ticket = Ticket { side, number, source: source.clone(), profile_id: Some(profile_id.clone()) };
        let PanelSource::Bucket(bucket) = source else { return };
        match self.inner.api.list_bucket_dir(profile_id, bucket, path.clone(), Some(token)).await {
            Ok(DirPage { entries, next_token }) => {
                self.apply_if(|core| ticket.holds(core), |state| state.set_listing(side, Listing { path, entries, next_token }, ListingOptions { append: true, ..Default::default() }));
            }
            Err(err) => {
                self.apply_if(|core| ticket.is_newest(core), |state| state.set_error(side, &err));
            }
        }
    }

    /// Load every remaining page through `load_more`, stopping at `cap` items (the panel then says so).
    pub async fn load_all(&self, side: Side, cap: usize) {
        while self.read(|state| state.panel(side).next_token.is_some()) {
            if self.read(|state| state.panel(side).entries.len()) >= cap {
                self.update(|state| state.set_error(side, &format!("Stopped loading at {cap} items; scroll down to load more.")));
                return;
            }
            let before = self.read(|state| state.panel(side).entries.len());
            self.load_more(side).await;
            // failed, stale, or another request owns the panel
            if self.read(|state| !state.panel(side).error.is_empty() || state.panel(side).entries.len() == before) {
                return;
            }
        }
    }

    pub async fn enter_dir(&self, side: Side, name: &str) {
        let target = self.read(|state| {
            let panel = state.panel(side);
            panel.source.as_ref().map(|source| child_path(source, &panel.path, name))
        });
        if let Some(path) = target {
            self.open_path(side, &path, None).await;
        }
    }

    pub async fn go_up(&self, side: Side) {
        let parent = self.read(|state| {
            let panel = state.panel(side);
            panel.source.as_ref().and_then(|source| parent_of(source, &panel.path))
        });
        if let Some(parent) = parent {
            self.open_path(side, &parent.path, Some(&parent.focus_name)).await;
        }
    }

    /// Enter (and the context menu's Open): ".." goes up, a folder is entered, a file does nothing yet.
    pub async fn open_row_at(&self, side: Side, index: usize) {
        let Some(row) = self.read(|state| state.panel(side).row_at(index)) else { return };
        if row.is_up {
            self.go_up(side).await;
        } else if row.entry.is_dir {
            self.enter_dir(side, row.name()).await;
        }
    }

    async fn restore_each(&self, item: Option<(Side, PanelSource, String)>) {
        if let Some((side, source, path)) = item {
            self.restore_location(side, source, &path).await;
        }
    }

    async fn restore_all(&self, items: Vec<(Side, PanelSource, String)>) {
        let mut items = items.into_iter();
        let (first, second) = (items.next(), items.next());
        tokio::join!(self.restore_each(first), self.restore_each(second));
    }

    /// Local panels start at their remembered folder (first run: the left one at the home directory),
    /// only when empty (they survive remounts).
    pub async fn restore_local_panels(&self) {
        let plan = {
            let mut guard = self.core();
            let core = &mut *guard;
            plan_local_restore(core.saver.memory().memory(), &core.state)
        };
        if plan.panels.is_empty() {
            return;
        }
        self.update(|state| state.set_active(plan.active));
        self.restore_all(plan.panels.into_iter().map(|(side, path)| (side, PanelSource::Local, path)).collect()).await;
    }

    /// Server panels of `profile_id`, once its bucket list is known. A remembered bucket that is gone
    /// is replaced by the default start (the right panel the first bucket, the left one Local home).
    pub async fn restore_server_panels(&self, profile_id: &str, buckets: &[String]) {
        let plan = {
            let mut guard = self.core();
            let core = &mut *guard;
            plan_server_restore(core.saver.memory().memory(), profile_id, buckets, &core.state)
        };
        self.restore_all(plan).await;
    }
}

#[cfg(test)]
#[path = "panel_loader_tests.rs"]
mod tests;
