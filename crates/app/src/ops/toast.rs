//! A short status message at the bottom of the window (copy, save and queue-command results), as pure
//! state: the latest message replaces the one before and expires on its own (`toast.tsx`). The view reads
//! `current` on its tick and calls `tick` to clear what expired.

use std::sync::Arc;

use s3_commander_core::unlock_throttle::Clock;

use super::observable::{ChangeListener, Observable};

pub const TOAST_MS: u64 = 3000;
pub const FAILURE_TOAST_MS: u64 = 6000;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Toast {
    pub message: String,
    pub ok: bool,
    /// Clock time at which the message goes away.
    pub until_ms: u64,
}

#[derive(Clone)]
pub struct ToastStore {
    state: Observable<Toast>,
    clock: Arc<dyn Clock + Send + Sync>,
}

impl ToastStore {
    pub fn new(clock: Arc<dyn Clock + Send + Sync>) -> Self {
        Self { state: Observable::new(Toast { ok: true, ..Toast::default() }), clock }
    }

    /// Shows `message` for 3 s, or 6 s when `ok` is false.
    pub fn show(&self, message: &str, ok: bool) {
        self.show_for(message, ok, if ok { TOAST_MS } else { FAILURE_TOAST_MS });
    }

    pub fn show_for(&self, message: &str, ok: bool, duration_ms: u64) {
        let until_ms = self.clock.now_ms() + duration_ms;
        self.state.update(|toast| *toast = Toast { message: message.to_string(), ok, until_ms });
    }

    /// The message to draw now, if it has not expired.
    pub fn current(&self) -> Option<Toast> {
        let now = self.clock.now_ms();
        self.state.read(|toast| (!toast.message.is_empty() && now < toast.until_ms).then(|| toast.clone()))
    }

    /// Clears an expired message (and tells the listener); call about every 250 ms.
    pub fn tick(&self) {
        let expired = self.state.read(|toast| !toast.message.is_empty() && self.clock.now_ms() >= toast.until_ms);
        if expired {
            self.state.update(|toast| toast.message.clear());
        }
    }

    pub fn set_listener(&self, listener: ChangeListener) {
        self.state.set_listener(listener);
    }

    pub fn version(&self) -> u64 {
        self.state.version()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browse::fake_api::ManualClock;

    fn store() -> (ToastStore, Arc<ManualClock>) {
        let clock = Arc::new(ManualClock::default());
        clock.set(1000);
        (ToastStore::new(clock.clone()), clock)
    }

    #[test]
    fn a_message_shows_for_three_seconds_a_failure_for_six() {
        let (toast, clock) = store();
        toast.show("copied", true);
        assert_eq!(toast.current().map(|t| (t.message, t.ok)), Some(("copied".into(), true)));
        clock.set(1000 + TOAST_MS - 1);
        assert!(toast.current().is_some());
        clock.set(1000 + TOAST_MS);
        assert!(toast.current().is_none());
        toast.show("boom", false);
        clock.set(1000 + TOAST_MS + FAILURE_TOAST_MS - 1);
        assert!(toast.current().is_some());
        clock.set(1000 + TOAST_MS + FAILURE_TOAST_MS);
        assert!(toast.current().is_none());
    }

    #[test]
    fn a_new_message_replaces_the_old_one_and_restarts_the_timeout() {
        let (toast, clock) = store();
        toast.show("one", true);
        clock.set(1000 + 2900);
        toast.show("two", true);
        clock.set(1000 + 4000);
        assert_eq!(toast.current().map(|t| t.message), Some("two".into()));
    }

    #[test]
    fn tick_clears_what_expired_and_notifies() {
        let (toast, clock) = store();
        toast.show("one", true);
        let version = toast.version();
        toast.tick();
        assert_eq!(toast.version(), version, "nothing expired, nothing changed");
        clock.set(1000 + TOAST_MS);
        toast.tick();
        assert_eq!(toast.version(), version + 1);
        assert!(toast.current().is_none());
    }
}
