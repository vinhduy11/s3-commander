//! Master-key screen logic that needs no UI: the unlock wait text and countdown, and the
//! create-vault confirmation check. Ported from the former React frontend.

/// "4 s", "4 min 16 s".
pub fn format_wait(seconds: u64) -> String {
    if seconds < 60 { format!("{seconds} s") } else { format!("{} min {} s", seconds / 60, seconds % 60) }
}

/// "Too many failed attempts. Try again in 4 s."
pub fn wait_message(seconds: u64) -> String {
    format!("Too many failed attempts. Try again in {}.", format_wait(seconds))
}

/// Wall-clock end of the unlock delay core reported (0 = none).
#[derive(Default)]
pub struct WaitCountdown {
    until_ms: u64,
}

impl WaitCountdown {
    /// `wait_ms` is what `AppState::unlock_wait_ms` returned at `now_ms`.
    pub fn set(&mut self, now_ms: u64, wait_ms: u64) {
        self.until_ms = now_ms.saturating_add(wait_ms);
    }

    /// Whole seconds left, rounded up.
    pub fn remaining_secs(&self, now_ms: u64) -> u64 {
        self.until_ms.saturating_sub(now_ms).div_ceil(1000)
    }
}

/// The error for the create form when the two keys differ.
pub fn confirm_mismatch(master: &str, confirm: &str) -> Option<&'static str> {
    (master != confirm).then_some("Master keys do not match")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_seconds_and_minutes() {
        assert_eq!(format_wait(4), "4 s");
        assert_eq!(format_wait(59), "59 s");
        assert_eq!(format_wait(60), "1 min 0 s");
        assert_eq!(format_wait(256), "4 min 16 s");
    }

    #[test]
    fn the_message_names_the_wait() {
        assert_eq!(wait_message(4), "Too many failed attempts. Try again in 4 s.");
    }

    #[test]
    fn the_countdown_rounds_up_and_reaches_zero() {
        let mut wait = WaitCountdown::default();
        assert_eq!(wait.remaining_secs(1_000), 0);
        wait.set(10_000, 1_500);
        assert_eq!(wait.remaining_secs(10_000), 2);
        assert_eq!(wait.remaining_secs(10_600), 1);
        assert_eq!(wait.remaining_secs(11_500), 0);
        assert_eq!(wait.remaining_secs(99_000), 0);
    }

    #[test]
    fn a_new_wait_replaces_the_old_one() {
        let mut wait = WaitCountdown::default();
        wait.set(0, 8_000);
        wait.set(1_000, 0);
        assert_eq!(wait.remaining_secs(1_000), 0);
    }

    #[test]
    fn create_needs_matching_keys() {
        assert_eq!(confirm_mismatch("a", "b"), Some("Master keys do not match"));
        assert_eq!(confirm_mismatch("same", "same"), None);
    }
}
