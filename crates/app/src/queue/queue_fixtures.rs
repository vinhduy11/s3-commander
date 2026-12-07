//! Test fixtures for the queue: a job snapshot with sensible defaults.

use s3_commander_core::transfer_job::{JobSnapshot, JobState};

pub fn snapshot() -> JobSnapshot {
    JobSnapshot {
        id: "job-1".into(),
        title: "Upload 3 items to alpha/in/".into(),
        state: JobState::Running,
        message: None,
        item_count: 3,
        items_done: 0,
        items_skipped: 0,
        items_failed: 0,
        bytes_total: 1000,
        bytes_done: 0,
        current_name: None,
        failures: Vec::new(),
        failures_total: 0,
    }
}

pub fn with_state(id: &str, state: JobState) -> JobSnapshot {
    JobSnapshot { id: id.into(), state, ..snapshot() }
}
