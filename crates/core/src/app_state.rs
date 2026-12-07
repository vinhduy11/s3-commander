//! The app's shared state without any UI type: the vault, the S3 client of the active profile, the
//! unlock throttle, the keychain and the transfer queue. The UI layer calls these thin methods.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use aws_sdk_s3::Client;
use serde::Serialize;

use crate::app_error::{AppError, ProfileSaveError};
use crate::aws_config;
use crate::settings::{self, AppSettings};
use crate::vault::{ProfileInput, ProfileSummary};
use crate::key_store::KeyStore;
use crate::remember::{self, LaunchGate, RememberStatus};
use crate::local::{self, DroppedPath, LocalListing};
use crate::s3::{self, DirPage};
use crate::local_ops::{self, TrashBin};
use crate::transfer_control::TransferEnv;
use crate::transfer_job::JobSnapshot;
use crate::transfer_plan::{Location, PlanSummary, Resolutions, TopItem, TransferRequest};
use crate::transfer_queue::{EventSink, JobSpec, TransferQueue};
use crate::transfer_run::{self, DeleteReport, RunReport};
use crate::transfer_settings::{self, EffectiveTransferSettings};
use crate::unlock_throttle::{Clock, SystemClock, UnlockThrottle};
use crate::vault::{Vault, VaultError};

pub const VAULT_FILE_NAME: &str = "vault.json";
pub const SETTINGS_FILE_NAME: &str = "settings.json";
pub const THROTTLE_FILE_NAME: &str = "unlock_throttle.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct VaultStatus {
    pub exists: bool,
    pub unlocked: bool,
}

struct ActiveClient {
    profile_id: String,
    client: Client,
}

pub struct AppState {
    vault: Mutex<Vault>,
    throttle: Mutex<UnlockThrottle>,
    clock: Arc<dyn Clock + Send + Sync>,
    client: Mutex<Option<ActiveClient>>,
    pub queue: TransferQueue,
    pub store: Box<dyn KeyStore>,
    pub gate: LaunchGate,
    pub settings_path: PathBuf,
}

fn guard<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl AppState {
    /// All files live in `data_dir`; job events go to `events`.
    pub fn new(data_dir: &Path, events: Arc<dyn EventSink>, store: Box<dyn KeyStore>) -> Self {
        Self::with_clock(data_dir, events, store, Arc::new(SystemClock))
    }

    /// Like `new` with an injectable clock for the unlock throttle (tests).
    pub fn with_clock(data_dir: &Path, events: Arc<dyn EventSink>, store: Box<dyn KeyStore>, clock: Arc<dyn Clock + Send + Sync>) -> Self {
        Self {
            clock,
            vault: Mutex::new(Vault::new(data_dir.join(VAULT_FILE_NAME))),
            throttle: Mutex::new(UnlockThrottle::load(data_dir.join(THROTTLE_FILE_NAME))),
            client: Mutex::new(None),
            queue: TransferQueue::with_engine(events),
            store,
            gate: LaunchGate::new(),
            settings_path: data_dir.join(SETTINGS_FILE_NAME),
        }
    }

    pub fn vault_status(&self) -> VaultStatus {
        let vault = guard(&self.vault);
        VaultStatus { exists: vault.exists(), unlocked: vault.is_unlocked() }
    }

    pub fn vault_create(&self, master_key: &str) -> Result<(), VaultError> {
        self.clear_client();
        guard(&self.vault).create(master_key)
    }

    /// Unlock behind the failed-attempt throttle.
    pub fn vault_unlock(&self, master_key: &str) -> Result<(), VaultError> {
        let mut throttle = guard(&self.throttle);
        let mut vault = guard(&self.vault);
        remember::unlock_with_master(&mut vault, &mut throttle, self.clock.as_ref(), master_key, self.store.as_ref(), &self.settings_path)
    }

    /// Milliseconds the unlock screen still has to wait (0 = may try now).
    pub fn unlock_wait_ms(&self) -> u64 {
        guard(&self.throttle).remaining_ms(self.clock.as_ref())
    }

    /// Launch only: opens the vault with the key kept in the keychain. False (never an error) whenever
    /// the master key screen should follow; works once per run, so a lock needs the master key.
    pub fn vault_unlock_remembered(&self) -> bool {
        remember::unlock_remembered(&mut guard(&self.vault), self.store.as_ref(), &self.settings_path, &self.gate)
    }

    pub fn remember_status(&self) -> RememberStatus {
        remember::status(self.store.as_ref(), &self.settings_path)
    }

    /// On stores the open vault's key in the keychain, off deletes it.
    pub fn remember_set(&self, enabled: bool) -> Result<RememberStatus, String> {
        if enabled {
            remember::enable(&guard(&self.vault), self.store.as_ref(), &self.settings_path)?;
        } else {
            remember::forget(self.store.as_ref(), &self.settings_path)?;
        }
        Ok(self.remember_status())
    }

    pub fn remember_forget(&self) -> Result<RememberStatus, String> {
        self.remember_set(false)
    }

    pub fn settings_get(&self) -> AppSettings {
        settings::load(&self.settings_path)
    }

    /// The remember flag is never changed here, only by `remember_set`.
    pub fn settings_set(&self, incoming: AppSettings) -> Result<AppSettings, String> {
        settings::save_from_ui(&self.settings_path, incoming)
    }

    pub fn profile_list(&self) -> Result<Vec<ProfileSummary>, VaultError> {
        guard(&self.vault).list_profiles()
    }

    pub fn profile_save(&self, input: ProfileInput) -> Result<ProfileSummary, ProfileSaveError> {
        // Hold the client slot across the save (same order as `client_for`: client, then vault), so a
        // concurrent `client_for` cannot cache a client built from the old values after we clear it.
        let mut slot = guard(&self.client);
        let saved = guard(&self.vault).save_profile(input)?;
        *slot = None;
        Ok(saved)
    }

    pub fn profile_delete(&self, profile_id: &str) -> Result<(), VaultError> {
        self.clear_client();
        guard(&self.vault).delete_profile(profile_id)
    }

    pub fn profile_duplicate(&self, profile_id: &str) -> Result<ProfileSummary, VaultError> {
        guard(&self.vault).duplicate_profile(profile_id)
    }

    /// Connects with a fresh client (never the cached one) and returns the number of buckets.
    pub async fn profile_test(&self, profile_id: &str) -> Result<usize, AppError> {
        let profile = guard(&self.vault).get_profile(profile_id)?;
        s3::check_connection(&s3::build_client(&profile)).await
    }

    /// Names of the profiles in the AWS CLI config file. Call only when the user clicks Import.
    pub fn aws_profiles(&self) -> Result<Vec<String>, AppError> {
        let path = aws_config::config_path().ok_or_else(|| AppError::Local("AWS config file not found.".into()))?;
        aws_config::list_profiles_at(&path).map_err(AppError::Local)
    }

    /// The non-secret settings of one AWS CLI profile (never keys, secrets or tokens).
    pub fn aws_profile(&self, name: &str) -> Result<aws_config::AwsProfileSettings, AppError> {
        let path = aws_config::config_path().ok_or_else(|| AppError::Local("AWS config file not found.".into()))?;
        aws_config::read_profile_at(&path, name).map_err(AppError::Local)
    }

    /// Buckets of `profile_id`'s server (fails while the vault is locked).
    pub async fn list_buckets(&self, profile_id: &str) -> Result<Vec<String>, AppError> {
        let client = self.client_for(profile_id)?;
        s3::list_buckets(&client).await
    }

    /// One page of `prefix` in `bucket`; pass the returned `next_token` back for the next page.
    pub async fn list_dir(&self, profile_id: &str, bucket: &str, prefix: &str, token: Option<String>) -> Result<DirPage, AppError> {
        let client = self.client_for(profile_id)?;
        s3::list_dir(&client, bucket, prefix, token).await
    }

    /// Lists a local folder off the async executor; an empty path means the home directory.
    pub async fn local_list_dir(&self, path: &str) -> Result<LocalListing, AppError> {
        let path = local::start_dir(path);
        tokio::task::spawn_blocking(move || local::list_dir(&path))
            .await
            .map_err(|err| AppError::Local(err.to_string()))?
    }

    /// The user's home directory, for `~` in the path field.
    pub fn local_home(&self) -> Result<String, AppError> {
        local::home_dir()
    }

    /// Parent, name and kind of absolute paths (dropped from the OS file manager).
    pub fn local_stat_paths(&self, paths: &[String]) -> Result<Vec<DroppedPath>, AppError> {
        local::stat_paths(paths)
    }

    // ---- file operations and the transfer queue (what the Tauri commands exposed)

    /// The S3 client when any of the locations is a bucket (needs `profile_id`), otherwise none.
    fn client_for_locations(&self, profile_id: Option<&str>, locations: &[&Location]) -> Result<Option<Client>, AppError> {
        if !locations.iter().any(|location| matches!(location, Location::Bucket { .. })) {
            return Ok(None);
        }
        let profile_id = profile_id.ok_or_else(|| AppError::S3("no active server profile selected".into()))?;
        self.client_for(profile_id).map(Some)
    }

    /// Transfer settings of the profile (AWS CLI defaults for what it leaves unset); defaults when no
    /// profile is involved (a local-only transfer).
    fn transfer_settings_for(&self, profile_id: Option<&str>) -> Result<EffectiveTransferSettings, AppError> {
        let Some(profile_id) = profile_id else { return Ok(TransferEnv::default().settings) };
        let profile = guard(&self.vault).get_profile(profile_id)?;
        Ok(transfer_settings::effective_transfer_settings(&profile.transfer))
    }

    /// Dry run of a copy or move: counts, total size and conflicts. Writes nothing.
    pub async fn transfer_preview(&self, profile_id: Option<&str>, request: &TransferRequest) -> Result<PlanSummary, AppError> {
        let client = self.client_for_locations(profile_id, &[&request.source, &request.dest])?;
        transfer_run::plan_transfer(client.as_ref(), request).await
    }

    /// Queues a copy or move as a background job and returns its id at once; progress and the result
    /// arrive through the `EventSink`.
    pub fn transfer_start(&self, profile_id: Option<&str>, request: TransferRequest, resolutions: Resolutions) -> Result<String, AppError> {
        let client = self.client_for_locations(profile_id, &[&request.source, &request.dest])?;
        let settings = self.transfer_settings_for(profile_id)?;
        Ok(self.queue.start(JobSpec { request, resolutions, client, settings }))
    }

    pub async fn transfer_cancel(&self, job_id: &str) -> Result<(), AppError> {
        self.queue.cancel(job_id).await
    }

    pub fn transfer_retry(&self, job_id: &str) -> Result<(), AppError> {
        self.queue.retry(job_id)
    }

    /// Forgets a finished job and aborts the incomplete uploads it kept. "Clear finished" is this call
    /// once per finished job (the queue panel does that); there is no separate clear command.
    pub async fn transfer_dismiss(&self, job_id: &str) -> Result<(), AppError> {
        self.queue.dismiss(job_id).await
    }

    /// Every job the queue holds, for a UI that attaches while jobs exist.
    pub fn transfer_list(&self) -> Vec<JobSnapshot> {
        self.queue.snapshots()
    }

    /// Server: permanent DeleteObjects. Local: to the OS Trash.
    pub async fn items_delete(&self, profile_id: Option<&str>, location: &Location, items: &[TopItem]) -> Result<DeleteReport, AppError> {
        self.items_delete_with(&local_ops::SystemTrash, profile_id, location, items).await
    }

    /// `items_delete` with the Trash given (tests never touch the real one).
    pub async fn items_delete_with(&self, trash: &dyn TrashBin, profile_id: Option<&str>, location: &Location, items: &[TopItem]) -> Result<DeleteReport, AppError> {
        let client = self.client_for_locations(profile_id, &[location])?;
        transfer_run::delete_items(client.as_ref(), trash, location, items).await
    }

    pub async fn folder_create(&self, profile_id: Option<&str>, location: &Location, name: &str) -> Result<(), AppError> {
        let client = self.client_for_locations(profile_id, &[location])?;
        transfer_run::new_folder(client.as_ref(), location, name).await
    }

    pub async fn item_rename(&self, profile_id: Option<&str>, location: &Location, item: &TopItem, new_name: &str) -> Result<RunReport, AppError> {
        let client = self.client_for_locations(profile_id, &[location])?;
        transfer_run::rename_item(client.as_ref(), location, item, new_name).await
    }

    /// Stops every transfer, drops the client, then locks the vault.
    pub async fn vault_lock(&self) {
        self.queue.shutdown().await;
        // Hold the client slot while locking (same order as `client_for`: client, then vault), so a
        // concurrent `client_for` cannot cache a client after the lock.
        let mut slot = guard(&self.client);
        *slot = None;
        guard(&self.vault).lock();
    }

    /// Client for `profile_id`: cached, or built from the vault (fails when it is locked).
    pub fn client_for(&self, profile_id: &str) -> Result<Client, AppError> {
        let mut slot = guard(&self.client);
        if let Some(active) = slot.as_ref().filter(|active| active.profile_id == profile_id) {
            return Ok(active.client.clone());
        }
        let profile = guard(&self.vault).get_profile(profile_id)?;
        let client = s3::build_client(&profile);
        *slot = Some(ActiveClient { profile_id: profile_id.to_string(), client: client.clone() });
        Ok(client)
    }

    /// Runs `action` on the vault (profile CRUD and the like).
    pub fn with_vault<T>(&self, action: impl FnOnce(&mut Vault) -> T) -> T {
        action(&mut guard(&self.vault))
    }

    /// Tests only: caches `client` (a mocked one) as the client of `profile_id`.
    #[cfg(test)]
    pub(crate) fn set_client_for_test(&self, profile_id: &str, client: Client) {
        *guard(&self.client) = Some(ActiveClient { profile_id: profile_id.to_string(), client });
    }

    pub fn has_client(&self) -> bool {
        guard(&self.client).is_some()
    }

    /// Drops the cached client (call after a profile is saved or deleted).
    pub fn clear_client(&self) {
        *guard(&self.client) = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channel_sink::channel_sink;
    use crate::key_store::memory::MemoryKeyStore;

    fn state(dir: &Path) -> AppState {
        let (sink, _rx) = channel_sink();
        AppState::new(dir, Arc::new(sink), Box::new(MemoryKeyStore::new()))
    }

    #[test]
    fn a_fresh_data_dir_has_no_vault() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(state(dir.path()).vault_status(), VaultStatus { exists: false, unlocked: false });
    }

    #[test]
    fn create_unlocks_and_a_new_state_sees_a_locked_vault() {
        let dir = tempfile::tempdir().unwrap();
        let first = state(dir.path());
        first.vault_create("master-key-1").unwrap();
        assert_eq!(first.vault_status(), VaultStatus { exists: true, unlocked: true });
        let second = state(dir.path());
        assert_eq!(second.vault_status(), VaultStatus { exists: true, unlocked: false });
    }

    #[tokio::test]
    async fn lock_then_unlock_with_the_master_key() {
        let dir = tempfile::tempdir().unwrap();
        let app = state(dir.path());
        app.vault_create("master-key-1").unwrap();
        app.vault_lock().await;
        assert!(!app.vault_status().unlocked);
        app.vault_unlock("master-key-1").unwrap();
        assert!(app.vault_status().unlocked);
    }

    #[test]
    fn a_wrong_master_key_is_refused_and_stays_locked() {
        let dir = tempfile::tempdir().unwrap();
        state(dir.path()).vault_create("master-key-1").unwrap();
        let app = state(dir.path());
        assert!(app.vault_unlock("wrong-key-000").is_err());
        assert!(!app.vault_status().unlocked);
    }

    #[test]
    fn client_for_fails_while_locked() {
        let dir = tempfile::tempdir().unwrap();
        assert!(state(dir.path()).client_for("p1").is_err());
    }

    struct FakeClock(std::sync::atomic::AtomicU64);
    impl Clock for FakeClock {
        fn now_ms(&self) -> u64 {
            self.0.load(std::sync::atomic::Ordering::SeqCst)
        }
    }

    fn state_with_clock(dir: &Path, clock: Arc<FakeClock>) -> AppState {
        let (sink, _rx) = channel_sink();
        AppState::with_clock(dir, Arc::new(sink), Box::new(MemoryKeyStore::new()), clock)
    }

    fn save_profile(app: &AppState) -> String {
        use crate::transfer_settings::TransferFields;
        use crate::vault::ProfileInput;
        app.with_vault(|vault| {
            vault
                .save_profile(ProfileInput {
                    id: String::new(),
                    name: "p".into(),
                    endpoint: "http://localhost:9000".into(),
                    access_key: "test-access".into(),
                    secret_key: "test-secret-value".into(),
                    region: String::new(),
                    transfer: TransferFields::default(),
                })
                .unwrap()
                .id
        })
    }

    #[tokio::test]
    async fn lock_stops_the_queue_and_drops_the_cached_client() {
        use crate::transfer_plan::{ConflictPolicy, Location, Mode, Resolutions, TopItem, TransferRequest};
        use crate::transfer_queue::JobSpec;
        use crate::transfer_control::TransferEnv;

        let dir = tempfile::tempdir().unwrap();
        let app = state(dir.path());
        app.vault_create("master-key-1").unwrap();
        let id = save_profile(&app);
        app.client_for(&id).unwrap();
        assert!(app.has_client());

        let (src, dst) = (dir.path().join("src"), dir.path().join("dst"));
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&dst).unwrap();
        std::fs::write(src.join("a.txt"), b"x").unwrap();
        let local = |p: &Path| Location::Local { path: p.to_string_lossy().into_owned() };
        app.queue.start(JobSpec {
            request: TransferRequest { source: local(&src), dest: local(&dst), items: vec![TopItem { name: "a.txt".into(), is_dir: false, dest_name: None }], mode: Mode::Copy },
            resolutions: Resolutions::all(ConflictPolicy::Overwrite),
            client: None,
            settings: TransferEnv::default().settings,
        });
        assert_eq!(app.queue.snapshots().len(), 1);

        app.vault_lock().await;
        assert!(!app.has_client());
        assert!(app.queue.snapshots().is_empty());
        assert!(app.client_for(&id).is_err(), "locked vault builds no client");
    }

    #[test]
    fn create_drops_a_cached_client() {
        let dir = tempfile::tempdir().unwrap();
        let app = state(dir.path());
        app.vault_create("master-key-1").unwrap();
        let id = save_profile(&app);
        app.client_for(&id).unwrap();
        app.vault_create("master-key-2").ok();
        assert!(!app.has_client());
    }

    #[test]
    fn unlock_goes_through_the_throttle() {
        let dir = tempfile::tempdir().unwrap();
        state(dir.path()).vault_create("master-key-1").unwrap();
        let clock = Arc::new(FakeClock(1_000_000.into()));
        let app = state_with_clock(dir.path(), clock.clone());
        assert!(matches!(app.vault_unlock("wrong-key-000"), Err(VaultError::Decrypt)));
        // within the delay even the right key is refused without trying
        assert!(matches!(app.vault_unlock("master-key-1"), Err(VaultError::Throttled(_))));
        assert!(!app.vault_status().unlocked);
        clock.0.store(1_000_000 + 2_000, std::sync::atomic::Ordering::SeqCst);
        app.vault_unlock("master-key-1").unwrap();
        assert!(app.vault_status().unlocked);
    }

    fn input(name: &str) -> crate::vault::ProfileInput {
        crate::vault::ProfileInput {
            id: String::new(),
            name: name.into(),
            endpoint: "http://localhost:9000".into(),
            access_key: "test-access".into(),
            secret_key: "test-secret-value".into(),
            region: String::new(),
            transfer: Default::default(),
        }
    }

    #[test]
    fn profile_crud_through_the_state() {
        let dir = tempfile::tempdir().unwrap();
        let app = state(dir.path());
        app.vault_create("master-key-1").unwrap();
        let saved = app.profile_save(input("Dev")).unwrap();
        assert_eq!(app.profile_list().unwrap().len(), 1);
        let copy = app.profile_duplicate(&saved.id).unwrap();
        assert_ne!(copy.id, saved.id);
        app.profile_delete(&saved.id).unwrap();
        assert_eq!(app.profile_list().unwrap().len(), 1);
    }

    #[test]
    fn a_successful_save_drops_the_client_built_from_the_old_values() {
        let dir = tempfile::tempdir().unwrap();
        let app = state(dir.path());
        app.vault_create("master-key-1").unwrap();
        let id = app.profile_save(input("Dev")).unwrap().id;
        app.client_for(&id).unwrap();
        let mut edit = input("Dev");
        edit.id = id;
        edit.endpoint = "http://localhost:9001".into();
        app.profile_save(edit).unwrap();
        assert!(!app.has_client(), "the old client must not outlive the save");
    }

    #[test]
    fn profile_save_reports_per_field_errors_and_keeps_the_client() {
        let dir = tempfile::tempdir().unwrap();
        let app = state(dir.path());
        app.vault_create("master-key-1").unwrap();
        let id = app.profile_save(input("Dev")).unwrap().id;
        app.client_for(&id).unwrap();
        let mut bad = input("");
        bad.endpoint = "ftp://x".into();
        let err = app.profile_save(bad).unwrap_err();
        assert!(err.fields.iter().any(|f| f.field == "name"));
        assert!(err.fields.iter().any(|f| f.field == "endpoint"));
        assert!(app.has_client(), "a refused save changed nothing, so the client stays");
    }

    #[test]
    fn profile_delete_drops_the_client() {
        let dir = tempfile::tempdir().unwrap();
        let app = state(dir.path());
        app.vault_create("master-key-1").unwrap();
        let id = app.profile_save(input("Dev")).unwrap().id;
        app.client_for(&id).unwrap();
        app.profile_delete(&id).unwrap();
        assert!(!app.has_client());
    }

    #[test]
    fn unlock_wait_counts_down_after_a_failure() {
        let dir = tempfile::tempdir().unwrap();
        state(dir.path()).vault_create("master-key-1").unwrap();
        let clock = Arc::new(FakeClock(1_000_000.into()));
        let app = state_with_clock(dir.path(), clock.clone());
        assert_eq!(app.unlock_wait_ms(), 0);
        app.vault_unlock("wrong-key-000").unwrap_err();
        assert_eq!(app.unlock_wait_ms(), 1000);
        clock.0.store(1_000_400, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(app.unlock_wait_ms(), 600);
    }

    #[test]
    fn settings_round_trip_and_never_change_the_remember_flag() {
        let dir = tempfile::tempdir().unwrap();
        let app = state(dir.path());
        assert_eq!(app.settings_get().auto_lock_minutes, 15);
        let mut next = app.settings_get();
        next.auto_lock_minutes = 5;
        next.remember_on_device = true;
        let saved = app.settings_set(next).unwrap();
        assert_eq!(saved.auto_lock_minutes, 5);
        assert!(!saved.remember_on_device);
        let mut bad = saved.clone();
        bad.auto_lock_minutes = 7;
        assert!(app.settings_set(bad).is_err());
    }

    #[test]
    fn remember_toggle_follows_the_keychain() {
        let dir = tempfile::tempdir().unwrap();
        let app = state(dir.path());
        app.vault_create("master-key-1").unwrap();
        assert!(app.remember_set(true).unwrap().enabled);
        assert!(app.remember_status().enabled);
        assert!(!app.remember_forget().unwrap().enabled);
    }

    #[tokio::test]
    async fn launch_unlock_works_once_and_a_lock_does_not_rearm_it() {
        let dir = tempfile::tempdir().unwrap();
        let key_store = MemoryKeyStore::new();
        {
            let app = state(dir.path());
            app.vault_create("master-key-1").unwrap();
            let key = app.with_vault(|v| v.derived_key().unwrap());
            key_store.put(*key);
        }
        crate::settings::save(
            &dir.path().join(SETTINGS_FILE_NAME),
            &crate::settings::AppSettings { remember_on_device: true, ..Default::default() },
        )
        .unwrap();
        let (sink, _rx) = channel_sink();
        let app = AppState::new(dir.path(), Arc::new(sink), Box::new(key_store));
        assert!(app.vault_unlock_remembered());
        assert!(app.vault_status().unlocked);
        app.vault_lock().await;
        assert!(!app.vault_unlock_remembered(), "only once per run");
        assert!(!app.vault_status().unlocked);
    }

    #[tokio::test]
    async fn profile_test_fails_with_a_message_when_locked() {
        let dir = tempfile::tempdir().unwrap();
        let app = state(dir.path());
        assert!(app.profile_test("nope").await.is_err());
    }

    #[tokio::test]
    async fn local_list_dir_lists_a_folder_and_an_empty_path_means_home() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), "hi").unwrap();
        std::fs::create_dir(dir.path().join("sub")).unwrap();
        let app = state(dir.path());
        let listing = app.local_list_dir(&dir.path().to_string_lossy()).await.unwrap();
        let names: Vec<_> = listing.entries.iter().map(|entry| entry.name.as_str()).collect();
        assert!(names.contains(&"a.txt") && names.contains(&"sub"));
        assert!(app.local_list_dir("/definitely/not/here").await.is_err());
    }

    #[test]
    fn local_stat_paths_names_parent_and_kind() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("f.txt");
        std::fs::write(&file, "x").unwrap();
        let stat = state(dir.path()).local_stat_paths(&[file.to_string_lossy().into_owned()]).unwrap();
        assert_eq!(stat[0].name, "f.txt");
        assert!(!stat[0].is_dir);
    }

    #[tokio::test]
    async fn s3_listings_fail_with_a_message_while_locked() {
        let dir = tempfile::tempdir().unwrap();
        let app = state(dir.path());
        assert!(app.list_buckets("p1").await.is_err());
        assert!(app.list_dir("p1", "b", "", None).await.is_err());
    }

    // ---- file operations and the transfer queue (the former Tauri commands)

    use crate::transfer_plan::{ConflictPolicy, Location, Mode, Resolutions, TopItem, TransferRequest};

    fn local(path: &Path) -> Location {
        Location::Local { path: path.to_string_lossy().into_owned() }
    }
    fn top(name: &str, is_dir: bool) -> TopItem {
        TopItem { name: name.into(), is_dir, dest_name: None }
    }
    fn local_request(src: &Path, dst: &Path, names: &[&str], mode: Mode) -> TransferRequest {
        TransferRequest { source: local(src), dest: local(dst), items: names.iter().map(|name| top(name, false)).collect(), mode }
    }
    fn two_dirs(dir: &Path) -> (PathBuf, PathBuf) {
        let (src, dst) = (dir.join("src"), dir.join("dst"));
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&dst).unwrap();
        (src, dst)
    }

    struct FakeTrash(Mutex<Vec<PathBuf>>);
    impl crate::local_ops::TrashBin for FakeTrash {
        fn move_to_trash(&self, path: &Path) -> Result<(), String> {
            self.0.lock().unwrap().push(path.to_path_buf());
            Ok(())
        }
    }

    #[tokio::test]
    async fn transfer_preview_counts_a_local_copy_and_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let (src, dst) = two_dirs(dir.path());
        std::fs::write(src.join("a.txt"), b"hello").unwrap();
        let summary = state(dir.path()).transfer_preview(None, &local_request(&src, &dst, &["a.txt"], Mode::Copy)).await.unwrap();
        assert_eq!((summary.files, summary.total_bytes, summary.conflict_count), (1, 5, 0));
        assert!(!dst.join("a.txt").exists());
    }

    #[tokio::test]
    async fn a_server_location_needs_a_profile() {
        let dir = tempfile::tempdir().unwrap();
        let app = state(dir.path());
        let bucket = Location::Bucket { bucket: "alpha".into(), prefix: "in/".into() };
        let request = TransferRequest { source: local(dir.path()), dest: bucket.clone(), items: vec![top("a.txt", false)], mode: Mode::Copy };
        let err = app.transfer_preview(None, &request).await.unwrap_err();
        assert!(err.to_string().contains("no active server profile selected"), "{err}");
        assert!(app.transfer_start(None, request, Resolutions::default()).is_err());
        assert!(app.items_delete(None, &bucket, &[top("a.txt", false)]).await.is_err());
        assert!(app.folder_create(None, &bucket, "x").await.is_err());
        assert!(app.item_rename(None, &bucket, &top("a", false), "b").await.is_err());
    }

    #[tokio::test]
    async fn a_server_location_fails_while_the_vault_is_locked() {
        let dir = tempfile::tempdir().unwrap();
        let bucket = Location::Bucket { bucket: "alpha".into(), prefix: String::new() };
        assert!(state(dir.path()).folder_create(Some("p1"), &bucket, "x").await.is_err());
    }

    #[tokio::test]
    async fn transfer_start_runs_a_local_move_as_a_job_and_the_list_shows_it() {
        let dir = tempfile::tempdir().unwrap();
        let (src, dst) = two_dirs(dir.path());
        std::fs::write(src.join("a.txt"), b"x").unwrap();
        let app = state(dir.path());
        let id = app.transfer_start(None, local_request(&src, &dst, &["a.txt"], Mode::Move), Resolutions::all(ConflictPolicy::Overwrite)).unwrap();
        app.queue.wait_settled(&id).await;
        assert!(dst.join("a.txt").exists() && !src.join("a.txt").exists());
        let jobs = app.transfer_list();
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].id, id);
        assert_eq!(jobs[0].state, crate::transfer_job::JobState::Done);
    }

    #[tokio::test]
    async fn dismiss_forgets_a_finished_job_and_unknown_ids_are_errors() {
        let dir = tempfile::tempdir().unwrap();
        let (src, dst) = two_dirs(dir.path());
        std::fs::write(src.join("a.txt"), b"x").unwrap();
        let app = state(dir.path());
        let id = app.transfer_start(None, local_request(&src, &dst, &["a.txt"], Mode::Copy), Resolutions::all(ConflictPolicy::Overwrite)).unwrap();
        app.queue.wait_settled(&id).await;
        app.transfer_dismiss(&id).await.unwrap();
        assert!(app.transfer_list().is_empty());
        assert!(app.transfer_cancel("nope").await.is_err());
        assert!(app.transfer_retry("nope").is_err());
        assert!(app.transfer_dismiss("nope").await.is_err());
    }

    #[tokio::test]
    async fn delete_local_goes_to_the_trash_bin_it_is_given() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), b"x").unwrap();
        let trash = FakeTrash(Mutex::new(Vec::new()));
        let report = state(dir.path()).items_delete_with(&trash, None, &local(dir.path()), &[top("a.txt", false)]).await.unwrap();
        assert_eq!(report.deleted, 1);
        assert_eq!(*trash.0.lock().unwrap(), vec![dir.path().join("a.txt")]);
        assert!(dir.path().join("a.txt").exists(), "the fake trash moves nothing");
    }

    #[tokio::test]
    async fn folder_create_makes_a_local_directory_and_refuses_a_bad_name() {
        let dir = tempfile::tempdir().unwrap();
        let app = state(dir.path());
        app.folder_create(None, &local(dir.path()), "fresh").await.unwrap();
        assert!(dir.path().join("fresh").is_dir());
        assert!(app.folder_create(None, &local(dir.path()), "a/b").await.is_err());
    }

    #[tokio::test]
    async fn item_rename_renames_locally_and_refuses_an_existing_name() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), b"x").unwrap();
        std::fs::write(dir.path().join("b.txt"), b"y").unwrap();
        let app = state(dir.path());
        let report = app.item_rename(None, &local(dir.path()), &top("a.txt", false), "c.txt").await.unwrap();
        assert_eq!(report.transferred, 1);
        assert!(dir.path().join("c.txt").exists() && !dir.path().join("a.txt").exists());
        assert!(app.item_rename(None, &local(dir.path()), &top("c.txt", false), "b.txt").await.is_err());
    }

    /// Dev helper, not a test: `S3C_SEED_DIR=<dir> cargo test -p s3-commander-core seed_demo_vault -- --ignored`
    /// writes a vault with master key `demo-master-key` and one profile into `<dir>`, so the GPUI app can be
    /// launched against it with `S3C_DATA_DIR=<dir>` without touching the real vault.
    #[test]
    #[ignore]
    fn seed_demo_vault() {
        let dir = std::env::var("S3C_SEED_DIR").expect("S3C_SEED_DIR");
        let app = state(Path::new(&dir));
        app.vault_create("demo-master-key").unwrap();
        app.profile_save(input("Local MinIO")).unwrap();
    }
}
