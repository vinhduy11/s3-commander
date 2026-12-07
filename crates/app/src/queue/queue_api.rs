//! What the queue needs from the backend: start a job, cancel, retry, dismiss, list. The
//! real implementation forwards to `AppState` on the tokio runtime; tests use a fake. Errors are the text
//! the UI shows. Credentials never pass through here: only the profile id, requests and decisions.

use std::sync::Arc;

use s3_commander_core::transfer_job::JobSnapshot;
use s3_commander_core::transfer_plan::{Resolutions, TransferRequest};

use crate::backend::Backend;
use crate::browse::app_state_api::joined;
use crate::browse::browse_api::ApiFuture;

pub trait QueueApi: Send + Sync {
    /// Queues the transfer as a background job and returns its id at once.
    fn transfer_start(&self, profile_id: Option<String>, request: TransferRequest, resolutions: Resolutions) -> ApiFuture<String>;
    fn transfer_cancel(&self, job_id: String) -> ApiFuture<()>;
    fn transfer_retry(&self, job_id: String) -> ApiFuture<()>;
    /// Forgets a finished job and aborts the incomplete uploads it kept.
    fn transfer_dismiss(&self, job_id: String) -> ApiFuture<()>;
    /// Every job the backend holds (used once, when the UI attaches).
    fn transfer_list(&self) -> ApiFuture<Vec<JobSnapshot>>;
}

pub struct AppStateQueueApi {
    backend: Arc<Backend>,
}

impl AppStateQueueApi {
    pub fn new(backend: Arc<Backend>) -> Self {
        Self { backend }
    }
}

impl QueueApi for AppStateQueueApi {
    fn transfer_start(&self, profile_id: Option<String>, request: TransferRequest, resolutions: Resolutions) -> ApiFuture<String> {
        joined(self.backend.run(|state| async move { state.transfer_start(profile_id.as_deref(), request, resolutions) }))
    }

    fn transfer_cancel(&self, job_id: String) -> ApiFuture<()> {
        joined(self.backend.run(|state| async move { state.transfer_cancel(&job_id).await }))
    }

    fn transfer_retry(&self, job_id: String) -> ApiFuture<()> {
        joined(self.backend.run(|state| async move { state.transfer_retry(&job_id) }))
    }

    fn transfer_dismiss(&self, job_id: String) -> ApiFuture<()> {
        joined(self.backend.run(|state| async move { state.transfer_dismiss(&job_id).await }))
    }

    fn transfer_list(&self) -> ApiFuture<Vec<JobSnapshot>> {
        joined(self.backend.run(|state| async move { Ok(state.transfer_list()) }))
    }
}

#[cfg(test)]
pub mod fake {
    use std::sync::Arc;

    use super::*;
    use crate::browse::fake_api::Script;

    type StartArgs = (Option<String>, TransferRequest, Resolutions);

    /// Scripted queue backend: every call is recorded in `calls()` of its script.
    pub struct FakeQueueApi {
        pub start: Script<StartArgs, String>,
        pub cancel: Script<String, ()>,
        pub retry: Script<String, ()>,
        pub dismiss: Script<String, ()>,
        pub list: Script<(), Vec<JobSnapshot>>,
    }

    impl FakeQueueApi {
        pub fn new() -> Arc<Self> {
            Arc::new(Self {
                start: Script::new(Box::new(|_| Ok("job-1".into()))),
                cancel: Script::new(Box::new(|_| Ok(()))),
                retry: Script::new(Box::new(|_| Ok(()))),
                dismiss: Script::new(Box::new(|_| Ok(()))),
                list: Script::new(Box::new(|_| Ok(Vec::new()))),
            })
        }
    }

    impl QueueApi for FakeQueueApi {
        fn transfer_start(&self, profile_id: Option<String>, request: TransferRequest, resolutions: Resolutions) -> ApiFuture<String> {
            self.start.run((profile_id, request, resolutions))
        }
        fn transfer_cancel(&self, job_id: String) -> ApiFuture<()> {
            self.cancel.run(job_id)
        }
        fn transfer_retry(&self, job_id: String) -> ApiFuture<()> {
            self.retry.run(job_id)
        }
        fn transfer_dismiss(&self, job_id: String) -> ApiFuture<()> {
            self.dismiss.run(job_id)
        }
        fn transfer_list(&self) -> ApiFuture<Vec<JobSnapshot>> {
            self.list.run(())
        }
    }
}
