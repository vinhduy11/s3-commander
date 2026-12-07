//! `BrowseApi` over `AppState`, run on the app's tokio runtime so no listing blocks the UI thread.

use std::sync::Arc;

use s3_commander_core::app_error::AppError;
use s3_commander_core::local::LocalEntry;
use s3_commander_core::s3::S3Entry;

use super::browse_api::{ApiFuture, BrowseApi, DirPage, LocalListing};
use super::types::PanelEntry;
use crate::backend::Backend;

pub struct AppStateApi {
    backend: Arc<Backend>,
}

impl AppStateApi {
    pub fn new(backend: Arc<Backend>) -> Self {
        Self { backend }
    }
}

fn from_s3(entry: S3Entry) -> PanelEntry {
    PanelEntry { name: entry.name, is_dir: entry.is_dir, size: entry.size, modified: entry.modified }
}

fn from_local(entry: LocalEntry) -> PanelEntry {
    PanelEntry { name: entry.name, is_dir: entry.is_dir, size: entry.size, modified: entry.modified }
}

/// Awaits the runtime task from any executor (a GPUI task is not inside tokio).
pub(crate) fn joined<T: Send + 'static>(task: tokio::task::JoinHandle<Result<T, AppError>>) -> ApiFuture<T> {
    Box::pin(async move { task.await.map_err(|err| err.to_string())?.map_err(|err| err.to_string()) })
}

impl BrowseApi for AppStateApi {
    fn list_local_dir(&self, path: String) -> ApiFuture<LocalListing> {
        joined(self.backend.run(|state| async move {
            state.local_list_dir(&path).await.map(|listing| LocalListing { path: listing.path, entries: listing.entries.into_iter().map(from_local).collect() })
        }))
    }

    fn list_bucket_dir(&self, profile_id: String, bucket: String, prefix: String, token: Option<String>) -> ApiFuture<DirPage> {
        joined(self.backend.run(|state| async move {
            state.list_dir(&profile_id, &bucket, &prefix, token).await.map(|page| DirPage { entries: page.entries.into_iter().map(from_s3).collect(), next_token: page.next_token })
        }))
    }

    fn list_buckets(&self, profile_id: String) -> ApiFuture<Vec<String>> {
        joined(self.backend.run(|state| async move { state.list_buckets(&profile_id).await }))
    }

    fn home_dir(&self) -> ApiFuture<String> {
        joined(self.backend.run(|state| async move { state.local_home() }))
    }
}
