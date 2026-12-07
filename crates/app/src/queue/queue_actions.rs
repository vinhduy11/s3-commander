//! The queue's own buttons: Cancel, Retry, Dismiss and "Clear finished" (the logic of the former React frontend).
//! A failed command is told in a toast (it belongs to no dialog). Dismiss removes the row even when the
//! command fails, because the backend forgets a job even when aborting its kept upload fails.

use std::sync::Arc;

use super::queue_api::QueueApi;
use super::queue_logic::JobAction;
use super::queue_store::QueueStore;
use crate::ops::toast::ToastStore;

#[derive(Clone)]
pub struct QueueActions {
    store: QueueStore,
    api: Arc<dyn QueueApi>,
    toast: ToastStore,
}

impl QueueActions {
    pub fn new(store: QueueStore, api: Arc<dyn QueueApi>, toast: ToastStore) -> Self {
        Self { store, api, toast }
    }

    fn tell(&self, result: Result<(), String>) {
        if let Err(message) = result {
            self.toast.show(&message, false);
        }
    }

    pub async fn run_action(&self, action: JobAction, job_id: &str) {
        let id = job_id.to_string();
        match action {
            JobAction::Cancel => self.tell(self.api.transfer_cancel(id).await),
            JobAction::Retry => self.tell(self.api.transfer_retry(id).await),
            JobAction::Dismiss => {
                self.tell(self.api.transfer_dismiss(id).await);
                self.store.remove(job_id);
            }
        }
    }

    /// True when "Clear finished" should be offered.
    pub fn has_finished(&self) -> bool {
        self.store.read(|state| state.jobs.iter().any(|job| job.snapshot.state.is_finished()))
    }

    /// Dismisses every finished job (one after the other), keeps the running and queued ones.
    pub async fn clear_finished(&self) {
        let finished: Vec<String> = self.store.read(|state| state.jobs.iter().filter(|job| job.snapshot.state.is_finished()).map(|job| job.snapshot.id.clone()).collect());
        for id in finished {
            self.run_action(JobAction::Dismiss, &id).await;
        }
    }
}

#[cfg(test)]
#[path = "queue_actions_tests.rs"]
mod tests;
