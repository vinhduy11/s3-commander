//! What the browser needs from the backend: listings only, never secrets. The real implementation
//! (`AppStateApi`) forwards to `AppState` on the tokio runtime; tests use a fake. Errors are the
//! message the panel shows.

use std::future::Future;
use std::pin::Pin;

use super::types::PanelEntry;

pub type ApiFuture<T> = Pin<Box<dyn Future<Output = Result<T, String>> + Send + 'static>>;

/// A local folder as listed: the resolved absolute path and its entries.
#[derive(Debug, Clone, PartialEq)]
pub struct LocalListing {
    pub path: String,
    pub entries: Vec<PanelEntry>,
}

/// One page of a bucket listing.
#[derive(Debug, Clone, PartialEq)]
pub struct DirPage {
    pub entries: Vec<PanelEntry>,
    pub next_token: Option<String>,
}

pub trait BrowseApi: Send + Sync {
    /// An empty path means the home directory.
    fn list_local_dir(&self, path: String) -> ApiFuture<LocalListing>;
    fn list_bucket_dir(&self, profile_id: String, bucket: String, prefix: String, token: Option<String>) -> ApiFuture<DirPage>;
    fn list_buckets(&self, profile_id: String) -> ApiFuture<Vec<String>>;
    /// The user's home directory (absolute); an error when the OS does not tell.
    fn home_dir(&self) -> ApiFuture<String>;
}
