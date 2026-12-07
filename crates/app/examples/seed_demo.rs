//! Screenshot helper: creates a vault with two demo profiles in the folder given as the only
//! argument, then run the app with `S3C_DATA_DIR=<folder> S3C_DEV_MASTER_KEY=demo-master-key`.
//! Refuses the real data folder. Demo values only.

use std::sync::Arc;

use s3_commander_core::app_state::AppState;
use s3_commander_core::channel_sink::channel_sink;
use s3_commander_core::key_store::memory::MemoryKeyStore;
use s3_commander_core::vault::ProfileInput;

fn profile(name: &str, endpoint: &str) -> ProfileInput {
    ProfileInput { id: String::new(), name: name.into(), endpoint: endpoint.into(), access_key: "minioadmin".into(), secret_key: "demo-secret".into(), region: "us-east-1".into(), transfer: Default::default() }
}

fn main() {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).expect("usage: seed_demo <folder>"));
    if dir.to_string_lossy().contains("Application Support") {
        panic!("refusing a real data folder");
    }
    std::fs::create_dir_all(&dir).expect("create folder");
    let (sink, _events) = channel_sink();
    let state = AppState::new(&dir, Arc::new(sink), Box::new(MemoryKeyStore::new()));
    state.vault_create("demo-master-key").expect("create vault");
    state.profile_save(profile("dev-minio", "http://localhost:9000")).expect("save");
    state.profile_save(profile("staging", "https://minio.staging.example.com")).expect("save");
}
