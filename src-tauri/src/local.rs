//! Local file system listing for the LOCAL panel. Plain `std::fs`, no Tauri dependency.

use std::fs;
use std::path::Path;
use std::time::UNIX_EPOCH;

use serde::Serialize;

use crate::app_error::AppError;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct LocalEntry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    /// Seconds since the Unix epoch.
    pub modified: Option<i64>,
    pub hidden: bool,
}

#[derive(Debug, Serialize)]
pub struct LocalListing {
    /// Absolute, resolved path that was listed.
    pub path: String,
    pub entries: Vec<LocalEntry>,
}

/// One path dropped from the OS file manager, split so it can be used as an item of its folder.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct DroppedPath {
    pub parent: String,
    pub name: String,
    pub is_dir: bool,
}

/// Which of the given absolute paths are folders (symlinks followed), and each one's parent and name.
/// A missing or unreadable path, or a path without a parent and name (the root), is an error.
pub fn stat_paths(paths: &[String]) -> Result<Vec<DroppedPath>, AppError> {
    paths
        .iter()
        .map(|raw| {
            let path = Path::new(raw);
            let metadata = fs::metadata(path).map_err(|err| describe_io_error(&err, path))?;
            match (path.parent(), path.file_name()) {
                (Some(parent), Some(name)) => Ok(DroppedPath {
                    parent: parent.to_string_lossy().into_owned(),
                    name: name.to_string_lossy().into_owned(),
                    is_dir: metadata.is_dir(),
                }),
                _ => Err(AppError::Local(format!("cannot transfer {raw}"))),
            }
        })
        .collect()
}

/// `HOME`, else `USERPROFILE` (Windows); an empty value counts as unset.
pub(crate) fn pick_home(home: Option<std::ffi::OsString>, userprofile: Option<std::ffi::OsString>) -> Option<std::ffi::OsString> {
    home.filter(|value| !value.is_empty()).or_else(|| userprofile.filter(|value| !value.is_empty()))
}

pub(crate) fn home_from_env() -> Option<std::ffi::OsString> {
    pick_home(std::env::var_os("HOME"), std::env::var_os("USERPROFILE"))
}

/// An empty path means the user's home directory (falls back to the root).
pub fn start_dir(path: &str) -> std::path::PathBuf {
    if path.is_empty() {
        return home_from_env().map(Into::into).unwrap_or_else(|| if cfg!(windows) { "C:\\".into() } else { "/".into() });
    }
    path.into()
}

/// Windows `canonicalize` returns `\\?\C:\...`; the app shows and compares plain `C:\...`.
/// A `\\?\UNC\` path is kept as it is (network shares are not supported).
pub(crate) fn without_verbatim_prefix(path: &str) -> &str {
    match path.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC\\") => rest,
        _ => path,
    }
}

/// The home directory from an environment value; only an absolute, non-empty path counts.
pub fn home_dir_from(home: Option<std::ffi::OsString>) -> Result<String, AppError> {
    match home.map(std::path::PathBuf::from) {
        Some(path) if path.is_absolute() => Ok(path.to_string_lossy().into_owned()),
        _ => Err(AppError::Local("the home directory is not known".into())),
    }
}

/// The user's home directory (`HOME` or `USERPROFILE`), for `~` in the path field.
pub fn home_dir() -> Result<String, AppError> {
    home_dir_from(home_from_env())
}

pub fn list_dir(path: &Path) -> Result<LocalListing, AppError> {
    let resolved = path.canonicalize().map_err(|err| describe_io_error(&err, path))?;
    let mut entries = Vec::new();
    for dir_entry in fs::read_dir(&resolved).map_err(|err| describe_io_error(&err, &resolved))? {
        let dir_entry = dir_entry.map_err(|err| describe_io_error(&err, &resolved))?;
        let entry_path = dir_entry.path();
        // Follow symlinks for type/size; a broken link falls back to the link itself.
        let metadata = fs::metadata(&entry_path)
            .or_else(|_| dir_entry.metadata())
            .map_err(|err| describe_io_error(&err, &entry_path))?;
        let name = dir_entry.file_name().to_string_lossy().into_owned();
        entries.push(LocalEntry {
            hidden: name.starts_with('.'),
            is_dir: metadata.is_dir(),
            size: if metadata.is_dir() { 0 } else { metadata.len() },
            modified: metadata.modified().ok().and_then(epoch_seconds),
            name,
        });
    }
    entries.sort_by_cached_key(|entry| (!entry.is_dir, entry.name.to_lowercase()));
    Ok(LocalListing { path: without_verbatim_prefix(&resolved.to_string_lossy()).to_owned(), entries })
}

fn epoch_seconds(time: std::time::SystemTime) -> Option<i64> {
    match time.duration_since(UNIX_EPOCH) {
        Ok(after) => i64::try_from(after.as_secs()).ok(),
        Err(before) => i64::try_from(before.duration().as_secs()).ok().map(|secs| -secs),
    }
}

pub(crate) fn describe_io_error(err: &std::io::Error, path: &Path) -> AppError {
    let shown = path.display();
    AppError::Local(match err.kind() {
        std::io::ErrorKind::PermissionDenied => format!("permission denied: {shown}"),
        std::io::ErrorKind::NotFound => format!("not found: {shown}"),
        std::io::ErrorKind::NotADirectory => format!("not a directory: {shown}"),
        _ => format!("{err}: {shown}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(listing: &LocalListing) -> Vec<&str> {
        listing.entries.iter().map(|entry| entry.name.as_str()).collect()
    }

    #[test]
    fn stat_paths_splits_parent_and_name_and_tells_dirs_from_files() {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("album")).unwrap();
        std::fs::write(root.path().join("a.txt"), "x").unwrap();
        let paths = vec![root.path().join("album").to_string_lossy().into_owned(), root.path().join("a.txt").to_string_lossy().into_owned()];
        let found = stat_paths(&paths).unwrap();
        let parent = root.path().to_string_lossy().into_owned();
        assert_eq!(found, vec![
            DroppedPath { parent: parent.clone(), name: "album".into(), is_dir: true },
            DroppedPath { parent, name: "a.txt".into(), is_dir: false },
        ]);
    }

    #[test]
    fn stat_paths_reports_a_missing_path_and_refuses_a_root() {
        let root = tempfile::tempdir().unwrap();
        let missing = root.path().join("gone").to_string_lossy().into_owned();
        assert!(stat_paths(&[missing]).is_err());
        assert!(stat_paths(&[std::path::MAIN_SEPARATOR.to_string()]).is_err());
    }

    #[test]
    fn start_dir_keeps_explicit_path_and_defaults_to_an_existing_dir() {
        assert_eq!(start_dir("/some/where"), std::path::PathBuf::from("/some/where"));
        assert!(start_dir("").is_dir());
    }

    #[test]
    fn dirs_come_first_then_files_sorted_by_name() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("b.txt"), "bb").unwrap();
        fs::write(dir.path().join("A.txt"), "a").unwrap();
        fs::create_dir(dir.path().join("zdir")).unwrap();
        fs::create_dir(dir.path().join("adir")).unwrap();
        let listing = list_dir(dir.path()).unwrap();
        assert_eq!(names(&listing), ["adir", "zdir", "A.txt", "b.txt"]);
    }

    #[test]
    fn reports_size_dir_flag_and_modified() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("f.bin"), [0u8; 5]).unwrap();
        fs::create_dir(dir.path().join("d")).unwrap();
        let listing = list_dir(dir.path()).unwrap();
        let sub = &listing.entries[0];
        let file = &listing.entries[1];
        assert!(sub.is_dir && !file.is_dir);
        assert_eq!(file.size, 5);
        assert!(file.modified.unwrap() > 0);
    }

    #[test]
    fn hidden_files_are_listed_and_flagged() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(".secret"), "x").unwrap();
        fs::write(dir.path().join("plain"), "x").unwrap();
        let listing = list_dir(dir.path()).unwrap();
        let hidden: Vec<_> = listing.entries.iter().filter(|entry| entry.hidden).map(|entry| entry.name.as_str()).collect();
        assert_eq!(hidden, [".secret"]);
        assert_eq!(listing.entries.len(), 2);
    }

    #[test]
    fn listing_path_is_resolved() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("sub")).unwrap();
        let listing = list_dir(&dir.path().join("sub").join("..")).unwrap();
        assert_eq!(listing.path, without_verbatim_prefix(&dir.path().canonicalize().unwrap().to_string_lossy()));
    }

    #[test]
    fn home_dir_is_absolute_and_non_empty() {
        let absolute = std::env::temp_dir().to_string_lossy().into_owned();
        assert_eq!(home_dir_from(Some(absolute.clone().into())).unwrap(), absolute);
        assert!(home_dir().map(|path| Path::new(&path).is_absolute()).unwrap_or(true));
    }

    #[test]
    fn home_prefers_home_and_falls_back_to_userprofile() {
        assert_eq!(pick_home(Some("/h".into()), Some("C:\\u".into())), Some("/h".into()));
        assert_eq!(pick_home(None, Some("C:\\u".into())), Some("C:\\u".into()));
        assert_eq!(pick_home(Some("".into()), Some("C:\\u".into())), Some("C:\\u".into()));
        assert_eq!(pick_home(None, None), None);
    }

    #[test]
    fn verbatim_prefix_is_dropped_for_drive_paths_only() {
        assert_eq!(without_verbatim_prefix(r"\\?\C:\Users\me"), r"C:\Users\me");
        assert_eq!(without_verbatim_prefix(r"\\?\UNC\srv\share"), r"\\?\UNC\srv\share");
        assert_eq!(without_verbatim_prefix("/home/me"), "/home/me");
    }

    #[test]
    fn home_dir_without_home_is_an_error_not_a_panic() {
        assert!(home_dir_from(None).unwrap_err().to_string().contains("home directory"));
        assert!(home_dir_from(Some("".into())).is_err());
        assert!(home_dir_from(Some("relative/dir".into())).is_err());
    }

    #[test]
    fn missing_dir_is_a_readable_error() {
        let dir = tempfile::tempdir().unwrap();
        let err = list_dir(&dir.path().join("nope")).unwrap_err();
        assert!(err.to_string().starts_with("not found:"), "{err}");
    }

    #[cfg(unix)]
    #[test]
    fn permission_error_is_returned_not_swallowed() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let locked = dir.path().join("locked");
        fs::create_dir(&locked).unwrap();
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
        let outcome = list_dir(&locked);
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
        let err = outcome.unwrap_err();
        assert!(err.to_string().starts_with("permission denied:"), "{err}");
    }
}
