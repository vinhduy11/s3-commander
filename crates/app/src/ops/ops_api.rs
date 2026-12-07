//! What the file-operation flows need from the backend (`ops_api.ts`): preview, delete, new folder,
//! rename and the stat of dropped paths. The real implementation forwards to `AppState` on the tokio
//! runtime; tests use a fake. Errors are the text the dialog shows. Starting a transfer job is the
//! queue's api (`queue_api`). Credentials never pass through here: only the profile id.

use std::sync::Arc;

use s3_commander_core::local::DroppedPath;
use s3_commander_core::transfer_plan::{Location, PlanSummary, TopItem, TransferRequest};
use s3_commander_core::transfer_run::{DeleteReport, RunReport};

use crate::backend::Backend;
use crate::browse::app_state_api::joined;
use crate::browse::browse_api::ApiFuture;

pub trait OpsApi: Send + Sync {
    /// Dry run of a copy or move: counts, size and conflicts. Writes nothing.
    fn transfer_preview(&self, profile_id: Option<String>, request: TransferRequest) -> ApiFuture<PlanSummary>;
    /// Server: permanent. Local: to the Trash.
    fn items_delete(&self, profile_id: Option<String>, location: Location, items: Vec<TopItem>) -> ApiFuture<DeleteReport>;
    fn folder_create(&self, profile_id: Option<String>, location: Location, name: String) -> ApiFuture<()>;
    fn item_rename(&self, profile_id: Option<String>, location: Location, item: TopItem, new_name: String) -> ApiFuture<RunReport>;
    /// Parent, name and kind of paths dropped from the OS file manager.
    fn local_stat_paths(&self, paths: Vec<String>) -> ApiFuture<Vec<DroppedPath>>;
}

pub struct AppStateOpsApi {
    backend: Arc<Backend>,
}

impl AppStateOpsApi {
    pub fn new(backend: Arc<Backend>) -> Self {
        Self { backend }
    }
}

impl OpsApi for AppStateOpsApi {
    fn transfer_preview(&self, profile_id: Option<String>, request: TransferRequest) -> ApiFuture<PlanSummary> {
        joined(self.backend.run(|state| async move { state.transfer_preview(profile_id.as_deref(), &request).await }))
    }

    fn items_delete(&self, profile_id: Option<String>, location: Location, items: Vec<TopItem>) -> ApiFuture<DeleteReport> {
        joined(self.backend.run(|state| async move { state.items_delete(profile_id.as_deref(), &location, &items).await }))
    }

    fn folder_create(&self, profile_id: Option<String>, location: Location, name: String) -> ApiFuture<()> {
        joined(self.backend.run(|state| async move { state.folder_create(profile_id.as_deref(), &location, &name).await }))
    }

    fn item_rename(&self, profile_id: Option<String>, location: Location, item: TopItem, new_name: String) -> ApiFuture<RunReport> {
        joined(self.backend.run(|state| async move { state.item_rename(profile_id.as_deref(), &location, &item, &new_name).await }))
    }

    fn local_stat_paths(&self, paths: Vec<String>) -> ApiFuture<Vec<DroppedPath>> {
        joined(self.backend.blocking(move |state| state.local_stat_paths(&paths)))
    }
}

#[cfg(test)]
pub mod fake {
    use std::sync::Arc;

    use super::*;
    use crate::browse::fake_api::Script;

    pub type PreviewArgs = (Option<String>, TransferRequest);
    pub type DeleteArgs = (Option<String>, Location, Vec<TopItem>);
    pub type FolderArgs = (Option<String>, Location, String);
    pub type RenameArgs = (Option<String>, Location, TopItem, String);

    /// Scripted file-operation backend: every call is recorded in `calls()` of its script.
    pub struct FakeOpsApi {
        pub preview: Script<PreviewArgs, PlanSummary>,
        pub delete: Script<DeleteArgs, DeleteReport>,
        pub folder: Script<FolderArgs, ()>,
        pub rename: Script<RenameArgs, RunReport>,
        pub stat: Script<Vec<String>, Vec<DroppedPath>>,
    }

    impl FakeOpsApi {
        pub fn new() -> Arc<Self> {
            Arc::new(Self {
                preview: Script::new(Box::new(|_| Err("no preview scripted".into()))),
                delete: Script::new(Box::new(|_| Ok(DeleteReport::default()))),
                folder: Script::new(Box::new(|_| Ok(()))),
                rename: Script::new(Box::new(|_| Ok(RunReport::default()))),
                stat: Script::new(Box::new(|_| Ok(Vec::new()))),
            })
        }
    }

    impl OpsApi for FakeOpsApi {
        fn transfer_preview(&self, profile_id: Option<String>, request: TransferRequest) -> ApiFuture<PlanSummary> {
            self.preview.run((profile_id, request))
        }
        fn items_delete(&self, profile_id: Option<String>, location: Location, items: Vec<TopItem>) -> ApiFuture<DeleteReport> {
            self.delete.run((profile_id, location, items))
        }
        fn folder_create(&self, profile_id: Option<String>, location: Location, name: String) -> ApiFuture<()> {
            self.folder.run((profile_id, location, name))
        }
        fn item_rename(&self, profile_id: Option<String>, location: Location, item: TopItem, new_name: String) -> ApiFuture<RunReport> {
            self.rename.run((profile_id, location, item, new_name))
        }
        fn local_stat_paths(&self, paths: Vec<String>) -> ApiFuture<Vec<DroppedPath>> {
            self.stat.run(paths)
        }
    }
}
