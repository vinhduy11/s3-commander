//! Writes a text file the user chose in the save dialog (the presigned URL list).
//! No UI dependency. The contents are live signed URLs: never logged.

use std::path::Path;

use crate::app_error::AppError;
use crate::local::describe_io_error;
use crate::text_doc::atomic_write;

/// Writes `contents` to exactly the file at `path` (absolute), atomically (temporary file, then rename, so a
/// failure leaves an existing file untouched). An existing file is replaced only with `overwrite`: the caller
/// says the user confirmed it (the native save dialog asks); without it the write is refused.
pub fn write_text_file(path: &str, contents: &str, overwrite: bool) -> Result<(), AppError> {
    let target = Path::new(path.trim());
    if path.trim().is_empty() || !target.is_absolute() {
        return Err(AppError::Local("choose a file to save to".into()));
    }
    let existing = std::fs::metadata(target).ok();
    if !overwrite && std::fs::symlink_metadata(target).is_ok() {
        return Err(AppError::Invalid("A file with that name already exists.".into()));
    }
    atomic_write(target, contents.as_bytes(), existing.as_ref()).map_err(|err| describe_io_error(&err, target))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_and_truncates_the_chosen_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("urls.txt");
        std::fs::write(&path, "old old old old old").unwrap();
        write_text_file(path.to_str().unwrap(), "a\nb\n", true).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "a\nb\n");
        write_text_file(path.to_str().unwrap(), "c", true).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "c");
    }

    #[test]
    fn rejects_empty_and_relative_paths_without_writing() {
        assert!(matches!(write_text_file("", "x", true), Err(AppError::Local(_))));
        assert!(matches!(write_text_file("   ", "x", true), Err(AppError::Local(_))));
        assert!(matches!(write_text_file("urls.txt", "x", true), Err(AppError::Local(_))));
        assert!(!Path::new("urls.txt").exists());
    }

    #[test]
    fn a_missing_folder_is_a_readable_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("no_such_dir").join("urls.txt");
        let err = write_text_file(path.to_str().unwrap(), "x", true).unwrap_err();
        assert!(matches!(err, AppError::Local(_)), "{err}");
    }

    #[test]
    fn an_existing_file_is_kept_unless_the_caller_says_the_user_confirmed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("urls.txt");
        std::fs::write(&path, "keep").unwrap();
        let err = write_text_file(path.to_str().unwrap(), "new", false).unwrap_err();
        assert!(err.to_string().contains("already exists"), "{err}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "keep");
        write_text_file(path.to_str().unwrap(), "new", true).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new");
        let fresh = dir.path().join("fresh.txt");
        write_text_file(fresh.to_str().unwrap(), "x", false).unwrap();
        assert_eq!(std::fs::read_to_string(&fresh).unwrap(), "x");
        let leftovers: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).filter(|n| n.to_string_lossy().ends_with(".tmp")).collect();
        assert!(leftovers.is_empty());
    }
}
