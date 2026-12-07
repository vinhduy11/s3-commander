//! Where the browser keeps its small preferences between launches (panel split, column widths, last
//! locations): one JSON file per key under the app data dir, replacing the webview's localStorage.
//! Names and numbers only, never secrets. Every read and write is allowed to fail: the callers fall
//! back to defaults and keep working in memory.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

pub trait PrefsStore: Send + Sync {
    fn read(&self, key: &str) -> Option<String>;
    fn write(&self, key: &str, value: &str) -> Result<(), String>;
}

/// `<dir>/<key>.json`, written through a temporary file so a crash leaves the old value.
pub struct FilePrefsStore {
    dir: PathBuf,
}

impl FilePrefsStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    fn path(&self, key: &str) -> Result<PathBuf, String> {
        if key.is_empty() || !key.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_')) || key.starts_with('.') {
            return Err(format!("invalid preference key {key:?}"));
        }
        Ok(self.dir.join(format!("{key}.json")))
    }
}

impl PrefsStore for FilePrefsStore {
    fn read(&self, key: &str) -> Option<String> {
        std::fs::read_to_string(self.path(key).ok()?).ok()
    }

    fn write(&self, key: &str, value: &str) -> Result<(), String> {
        let path = self.path(key)?;
        std::fs::create_dir_all(&self.dir).map_err(|err| err.to_string())?;
        let temp = path.with_extension("json.tmp");
        std::fs::write(&temp, value).map_err(|err| err.to_string())?;
        std::fs::rename(&temp, &path).map_err(|err| err.to_string())
    }
}

/// In memory; `set_unavailable` makes every read and write fail (a blocked or full disk). Used by tests.
#[derive(Default)]
pub struct MemoryPrefsStore {
    values: Mutex<HashMap<String, String>>,
    unavailable: AtomicBool,
    writes: AtomicUsize,
}

impl MemoryPrefsStore {
    pub fn set_unavailable(&self, unavailable: bool) {
        self.unavailable.store(unavailable, Ordering::SeqCst);
    }

    pub fn write_count(&self) -> usize {
        self.writes.load(Ordering::SeqCst)
    }

    pub fn put(&self, key: &str, value: &str) {
        self.values.lock().unwrap_or_else(|poison| poison.into_inner()).insert(key.into(), value.into());
    }
}

impl PrefsStore for MemoryPrefsStore {
    fn read(&self, key: &str) -> Option<String> {
        if self.unavailable.load(Ordering::SeqCst) {
            return None;
        }
        self.values.lock().unwrap_or_else(|poison| poison.into_inner()).get(key).cloned()
    }

    fn write(&self, key: &str, value: &str) -> Result<(), String> {
        if self.unavailable.load(Ordering::SeqCst) {
            return Err("storage unavailable".into());
        }
        self.writes.fetch_add(1, Ordering::SeqCst);
        self.put(key, value);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_store_round_trips_and_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let store = FilePrefsStore::new(dir.path().join("prefs"));
        assert_eq!(store.read("s3c.panel-split.v1"), None);
        store.write("s3c.panel-split.v1", "0.35").unwrap();
        assert_eq!(store.read("s3c.panel-split.v1").as_deref(), Some("0.35"));
        store.write("s3c.panel-split.v1", "0.4").unwrap();
        assert_eq!(store.read("s3c.panel-split.v1").as_deref(), Some("0.4"));
        assert!(!dir.path().join("prefs/s3c.panel-split.v1.json.tmp").exists());
    }

    #[test]
    fn a_key_cannot_leave_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let store = FilePrefsStore::new(dir.path());
        for key in ["../x", "a/b", "", ".hidden", "a\\b"] {
            assert!(store.write(key, "1").is_err(), "{key:?}");
            assert_eq!(store.read(key), None);
        }
    }

    #[test]
    fn an_unwritable_folder_is_an_error_not_a_panic() {
        let dir = tempfile::tempdir().unwrap();
        let blocker = dir.path().join("file");
        std::fs::write(&blocker, "x").unwrap();
        let store = FilePrefsStore::new(blocker.join("inside"));
        assert!(store.write("k", "v").is_err());
        assert_eq!(store.read("k"), None);
    }
}
