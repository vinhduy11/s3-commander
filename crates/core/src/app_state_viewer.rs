//! `AppState` methods of the viewer and editor (F3/F4), presigned URLs (F9) and About: plain methods with no
//! UI type, what the former Tauri commands `local_text_open`, `local_text_save`, `s3_text_open`, `s3_text_save`,
//! `presign_preview`, `presign_urls`, `write_text_file`, `about_info` and `open_config_dir` were. File content
//! and presigned URLs only travel through these calls: they are never logged or stored here.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::about::{self, AboutInfo};
use crate::app_error::AppError;
use crate::app_state::AppState;
use crate::presign::{self, PresignPreview, PresignReport, PresignTarget};
use crate::text_doc::{self, LocalTextOpen, SaveOutcome};
use crate::text_file;
use crate::text_s3::{self, ObjectMeta, S3TextOpen};

impl AppState {
    /// Reads a local file for the viewer (blocking: call it from a blocking task).
    pub fn local_text_open(&self, path: &str) -> Result<LocalTextOpen, AppError> {
        text_doc::local_open(path)
    }

    /// Saves a local file; `expected_stamp` set: only when the file still looks as it did when opened.
    pub fn local_text_save(&self, path: &str, text: &str, bom: bool, expected_stamp: Option<&str>) -> Result<SaveOutcome, AppError> {
        text_doc::local_save(path, text, bom, expected_stamp)
    }

    pub async fn s3_text_open(&self, profile_id: &str, bucket: &str, key: &str) -> Result<S3TextOpen, AppError> {
        let client = self.client_for(profile_id)?;
        text_s3::s3_open(&client, bucket, key).await
    }

    /// `expected_etag` set: only when the object still has it; `create_only`: refuse an existing key.
    #[allow(clippy::too_many_arguments)]
    pub async fn s3_text_save(
        &self,
        profile_id: &str,
        bucket: &str,
        key: &str,
        text: &str,
        bom: bool,
        meta: &ObjectMeta,
        expected_etag: Option<&str>,
        create_only: bool,
    ) -> Result<SaveOutcome, AppError> {
        let client = self.client_for(profile_id)?;
        text_s3::s3_save(&client, bucket, key, text, bom, meta, expected_etag, create_only).await
    }

    /// Saves the text to the path chosen in the save dialog (the presigned URL list), atomically. An existing
    /// file is replaced only with `overwrite` (the user confirmed it in the native dialog).
    pub fn write_text_file(&self, path: &str, contents: &str, overwrite: bool) -> Result<(), AppError> {
        text_file::write_text_file(path, contents, overwrite)
    }

    /// Save as copy of a local file to a new path; see `text_doc::local_save_copy`.
    pub fn local_text_save_copy(&self, path: &str, text: &str, bom: bool, overwrite: bool) -> Result<SaveOutcome, AppError> {
        text_doc::local_save_copy(path, text, bom, overwrite)
    }

    /// How many objects the selection covers (folders expanded), so the UI can confirm a big one.
    pub async fn presign_preview(&self, profile_id: &str, bucket: &str, items: &[PresignTarget]) -> Result<PresignPreview, AppError> {
        let client = self.client_for(profile_id)?;
        presign::preview_selection(&client, bucket, items).await
    }

    /// Presigned GET URLs for the selection, computed locally.
    pub async fn presign_urls(
        &self,
        profile_id: &str,
        bucket: &str,
        items: &[PresignTarget],
        expires_secs: u64,
        download_filename: Option<&str>,
    ) -> Result<PresignReport, AppError> {
        let client = self.client_for(profile_id)?;
        presign::presign_selection(&client, bucket, items, expires_secs, download_filename, SystemTime::now()).await
    }

    /// The folder that holds the app's own files (vault, settings).
    pub fn config_dir(&self) -> PathBuf {
        self.settings_path.parent().map(Path::to_path_buf).unwrap_or_default()
    }

    /// Versions, platform and the data folder, for the About dialog. `framework_version` is the UI
    /// framework's (the app passes the GPUI version).
    pub fn about_info(&self, version: &str, framework_version: &str) -> AboutInfo {
        AboutInfo {
            version: version.to_string(),
            framework_version: framework_version.to_string(),
            platform: about::platform_label(std::env::consts::OS, std::env::consts::ARCH),
            config_dir: self.config_dir().to_string_lossy().into_owned(),
            build: about::build_label().to_string(),
        }
    }

    /// Creates the data folder when it is missing, then hands it to `open` (the UI layer's file manager call).
    pub fn open_config_dir(&self, open: impl FnOnce(&Path) -> Result<(), String>) -> Result<(), AppError> {
        let dir = self.config_dir();
        std::fs::create_dir_all(&dir).map_err(|err| AppError::Local(err.to_string()))?;
        open(&dir).map_err(AppError::Local)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    use aws_sdk_s3::operation::get_object::GetObjectOutput;
    use aws_sdk_s3::operation::head_object::HeadObjectOutput;
    use aws_sdk_s3::operation::put_object::PutObjectOutput;
    use aws_sdk_s3::primitives::ByteStream;
    use aws_sdk_s3::Client;
    use aws_smithy_mocks::{mock, mock_client, RuleMode};

    use crate::channel_sink::channel_sink;
    use crate::key_store::memory::MemoryKeyStore;
    use crate::vault::Profile;

    fn state(dir: &Path) -> AppState {
        let (sink, _rx) = channel_sink();
        AppState::new(dir, Arc::new(sink), Box::new(MemoryKeyStore::new()))
    }

    fn with_client(dir: &Path, client: Client) -> AppState {
        let app = state(dir);
        app.set_client_for_test("p1", client);
        app
    }

    #[test]
    fn local_open_and_save_round_trip_through_the_state_with_the_changed_on_disk_stamp() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("notes.txt");
        std::fs::write(&file, "\u{feff}one\r\n").unwrap();
        let path = file.to_str().unwrap();
        let app = state(dir.path());
        let opened = app.local_text_open(path).unwrap();
        assert_eq!((opened.text.as_str(), opened.bom, opened.size), ("one\r\n", true, 8));
        let saved = app.local_text_save(path, "two\r\n", true, Some(&opened.stamp)).unwrap();
        assert!(matches!(saved, SaveOutcome::Saved { .. }));
        assert_eq!(std::fs::read(&file).unwrap(), b"\xEF\xBB\xBFtwo\r\n");
        // the stamp from before the save no longer matches: nothing is written
        assert_eq!(app.local_text_save(path, "three", true, Some(&opened.stamp)).unwrap(), SaveOutcome::Changed);
        assert_eq!(std::fs::read(&file).unwrap(), b"\xEF\xBB\xBFtwo\r\n");
        // no stamp overwrites (Overwrite, Save as copy)
        app.local_text_save(path, "three", false, None).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"three");
    }

    #[test]
    fn local_open_refuses_binary_big_and_relative_files_with_a_message() {
        let dir = tempfile::tempdir().unwrap();
        let app = state(dir.path());
        let binary = dir.path().join("b.bin");
        std::fs::write(&binary, b"PK\x03\x04\0\0").unwrap();
        assert!(app.local_text_open(binary.to_str().unwrap()).unwrap_err().to_string().contains("binary data"));
        let big = dir.path().join("big.txt");
        std::fs::write(&big, vec![b'a'; text_doc::MAX_TEXT_BYTES as usize + 1]).unwrap();
        assert!(app.local_text_open(big.to_str().unwrap()).unwrap_err().to_string().contains("5 MiB"));
        assert!(app.local_text_open("relative.txt").is_err());
    }

    #[tokio::test]
    async fn s3_open_reads_text_etag_content_type_and_metadata_through_the_cached_client() {
        let get = mock!(Client::get_object).then_output(|| {
            GetObjectOutput::builder().body(ByteStream::from_static(b"a,b\n")).content_length(4).e_tag("\"e1\"").content_type("text/csv").metadata("owner", "team-a").build()
        });
        let dir = tempfile::tempdir().unwrap();
        let app = with_client(dir.path(), mock_client!(aws_sdk_s3, RuleMode::MatchAny, &[&get]));
        let opened = app.s3_text_open("p1", "alpha", "in/t.csv").await.unwrap();
        assert_eq!((opened.text.as_str(), opened.etag.as_str(), opened.content_type.as_deref()), ("a,b\n", "\"e1\"", Some("text/csv")));
        assert_eq!(opened.metadata["owner"], "team-a");
    }

    #[tokio::test]
    async fn s3_save_compares_the_etag_and_create_only_refuses_an_existing_key() {
        let head = mock!(Client::head_object).then_output(|| HeadObjectOutput::builder().e_tag("\"e1\"").build());
        let put = mock!(Client::put_object).then_output(|| PutObjectOutput::builder().e_tag("\"e2\"").build());
        let dir = tempfile::tempdir().unwrap();
        let app = with_client(dir.path(), mock_client!(aws_sdk_s3, RuleMode::MatchAny, &[&head, &put]));
        let meta = ObjectMeta::default();
        let saved = app.s3_text_save("p1", "alpha", "k", "x", false, &meta, Some("\"e1\""), false).await.unwrap();
        assert_eq!(saved, SaveOutcome::Saved { stamp: "\"e2\"".into() });
        assert_eq!(app.s3_text_save("p1", "alpha", "k", "x", false, &meta, Some("\"other\""), false).await.unwrap(), SaveOutcome::Changed);
        let taken = app.s3_text_save("p1", "alpha", "k", "x", false, &meta, None, true).await.unwrap_err();
        assert!(taken.to_string().contains("already exists"), "{taken}");
    }

    #[tokio::test]
    async fn s3_text_calls_and_presign_fail_with_a_message_when_there_is_no_client_and_the_vault_is_locked() {
        let dir = tempfile::tempdir().unwrap();
        let app = state(dir.path());
        let target = [PresignTarget { key: "a".into(), is_dir: false }];
        assert!(app.s3_text_open("p1", "alpha", "k").await.is_err());
        assert!(app.s3_text_save("p1", "alpha", "k", "x", false, &ObjectMeta::default(), None, false).await.is_err());
        assert!(app.presign_preview("p1", "alpha", &target).await.is_err());
        assert!(app.presign_urls("p1", "alpha", &target, 3600, None).await.is_err());
    }

    #[tokio::test]
    async fn presign_preview_counts_objects_and_presign_urls_signs_locally() {
        let dir = tempfile::tempdir().unwrap();
        let profile = Profile {
            id: "p1".into(),
            name: "fake".into(),
            endpoint: "https://s3.example.test:9000".into(),
            access_key: "FAKEACCESSKEY123".into(),
            secret_key: "fakeSecretKeyNeverInAnyUrl0123456789".into(),
            region: "eu-test-1".into(),
            transfer: Default::default(),
        };
        let app = with_client(dir.path(), crate::s3::build_client(&profile));
        let files = [PresignTarget { key: "in/a.txt".into(), is_dir: false }];
        assert_eq!(app.presign_preview("p1", "alpha", &files).await.unwrap().object_count, 1);
        let report = app.presign_urls("p1", "alpha", &files, 900, Some("report.txt")).await.unwrap();
        assert_eq!((report.total, report.capped), (1, false));
        let url = report.items[0].url.as_deref().unwrap();
        assert!(url.contains("X-Amz-Signature") && url.contains("in/a.txt"), "{url}");
        assert!(app.presign_urls("p1", "alpha", &files, 604_801, None).await.is_err(), "more than 7 days");
    }

    #[test]
    fn write_text_file_writes_the_chosen_file_and_refuses_a_relative_path() {
        let dir = tempfile::tempdir().unwrap();
        let app = state(dir.path());
        let path = dir.path().join("urls.txt");
        app.write_text_file(path.to_str().unwrap(), "a\nb\n", false).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "a\nb\n");
        assert!(app.write_text_file("urls.txt", "x", true).is_err());
        assert!(app.write_text_file(path.to_str().unwrap(), "y", false).is_err(), "no overwrite without the flag");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "a\nb\n");
        let copy = dir.path().join("copy.txt");
        app.local_text_save_copy(copy.to_str().unwrap(), "c", false, false).unwrap();
        assert!(app.local_text_save_copy(copy.to_str().unwrap(), "d", false, false).is_err());
    }

    #[test]
    fn about_info_names_versions_platform_build_and_the_data_folder() {
        let dir = tempfile::tempdir().unwrap();
        let info = state(dir.path()).about_info("2.0.0", "0.2.2");
        assert_eq!((info.version.as_str(), info.framework_version.as_str()), ("2.0.0", "0.2.2"));
        assert_eq!(info.config_dir, dir.path().to_string_lossy());
        assert_eq!(info.platform, about::platform_label(std::env::consts::OS, std::env::consts::ARCH));
        assert_eq!(info.build, about::build_label());
    }

    #[test]
    fn open_config_dir_creates_a_missing_folder_and_reports_the_opener_error() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let app = state(&data);
        let mut opened = None;
        app.open_config_dir(|path| {
            opened = Some(path.to_path_buf());
            Ok(())
        })
        .unwrap();
        assert_eq!(opened.as_deref(), Some(data.as_path()));
        assert!(data.is_dir());
        let err = app.open_config_dir(|_| Err("no file manager".into())).unwrap_err();
        assert!(matches!(err, AppError::Local(_)) && err.to_string().contains("no file manager"));
    }
}
