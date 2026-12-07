//! What the presigned URL flow needs from the backend (the presign part of `ops_api.ts`): count, presign and
//! write the URL list to a file. The real implementation forwards to `AppState`; tests use a fake. Errors are
//! the text the dialog shows. Presigned URLs are live credentials: they only travel through these calls and
//! are never logged or stored.

use std::sync::Arc;

use s3_commander_core::presign::{PresignPreview, PresignReport, PresignTarget};

use crate::backend::Backend;
use crate::browse::app_state_api::joined;
use crate::browse::browse_api::ApiFuture;

pub trait PresignApi: Send + Sync {
    /// How many objects the selection covers (folders expanded).
    fn presign_preview(&self, profile_id: String, bucket: String, items: Vec<PresignTarget>) -> ApiFuture<PresignPreview>;
    fn presign_urls(&self, profile_id: String, bucket: String, items: Vec<PresignTarget>, expires_secs: u64, download_filename: Option<String>) -> ApiFuture<PresignReport>;
    /// Saves the URL list to the path chosen in the save dialog.
    /// `overwrite`: the user confirmed replacing an existing file (the save dialog asked).
    fn write_text_file(&self, path: String, contents: String, overwrite: bool) -> ApiFuture<()>;
}

pub struct AppStatePresignApi {
    backend: Arc<Backend>,
}

impl AppStatePresignApi {
    pub fn new(backend: Arc<Backend>) -> Self {
        Self { backend }
    }
}

impl PresignApi for AppStatePresignApi {
    fn presign_preview(&self, profile_id: String, bucket: String, items: Vec<PresignTarget>) -> ApiFuture<PresignPreview> {
        joined(self.backend.run(|state| async move { state.presign_preview(&profile_id, &bucket, &items).await }))
    }

    fn presign_urls(&self, profile_id: String, bucket: String, items: Vec<PresignTarget>, expires_secs: u64, download_filename: Option<String>) -> ApiFuture<PresignReport> {
        joined(self.backend.run(|state| async move { state.presign_urls(&profile_id, &bucket, &items, expires_secs, download_filename.as_deref()).await }))
    }

    fn write_text_file(&self, path: String, contents: String, overwrite: bool) -> ApiFuture<()> {
        joined(self.backend.blocking(move |state| state.write_text_file(&path, &contents, overwrite)))
    }
}

#[cfg(test)]
pub mod fake {
    use std::sync::Arc;

    use super::*;
    use crate::browse::fake_api::Script;

    pub type PreviewArgs = (String, String, Vec<PresignTarget>);
    pub type UrlsArgs = (String, String, Vec<PresignTarget>, u64, Option<String>);

    /// Scripted presign backend: every call is recorded in `calls()` of its script.
    pub struct FakePresignApi {
        pub preview: Script<PreviewArgs, PresignPreview>,
        pub urls: Script<UrlsArgs, PresignReport>,
        pub write: Script<(String, String, bool), ()>,
    }

    impl FakePresignApi {
        pub fn new() -> Arc<Self> {
            Arc::new(Self {
                preview: Script::new(Box::new(|_| Err("no preview scripted".into()))),
                urls: Script::new(Box::new(|_| Err("no urls scripted".into()))),
                write: Script::new(Box::new(|_| Ok(()))),
            })
        }
    }

    impl PresignApi for FakePresignApi {
        fn presign_preview(&self, profile_id: String, bucket: String, items: Vec<PresignTarget>) -> ApiFuture<PresignPreview> {
            self.preview.run((profile_id, bucket, items))
        }
        fn presign_urls(&self, profile_id: String, bucket: String, items: Vec<PresignTarget>, expires_secs: u64, download_filename: Option<String>) -> ApiFuture<PresignReport> {
            self.urls.run((profile_id, bucket, items, expires_secs, download_filename))
        }
        fn write_text_file(&self, path: String, contents: String, overwrite: bool) -> ApiFuture<()> {
            self.write.run((path, contents, overwrite))
        }
    }
}
