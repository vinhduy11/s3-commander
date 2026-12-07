//! The queue's state: the jobs in start order, whether the panel is expanded, and what the flows
//! registered about each job (where it was going), so a finished job can refresh the right panels.
//! Updated only from the backend events and the panel's own buttons; holds no secrets.

use std::collections::{HashMap, HashSet};

use s3_commander_core::transfer_job::{JobSnapshot, ProgressEvent};
use s3_commander_core::transfer_plan::{Location, Mode};

use super::queue_logic::{QueueJob, apply_progress_event, apply_state_event, remove_job};
use crate::ops::observable::{ChangeListener, Observable};

/// Where a job was going, told by the flow that started it.
#[derive(Debug, Clone, PartialEq)]
pub struct JobMeta {
    pub source: Location,
    pub dest: Location,
    pub mode: Mode,
}

#[derive(Debug, Clone, Default)]
pub struct QueueState {
    pub jobs: Vec<QueueJob>,
    pub expanded: bool,
    pub meta: HashMap<String, JobMeta>,
    /// Jobs whose panels were refreshed for their current finished state.
    pub refreshed: HashSet<String>,
    /// After a lock: events are ignored (no ghost rows) until `open`.
    pub closed: bool,
}

/// Cheap-clone handle; the phase 4b panel reads it (`read`, `snapshot`) and sets a listener.
#[derive(Clone, Default)]
pub struct QueueStore(Observable<QueueState>);

impl QueueStore {
    pub fn read<R>(&self, f: impl FnOnce(&QueueState) -> R) -> R {
        self.0.read(f)
    }

    pub fn snapshot(&self) -> QueueState {
        self.0.snapshot()
    }

    pub fn set_listener(&self, listener: ChangeListener) {
        self.0.set_listener(listener);
    }

    pub fn version(&self) -> u64 {
        self.0.version()
    }

    /// A job is queued, running or cancelling (the updater waits for the queue to settle).
    pub fn transfers_active(&self) -> bool {
        self.0.read(|state| state.jobs.iter().any(|job| !job.snapshot.state.is_finished()))
    }

    pub fn apply_state(&self, snapshot: JobSnapshot) {
        if self.0.read(|state| state.closed) {
            return;
        }
        self.0.update(|state| {
            // A job that runs again (Retry) must refresh its panels again when it finishes again.
            if !snapshot.state.is_finished() {
                state.refreshed.remove(&snapshot.id);
            }
            apply_state_event(&mut state.jobs, snapshot);
        });
    }

    pub fn apply_progress(&self, event: ProgressEvent, now_ms: u64) {
        if self.0.read(|state| state.closed) {
            return;
        }
        self.0.update(|state| {
            apply_progress_event(&mut state.jobs, event, now_ms);
        });
    }

    pub fn set_meta(&self, job_id: &str, meta: JobMeta) {
        self.0.update(|state| {
            state.meta.insert(job_id.to_string(), meta);
        });
    }

    pub fn mark_refreshed(&self, job_id: &str) {
        self.0.update(|state| {
            state.refreshed.insert(job_id.to_string());
        });
    }

    pub fn remove(&self, job_id: &str) {
        self.0.update(|state| {
            state.meta.remove(job_id);
            state.refreshed.remove(job_id);
            remove_job(&mut state.jobs, job_id);
        });
    }

    pub fn set_expanded(&self, expanded: bool) {
        self.0.update(|state| state.expanded = expanded);
    }

    /// Forgets everything and collapses (Lock).
    pub fn clear(&self) {
        self.0.update(|state| *state = QueueState { closed: state.closed, ..QueueState::default() });
    }

    /// Lock: forgets everything and ignores the events that still arrive, so no ghost row comes back.
    pub fn close(&self) {
        self.0.update(|state| *state = QueueState { closed: true, ..QueueState::default() });
    }

    /// Unlock: events are taken again (call it before seeding from the backend).
    pub fn open(&self) {
        self.0.update(|state| state.closed = false);
    }
}

#[cfg(test)]
#[path = "queue_store_tests.rs"]
mod tests;
