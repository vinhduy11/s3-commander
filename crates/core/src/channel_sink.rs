//! `EventSink` that forwards job events over a channel, so any UI (GPUI, tests) can receive them
//! without a callback into the queue. Sending never blocks.

use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::transfer_job::{JobSnapshot, ProgressEvent};
use crate::transfer_queue::EventSink;

/// One job event, in the order the queue produced it.
#[derive(Debug, Clone, PartialEq)]
pub enum JobEvent {
    State(JobSnapshot),
    Progress(ProgressEvent),
}

pub struct ChannelSink(UnboundedSender<JobEvent>);

/// A sink and the receiver of everything sent to it.
pub fn channel_sink() -> (ChannelSink, UnboundedReceiver<JobEvent>) {
    let (tx, rx) = unbounded_channel();
    (ChannelSink(tx), rx)
}

impl EventSink for ChannelSink {
    fn state(&self, snapshot: &JobSnapshot) {
        let _ = self.0.send(JobEvent::State(snapshot.clone()));
    }

    fn progress(&self, event: &ProgressEvent) {
        let _ = self.0.send(JobEvent::Progress(event.clone()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transfer_job::JobState;

    fn snapshot() -> JobSnapshot {
        JobSnapshot {
            id: "j1".into(),
            title: "Copy".into(),
            state: JobState::Queued,
            message: None,
            item_count: 0,
            items_done: 0,
            items_skipped: 0,
            items_failed: 0,
            bytes_total: 0,
            bytes_done: 0,
            current_name: None,
            failures: Vec::new(),
            failures_total: 0,
        }
    }

    fn progress() -> ProgressEvent {
        ProgressEvent {
            job_id: "j1".into(),
            item_name: "a".into(),
            item_index: 0,
            item_count: 1,
            item_bytes_done: 1,
            item_bytes_total: 2,
            job_bytes_done: 1,
            job_bytes_total: 2,
        }
    }

    #[test]
    fn events_arrive_in_send_order() {
        let (sink, mut rx) = channel_sink();
        sink.state(&snapshot());
        sink.progress(&progress());
        assert_eq!(rx.try_recv(), Ok(JobEvent::State(snapshot())));
        assert_eq!(rx.try_recv(), Ok(JobEvent::Progress(progress())));
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn a_dropped_receiver_does_not_panic_the_queue() {
        let (sink, rx) = channel_sink();
        drop(rx);
        sink.state(&snapshot());
        sink.progress(&progress());
    }
}
