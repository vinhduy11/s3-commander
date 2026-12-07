//! Coalesces job events on the UI side, so a fast transfer cannot make the UI redraw for every
//! progress tick (the channel itself is unbounded). A state event is kept (they are rare and
//! carry the counts); of the progress events only the newest per job survives.

use s3_commander_core::channel_sink::JobEvent;

/// Where the coalesced job events go. Phase 4 implements this for the transfer queue UI (state
/// changes and progress per job) and hands it to `AppShell::set_job_consumer`; until then the shell
/// only counts the events. `events` arrive in order with one progress event per job at most.
pub trait JobEventConsumer: Send {
    fn consume(&mut self, events: Vec<JobEvent>);
}

#[derive(Default)]
pub struct EventBatch {
    events: Vec<JobEvent>,
}

impl EventBatch {
    pub fn push(&mut self, event: JobEvent) {
        if let JobEvent::Progress(new) = &event {
            self.events.retain(|old| !matches!(old, JobEvent::Progress(old) if old.job_id == new.job_id));
        }
        self.events.push(event);
    }

    /// Everything gathered so far, in arrival order; the batch is empty afterwards.
    pub fn take(&mut self) -> Vec<JobEvent> {
        std::mem::take(&mut self.events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use s3_commander_core::transfer_job::{JobState, ProgressEvent};

    fn progress(job: &str, done: u64) -> JobEvent {
        JobEvent::Progress(ProgressEvent {
            job_id: job.into(),
            item_name: "a".into(),
            item_index: 0,
            item_count: 1,
            item_bytes_done: done,
            item_bytes_total: 100,
            job_bytes_done: done,
            job_bytes_total: 100,
        })
    }

    fn state(job: &str) -> JobEvent {
        JobEvent::State(s3_commander_core::transfer_job::JobSnapshot {
            id: job.into(),
            title: "Copy".into(),
            state: JobState::Running,
            message: None,
            item_count: 1,
            items_done: 0,
            items_skipped: 0,
            items_failed: 0,
            bytes_total: 100,
            bytes_done: 0,
            current_name: None,
            failures: Vec::new(),
            failures_total: 0,
        })
    }

    #[test]
    fn only_the_newest_progress_per_job_survives() {
        let mut batch = EventBatch::default();
        for done in 1..=1000 {
            batch.push(progress("j1", done));
        }
        batch.push(progress("j2", 5));
        let events = batch.take();
        assert_eq!(events, vec![progress("j1", 1000), progress("j2", 5)]);
    }

    #[test]
    fn state_events_are_all_kept_in_order() {
        let mut batch = EventBatch::default();
        batch.push(state("j1"));
        batch.push(progress("j1", 1));
        batch.push(state("j2"));
        batch.push(progress("j1", 2));
        assert_eq!(batch.take(), vec![state("j1"), state("j2"), progress("j1", 2)]);
    }

    #[test]
    fn take_empties_the_batch() {
        let mut batch = EventBatch::default();
        batch.push(state("j1"));
        assert_eq!(batch.take().len(), 1);
        assert!(batch.take().is_empty());
    }
}
