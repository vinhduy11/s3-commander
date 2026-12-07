//! What the viewer flow needs from the backend (`viewer_api.ts`): open and save, local and server. The real
//! implementation forwards to `AppState` (local file work on a blocking thread, S3 on the runtime); tests use
//! a fake. Errors are the text the UI shows. File content only travels through these calls: it is never
//! logged or stored outside the viewer state.

use std::collections::HashMap;
use std::sync::Arc;

use s3_commander_core::text_doc::{LocalTextOpen, SaveOutcome};
use s3_commander_core::text_s3::{ObjectHeaders, ObjectMeta, S3TextOpen};

use crate::backend::Backend;
use crate::browse::app_state_api::joined;
use crate::browse::browse_api::ApiFuture;

#[derive(Debug, Clone, PartialEq)]
pub struct S3TextSaveArgs {
    pub profile_id: String,
    pub bucket: String,
    pub key: String,
    pub text: String,
    pub bom: bool,
    pub content_type: Option<String>,
    pub metadata: HashMap<String, String>,
    /// Cache-Control, Content-Encoding, Content-Disposition, Content-Language and Expires of the object.
    pub headers: ObjectHeaders,
    /// `None` overwrites without checking.
    pub expected_etag: Option<String>,
    /// Save as copy: refuse a key that already exists.
    pub create_only: bool,
}

pub trait ViewerApi: Send + Sync {
    fn local_text_open(&self, path: String) -> ApiFuture<LocalTextOpen>;
    /// `expected_stamp` `None` overwrites without checking (Overwrite, Save as copy).
    fn local_text_save(&self, path: String, text: String, bom: bool, expected_stamp: Option<String>) -> ApiFuture<SaveOutcome>;
    /// Save as copy to a new local path; an existing file is replaced only with `overwrite`.
    fn local_text_save_copy(&self, path: String, text: String, bom: bool, overwrite: bool) -> ApiFuture<SaveOutcome>;
    fn s3_text_open(&self, profile_id: String, bucket: String, key: String) -> ApiFuture<S3TextOpen>;
    fn s3_text_save(&self, args: S3TextSaveArgs) -> ApiFuture<SaveOutcome>;
}

pub struct AppStateViewerApi {
    backend: Arc<Backend>,
}

impl AppStateViewerApi {
    pub fn new(backend: Arc<Backend>) -> Self {
        Self { backend }
    }
}

impl ViewerApi for AppStateViewerApi {
    fn local_text_open(&self, path: String) -> ApiFuture<LocalTextOpen> {
        joined(self.backend.blocking(move |state| state.local_text_open(&path)))
    }

    fn local_text_save(&self, path: String, text: String, bom: bool, expected_stamp: Option<String>) -> ApiFuture<SaveOutcome> {
        joined(self.backend.blocking(move |state| state.local_text_save(&path, &text, bom, expected_stamp.as_deref())))
    }

    fn local_text_save_copy(&self, path: String, text: String, bom: bool, overwrite: bool) -> ApiFuture<SaveOutcome> {
        joined(self.backend.blocking(move |state| state.local_text_save_copy(&path, &text, bom, overwrite)))
    }

    fn s3_text_open(&self, profile_id: String, bucket: String, key: String) -> ApiFuture<S3TextOpen> {
        joined(self.backend.run(|state| async move { state.s3_text_open(&profile_id, &bucket, &key).await }))
    }

    fn s3_text_save(&self, args: S3TextSaveArgs) -> ApiFuture<SaveOutcome> {
        joined(self.backend.run(|state| async move {
            let meta = ObjectMeta { content_type: args.content_type, metadata: args.metadata, headers: args.headers };
            state.s3_text_save(&args.profile_id, &args.bucket, &args.key, &args.text, args.bom, &meta, args.expected_etag.as_deref(), args.create_only).await
        }))
    }
}

#[cfg(test)]
pub mod fake {
    use std::sync::Arc;

    use super::*;
    use crate::browse::fake_api::Script;

    pub type LocalSaveArgs = (String, String, bool, Option<String>);
    pub type CopyArgs = (String, String, bool, bool);

    /// Scripted viewer backend: every call is recorded in `calls()` of its script.
    pub struct FakeViewerApi {
        pub local_open: Script<String, LocalTextOpen>,
        pub local_save: Script<LocalSaveArgs, SaveOutcome>,
        pub local_copy: Script<CopyArgs, SaveOutcome>,
        pub s3_open: Script<(String, String, String), S3TextOpen>,
        pub s3_save: Script<S3TextSaveArgs, SaveOutcome>,
    }

    impl FakeViewerApi {
        pub fn new() -> Arc<Self> {
            Arc::new(Self {
                local_open: Script::new(Box::new(|_| Err("no local open scripted".into()))),
                local_save: Script::new(Box::new(|_| Err("no local save scripted".into()))),
                local_copy: Script::new(Box::new(|_| Err("no local copy scripted".into()))),
                s3_open: Script::new(Box::new(|_| Err("no server open scripted".into()))),
                s3_save: Script::new(Box::new(|_| Err("no server save scripted".into()))),
            })
        }
    }

    impl ViewerApi for FakeViewerApi {
        fn local_text_open(&self, path: String) -> ApiFuture<LocalTextOpen> {
            self.local_open.run(path)
        }
        fn local_text_save(&self, path: String, text: String, bom: bool, expected_stamp: Option<String>) -> ApiFuture<SaveOutcome> {
            self.local_save.run((path, text, bom, expected_stamp))
        }
        fn local_text_save_copy(&self, path: String, text: String, bom: bool, overwrite: bool) -> ApiFuture<SaveOutcome> {
            self.local_copy.run((path, text, bom, overwrite))
        }
        fn s3_text_open(&self, profile_id: String, bucket: String, key: String) -> ApiFuture<S3TextOpen> {
            self.s3_open.run((profile_id, bucket, key))
        }
        fn s3_text_save(&self, args: S3TextSaveArgs) -> ApiFuture<SaveOutcome> {
            self.s3_save.run(args)
        }
    }
}
