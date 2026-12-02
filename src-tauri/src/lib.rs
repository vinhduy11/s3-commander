pub mod about;
pub mod app_error;
pub mod aws_config;
pub mod key_store;
pub mod local;
pub mod multipart_upload;
pub mod part_plan;
pub mod ranged_download;
pub mod profile_rules;
pub mod remember;
pub mod local_ops;
pub mod presign;
pub mod s3;
pub mod s3_ops;
pub mod settings;
pub mod text_doc;
pub mod text_file;
pub mod text_s3;
pub mod transfer_control;
pub mod transfer_job;
pub mod transfer_plan;
pub mod transfer_queue;
pub mod transfer_settings;
pub mod unlock_throttle;
pub mod transfer_run;
pub mod vault;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use app_error::{AppError, ProfileSaveError};
use aws_sdk_s3::Client;
use tauri::{Emitter, Manager, State};
use transfer_job::{JobSnapshot, ProgressEvent};
use transfer_plan::{Location, PlanSummary, Resolutions, TopItem, TransferRequest};
use transfer_queue::{EventSink, JobSpec, TransferQueue};
use transfer_run::{DeleteReport, RunReport};
use unlock_throttle::{SystemClock, UnlockThrottle};
use vault::{ProfileInput, ProfileSummary, Vault};
use zeroize::Zeroizing;

const VAULT_FILE_NAME: &str = "vault.json";
const SETTINGS_FILE_NAME: &str = "settings.json";
const THROTTLE_FILE_NAME: &str = "unlock_throttle.json";

type ThrottleState<'a> = State<'a, Mutex<UnlockThrottle>>;

/// Where `settings.json` lives (managed state).
struct SettingsPath(std::path::PathBuf);

/// The OS keychain and the once-per-run launch gate (managed state).
struct Remember {
    store: Box<dyn key_store::KeyStore>,
    gate: remember::LaunchGate,
}

type VaultState<'a> = State<'a, Mutex<Vault>>;
type ClientState<'a> = State<'a, ClientCache>;
type QueueState<'a> = State<'a, TransferQueue>;

/// Event names the frontend listens to (see `src/queue/queue_events.ts`).
const STATE_EVENT: &str = "transfer://state";
const PROGRESS_EVENT: &str = "transfer://progress";

/// Job events as Tauri events. Payloads are the snapshots and progress structs only: no credentials.
struct TauriEvents(tauri::AppHandle);

impl EventSink for TauriEvents {
    fn state(&self, snapshot: &JobSnapshot) {
        let _ = self.0.emit(STATE_EVENT, snapshot);
    }

    fn progress(&self, event: &ProgressEvent) {
        let _ = self.0.emit(PROGRESS_EVENT, event);
    }
}

/// The S3 client of the one active profile. Dropped on lock, on profile change/delete and
/// replaced when another profile is used, so a stale client never outlives its profile.
#[derive(Default)]
struct ClientCache(Mutex<Option<ActiveClient>>);

struct ActiveClient {
    profile_id: String,
    client: Client,
}

impl ClientCache {
    fn slot(&self) -> MutexGuard<'_, Option<ActiveClient>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn clear(&self) {
        *self.slot() = None;
    }
}

fn lock_vault<'a>(state: &'a VaultState) -> MutexGuard<'a, Vault> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Client for `profile_id`: cached, or built from the vault (fails when the vault is locked).
fn client_for(vault: &VaultState, cache: &ClientCache, profile_id: &str) -> Result<Client, AppError> {
    let mut slot = cache.slot();
    if let Some(active) = slot.as_ref().filter(|active| active.profile_id == profile_id) {
        return Ok(active.client.clone());
    }
    let profile = lock_vault(vault).get_profile(profile_id)?;
    let client = s3::build_client(&profile);
    *slot = Some(ActiveClient { profile_id: profile_id.to_string(), client: client.clone() });
    Ok(client)
}

#[derive(serde::Serialize)]
struct VaultStatus {
    exists: bool,
    unlocked: bool,
}

fn with_vault<T>(
    state: &VaultState,
    action: impl FnOnce(&mut Vault) -> Result<T, vault::VaultError>,
) -> Result<T, String> {
    let mut vault = state.lock().map_err(|_| "vault state poisoned".to_string())?;
    action(&mut vault).map_err(|err| err.to_string())
}

#[tauri::command]
fn vault_status(state: VaultState) -> Result<VaultStatus, String> {
    with_vault(&state, |vault| {
        Ok(VaultStatus { exists: vault.exists(), unlocked: vault.is_unlocked() })
    })
}

#[tauri::command]
fn vault_create(state: VaultState, master: String) -> Result<(), String> {
    let master = Zeroizing::new(master); // wiped when this call ends
    with_vault(&state, |vault| vault.create(&master))
}

/// Unlock behind the failed-attempt throttle: while the delay runs it refuses without deriving a key.
#[tauri::command]
async fn vault_unlock(
    state: VaultState<'_>,
    throttle: ThrottleState<'_>,
    remember: State<'_, Remember>,
    settings_path: State<'_, SettingsPath>,
    master: String,
) -> Result<(), String> {
    let master = Zeroizing::new(master);
    let mut throttle = throttle.lock().unwrap_or_else(PoisonError::into_inner);
    with_vault(&state, |vault| {
        remember::unlock_with_master(vault, &mut throttle, &SystemClock, &master, remember.store.as_ref(), &settings_path.0)
    })
}

/// Launch only: opens the vault with the key kept in the OS keychain. False (never an error)
/// whenever the master key screen should follow; it works once per run, so a lock needs the master key.
#[tauri::command]
async fn vault_unlock_remembered(
    state: VaultState<'_>,
    remember: State<'_, Remember>,
    settings_path: State<'_, SettingsPath>,
) -> Result<bool, String> {
    Ok(remember::unlock_remembered(&mut lock_vault(&state), remember.store.as_ref(), &settings_path.0, &remember.gate))
}

#[tauri::command]
async fn remember_status(remember: State<'_, Remember>, settings_path: State<'_, SettingsPath>) -> Result<remember::RememberStatus, String> {
    Ok(remember::status(remember.store.as_ref(), &settings_path.0))
}

/// Turn "remember on this device" on (stores the open vault's key) or off (deletes it).
#[tauri::command]
async fn remember_set(
    state: VaultState<'_>,
    remember: State<'_, Remember>,
    settings_path: State<'_, SettingsPath>,
    enabled: bool,
) -> Result<remember::RememberStatus, String> {
    if enabled {
        remember::enable(&lock_vault(&state), remember.store.as_ref(), &settings_path.0)?;
    } else {
        remember::forget(remember.store.as_ref(), &settings_path.0)?;
    }
    Ok(remember::status(remember.store.as_ref(), &settings_path.0))
}

#[tauri::command]
async fn remember_forget(remember: State<'_, Remember>, settings_path: State<'_, SettingsPath>) -> Result<remember::RememberStatus, String> {
    remember::forget(remember.store.as_ref(), &settings_path.0)?;
    Ok(remember::status(remember.store.as_ref(), &settings_path.0))
}

/// Milliseconds the unlock screen still has to wait (0 = may try now).
#[tauri::command]
fn vault_unlock_wait(throttle: ThrottleState) -> u64 {
    throttle.lock().unwrap_or_else(PoisonError::into_inner).remaining_ms(&SystemClock)
}

#[tauri::command]
fn settings_get(path: State<SettingsPath>) -> settings::AppSettings {
    settings::load(&path.0)
}

#[tauri::command]
fn settings_set(path: State<SettingsPath>, settings: settings::AppSettings) -> Result<settings::AppSettings, String> {
    settings::save_from_ui(&path.0, settings)
}

/// Lock stops every transfer first (cancels, aborts the kept uploads), then drops the client.
#[tauri::command]
async fn vault_lock(state: VaultState<'_>, clients: ClientState<'_>, queue: QueueState<'_>) -> Result<(), String> {
    queue.shutdown().await;
    clients.clear();
    with_vault(&state, |vault| {
        vault.lock();
        Ok(())
    })
}

#[tauri::command]
fn profile_list(state: VaultState) -> Result<Vec<ProfileSummary>, String> {
    with_vault(&state, |vault| vault.list_profiles())
}

#[tauri::command]
fn profile_save(state: VaultState, clients: ClientState, profile: ProfileInput) -> Result<ProfileSummary, ProfileSaveError> {
    clients.clear();
    let mut vault = state
        .lock()
        .map_err(|_| ProfileSaveError { message: "vault state poisoned".into(), fields: Vec::new() })?;
    Ok(vault.save_profile(profile)?)
}

#[tauri::command]
fn profile_delete(state: VaultState, clients: ClientState, profile_id: String) -> Result<(), String> {
    clients.clear();
    with_vault(&state, |vault| vault.delete_profile(&profile_id))
}

#[tauri::command]
fn profile_duplicate(state: VaultState, profile_id: String) -> Result<ProfileSummary, String> {
    with_vault(&state, |vault| vault.duplicate_profile(&profile_id))
}

/// Connects with a fresh client (never the cached one) and returns the number of buckets.
#[tauri::command]
async fn profile_test(state: VaultState<'_>, profile_id: String) -> Result<usize, AppError> {
    let profile = lock_vault(&state).get_profile(&profile_id)?;
    s3::check_connection(&s3::build_client(&profile)).await
}

#[tauri::command]
async fn s3_list_buckets(
    state: VaultState<'_>,
    clients: ClientState<'_>,
    profile_id: String,
) -> Result<Vec<String>, AppError> {
    let client = client_for(&state, &clients, &profile_id)?;
    s3::list_buckets(&client).await
}

#[tauri::command]
async fn s3_list_dir(
    state: VaultState<'_>,
    clients: ClientState<'_>,
    profile_id: String,
    bucket: String,
    prefix: String,
    token: Option<String>,
) -> Result<s3::DirPage, AppError> {
    let client = client_for(&state, &clients, &profile_id)?;
    s3::list_dir(&client, &bucket, &prefix, token).await
}

/// Names of the profiles in the AWS CLI config file. Runs only when the user clicks Import.
#[tauri::command]
fn aws_config_list_profiles() -> Result<Vec<String>, AppError> {
    let path = aws_config::config_path().ok_or_else(|| AppError::Local("AWS config file not found.".into()))?;
    aws_config::list_profiles_at(&path).map_err(AppError::Local)
}

/// The non-secret settings of one AWS CLI profile (never keys, secrets or tokens).
#[tauri::command]
fn aws_config_read_profile(name: String) -> Result<aws_config::AwsProfileSettings, AppError> {
    let path = aws_config::config_path().ok_or_else(|| AppError::Local("AWS config file not found.".into()))?;
    aws_config::read_profile_at(&path, &name).map_err(AppError::Local)
}

/// Versions, platform and the app's data folder, for the About dialog.
#[tauri::command]
fn about_info(app: tauri::AppHandle) -> Result<about::AboutInfo, AppError> {
    let config_dir = app.path().app_data_dir().map_err(|err| AppError::Local(err.to_string()))?;
    Ok(about::AboutInfo {
        version: app.package_info().version.to_string(),
        tauri_version: tauri::VERSION.to_string(),
        platform: about::platform_label(std::env::consts::OS, std::env::consts::ARCH),
        config_dir: config_dir.to_string_lossy().into_owned(),
        build: about::build_label().to_string(),
    })
}

/// Opens the app's data folder in the file manager.
#[tauri::command]
fn open_config_dir(app: tauri::AppHandle) -> Result<(), AppError> {
    use tauri_plugin_opener::OpenerExt;
    let dir = app.path().app_data_dir().map_err(|err| AppError::Local(err.to_string()))?;
    std::fs::create_dir_all(&dir).map_err(|err| AppError::Local(err.to_string()))?;
    app.opener().open_path(dir.to_string_lossy(), None::<&str>).map_err(|err| AppError::Local(err.to_string()))
}

#[tauri::command]
fn home_dir() -> Result<String, AppError> {
    local::home_dir()
}

#[tauri::command]
async fn local_list_dir(path: String) -> Result<local::LocalListing, AppError> {
    local::list_dir(&local::start_dir(&path))
}

/// Folder or file, parent and name of paths dropped from the OS file manager.
#[tauri::command]
async fn local_stat_paths(paths: Vec<String>) -> Result<Vec<local::DroppedPath>, AppError> {
    local::stat_paths(&paths)
}

/// The S3 client when any of the locations is a bucket (needs `profile_id`), otherwise none.
fn client_for_locations(
    vault: &VaultState,
    cache: &ClientCache,
    profile_id: &Option<String>,
    locations: &[&Location],
) -> Result<Option<Client>, AppError> {
    if !locations.iter().any(|location| matches!(location, Location::Bucket { .. })) {
        return Ok(None);
    }
    let profile_id = profile_id.as_deref().ok_or_else(|| AppError::S3("no active server profile selected".into()))?;
    client_for(vault, cache, profile_id).map(Some)
}

/// Transfer settings of the profile (AWS CLI defaults for what it leaves unset); defaults when no
/// profile is involved (a local-only transfer).
fn transfer_settings_for(vault: &VaultState, profile_id: &Option<String>) -> Result<transfer_settings::EffectiveTransferSettings, AppError> {
    let Some(profile_id) = profile_id.as_deref() else { return Ok(transfer_control::TransferEnv::default().settings) };
    let profile = lock_vault(vault).get_profile(profile_id)?;
    Ok(transfer_settings::effective_transfer_settings(&profile.transfer))
}

/// Dry run of a copy or move: counts, total size and conflicts. Writes nothing.
#[tauri::command]
async fn transfer_preview(
    state: VaultState<'_>,
    clients: ClientState<'_>,
    profile_id: Option<String>,
    request: TransferRequest,
) -> Result<PlanSummary, AppError> {
    let client = client_for_locations(&state, &clients, &profile_id, &[&request.source, &request.dest])?;
    transfer_run::plan_transfer(client.as_ref(), &request).await
}

/// Queues a copy or move as a background job and returns its id at once; progress and the result
/// arrive as `transfer://state` and `transfer://progress` events.
#[tauri::command]
async fn transfer_start(
    state: VaultState<'_>,
    clients: ClientState<'_>,
    queue: QueueState<'_>,
    profile_id: Option<String>,
    request: TransferRequest,
    resolutions: Resolutions,
) -> Result<String, AppError> {
    let client = client_for_locations(&state, &clients, &profile_id, &[&request.source, &request.dest])?;
    let settings = transfer_settings_for(&state, &profile_id)?;
    Ok(queue.start(JobSpec { request, resolutions, client, settings }))
}

#[tauri::command]
async fn transfer_cancel(queue: QueueState<'_>, job_id: String) -> Result<(), AppError> {
    queue.cancel(&job_id).await
}

#[tauri::command]
async fn transfer_retry(queue: QueueState<'_>, job_id: String) -> Result<(), AppError> {
    queue.retry(&job_id)
}

/// Forgets a finished job and aborts the incomplete uploads it kept.
#[tauri::command]
async fn transfer_dismiss(queue: QueueState<'_>, job_id: String) -> Result<(), AppError> {
    queue.dismiss(&job_id).await
}

/// Every job the queue holds, for a frontend that attaches (or reloads) while jobs exist.
#[tauri::command]
async fn transfer_list(queue: QueueState<'_>) -> Result<Vec<JobSnapshot>, AppError> {
    Ok(queue.snapshots())
}

#[tauri::command]
async fn items_delete(
    state: VaultState<'_>,
    clients: ClientState<'_>,
    profile_id: Option<String>,
    location: Location,
    items: Vec<TopItem>,
) -> Result<DeleteReport, AppError> {
    let client = client_for_locations(&state, &clients, &profile_id, &[&location])?;
    transfer_run::delete_items(client.as_ref(), &local_ops::SystemTrash, &location, &items).await
}

#[tauri::command]
async fn folder_create(
    state: VaultState<'_>,
    clients: ClientState<'_>,
    profile_id: Option<String>,
    location: Location,
    name: String,
) -> Result<(), AppError> {
    let client = client_for_locations(&state, &clients, &profile_id, &[&location])?;
    transfer_run::new_folder(client.as_ref(), &location, &name).await
}

#[tauri::command]
async fn item_rename(
    state: VaultState<'_>,
    clients: ClientState<'_>,
    profile_id: Option<String>,
    location: Location,
    item: TopItem,
    new_name: String,
) -> Result<RunReport, AppError> {
    let client = client_for_locations(&state, &clients, &profile_id, &[&location])?;
    transfer_run::rename_item(client.as_ref(), &location, &item, &new_name).await
}

/// How many objects the selection covers (folders expanded), so the UI can confirm a big one.
#[tauri::command]
async fn presign_preview(
    state: VaultState<'_>,
    clients: ClientState<'_>,
    profile_id: String,
    bucket: String,
    items: Vec<presign::PresignTarget>,
) -> Result<presign::PresignPreview, AppError> {
    let client = client_for(&state, &clients, &profile_id)?;
    presign::preview_selection(&client, &bucket, &items).await
}

/// Presigned GET URLs for the selection. Computed locally; the result is never logged or stored here.
#[tauri::command]
async fn presign_urls(
    state: VaultState<'_>,
    clients: ClientState<'_>,
    profile_id: String,
    bucket: String,
    items: Vec<presign::PresignTarget>,
    expires_secs: u64,
    download_filename: Option<String>,
) -> Result<presign::PresignReport, AppError> {
    let client = client_for(&state, &clients, &profile_id)?;
    presign::presign_selection(&client, &bucket, &items, expires_secs, download_filename.as_deref(), std::time::SystemTime::now()).await
}

/// Saves the text to the path chosen in the save dialog (the presigned URL list).
#[tauri::command]
async fn write_text_file(path: String, contents: String) -> Result<(), AppError> {
    text_file::write_text_file(&path, &contents)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_process::init())
        .on_menu_event(|app, event| {
            if event.id().as_ref() == about::MENU_ID {
                let _ = app.emit(about::EVENT, ());
            }
        })
        .setup(|app| {
            #[cfg(target_os = "macos")]
            about::use_custom_about_menu(app.handle())?;
            // Desktop only; the only network contact is the endpoint in tauri.conf.json.
            #[cfg(desktop)]
            app.handle().plugin(tauri_plugin_updater::Builder::new().build())?;
            let data_dir = app.path().app_data_dir()?;
            let vault_path = data_dir.join(VAULT_FILE_NAME);
            app.manage(SettingsPath(data_dir.join(SETTINGS_FILE_NAME)));
            app.manage(Remember { store: Box::new(key_store::SystemKeyStore::new()), gate: remember::LaunchGate::new() });
            app.manage(Mutex::new(UnlockThrottle::load(data_dir.join(THROTTLE_FILE_NAME))));
            app.manage(Mutex::new(Vault::new(vault_path)));
            app.manage(ClientCache::default());
            app.manage(TransferQueue::with_engine(Arc::new(TauriEvents(app.handle().clone()))));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            vault_status,
            vault_create,
            vault_unlock,
            vault_lock,
            vault_unlock_remembered,
            remember_status,
            remember_set,
            remember_forget,
            vault_unlock_wait,
            settings_get,
            settings_set,
            profile_list,
            profile_save,
            profile_delete,
            profile_duplicate,
            profile_test,
            s3_list_buckets,
            s3_list_dir,
            local_list_dir,
            home_dir,
            local_stat_paths,
            transfer_preview,
            transfer_start,
            transfer_cancel,
            transfer_retry,
            transfer_dismiss,
            transfer_list,
            about_info,
            open_config_dir,
            items_delete,
            folder_create,
            item_rename,
            aws_config_list_profiles,
            aws_config_read_profile,
            presign_preview,
            presign_urls,
            write_text_file
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
