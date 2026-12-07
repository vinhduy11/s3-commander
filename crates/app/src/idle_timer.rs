//! Pure idle timer for auto-lock, ported from the former React frontend. Time is passed in
//! (milliseconds), so tests need no real clock. The owner polls it on a short tick; it fires once
//! and then ignores activity (the owner makes a new one after the next unlock).

const MINUTE_MS: u64 = 60_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Poll {
    /// Nothing to do: stopped, already fired, or Never.
    Idle,
    /// Still active; this many ms remain.
    Wait(u64),
    /// The idle time ran out. Returned exactly once.
    Fired,
}

pub struct IdleTimer {
    ms: u64,
    last: u64,
    done: bool,
}

impl IdleTimer {
    /// `minutes` 0 = Never.
    pub fn new(minutes: u32, now: u64) -> Self {
        Self { ms: u64::from(minutes) * MINUTE_MS, last: now, done: false }
    }

    /// Cheap enough for every pointer move.
    pub fn activity(&mut self, now: u64) {
        self.last = now;
    }

    /// A change counts as activity and restarts the countdown.
    pub fn set_minutes(&mut self, minutes: u32, now: u64) {
        self.ms = u64::from(minutes) * MINUTE_MS;
        self.last = now;
    }

    #[cfg(test)]
    pub fn minutes(&self) -> u64 {
        self.ms / MINUTE_MS
    }

    pub fn stop(&mut self) {
        self.done = true;
    }

    pub fn poll(&mut self, now: u64) -> Poll {
        if self.done || self.ms == 0 {
            return Poll::Idle;
        }
        let left = self.ms.saturating_sub(now.saturating_sub(self.last));
        if left > 0 {
            return Poll::Wait(left);
        }
        self.done = true;
        Poll::Fired
    }
}

/// Button text of an auto-lock choice (`settings::AUTO_LOCK_CHOICES`).
pub fn auto_lock_label(minutes: u32) -> String {
    match minutes {
        0 => "Never".into(),
        60 => "1 hour".into(),
        minutes => format!("{minutes} min"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_match_the_settings_popover() {
        let labels: Vec<String> = s3_commander_core::settings::AUTO_LOCK_CHOICES.iter().map(|m| auto_lock_label(*m)).collect();
        assert_eq!(labels, ["1 min", "5 min", "15 min", "30 min", "1 hour", "Never"]);
    }

    const MIN: u64 = MINUTE_MS;

    #[test]
    fn fires_once_after_the_idle_time_and_not_again() {
        let mut timer = IdleTimer::new(5, 0);
        assert_eq!(timer.poll(5 * MIN - 1), Poll::Wait(1));
        assert_eq!(timer.poll(5 * MIN), Poll::Fired);
        assert_eq!(timer.poll(65 * MIN), Poll::Idle);
    }

    #[test]
    fn activity_pushes_the_deadline_back() {
        let mut timer = IdleTimer::new(1, 0);
        assert_eq!(timer.poll(50_000), Poll::Wait(10_000));
        timer.activity(50_000);
        assert_eq!(timer.poll(100_000), Poll::Wait(10_000));
        assert_eq!(timer.poll(110_000), Poll::Fired);
    }

    #[test]
    fn activity_after_it_fired_does_not_revive_it() {
        let mut timer = IdleTimer::new(1, 0);
        assert_eq!(timer.poll(MIN), Poll::Fired);
        timer.activity(MIN);
        assert_eq!(timer.poll(6 * MIN), Poll::Idle);
    }

    #[test]
    fn never_never_fires() {
        let mut timer = IdleTimer::new(0, 0);
        timer.activity(1);
        assert_eq!(timer.poll(24 * 60 * MIN), Poll::Idle);
    }

    #[test]
    fn a_changed_setting_restarts_the_countdown_with_the_new_value() {
        let mut timer = IdleTimer::new(15, 0);
        timer.set_minutes(1, 10 * MIN);
        assert_eq!(timer.poll(11 * MIN - 1), Poll::Wait(1));
        assert_eq!(timer.poll(11 * MIN), Poll::Fired);
    }

    #[test]
    fn switching_to_never_cancels_and_back_to_a_number_arms_again() {
        let mut timer = IdleTimer::new(1, 0);
        timer.set_minutes(0, 0);
        assert_eq!(timer.poll(10 * MIN), Poll::Idle);
        timer.set_minutes(5, 10 * MIN);
        assert_eq!(timer.poll(15 * MIN), Poll::Fired);
    }

    #[test]
    fn stop_cancels_it() {
        let mut timer = IdleTimer::new(1, 0);
        timer.stop();
        assert_eq!(timer.poll(10 * MIN), Poll::Idle);
    }

    #[test]
    fn a_clock_that_moves_back_never_fires_early() {
        let mut timer = IdleTimer::new(1, 100_000);
        assert_eq!(timer.poll(50_000), Poll::Wait(MIN));
    }
}
