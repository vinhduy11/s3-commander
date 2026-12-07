//! Where the app keeps its files. `S3C_DATA_DIR` moves everything (vault, settings, throttle)
//! to another folder, so a test run or a screenshot never touches the real vault.

use std::path::PathBuf;

/// Same folder as the 1.x app, so the existing vault is found.
const APP_DIR: &str = "dev.local.s3commander";

#[cfg_attr(not(debug_assertions), allow(dead_code))] // sandbox runs are debug-only
pub const OVERRIDE_VAR: &str = "S3C_DATA_DIR";

/// `override_dir` is the value of `S3C_DATA_DIR`; `platform_dir` the OS data folder.
pub fn resolve(override_dir: Option<String>, platform_dir: Option<PathBuf>) -> Option<PathBuf> {
    match override_dir.filter(|dir| !dir.is_empty()) {
        Some(dir) => Some(PathBuf::from(dir)),
        None => platform_dir.map(|dir| dir.join(APP_DIR)),
    }
}

/// A sandbox folder must never be the real data folder: refuse to start instead of touching the real vault.
#[cfg_attr(not(debug_assertions), allow(dead_code))]
pub fn refuse_real_dir(sandbox: &std::path::Path, platform_dir: Option<&std::path::Path>) -> Result<(), String> {
    let Some(platform_dir) = platform_dir else { return Ok(()) };
    let norm = |path: &std::path::Path| path.canonicalize().unwrap_or_else(|_| path.components().collect());
    let sandbox = norm(sandbox);
    if sandbox == norm(platform_dir) || sandbox == norm(&platform_dir.join(APP_DIR)) {
        return Err(format!("{OVERRIDE_VAR} points at the real app data folder; choose another folder so the real vault is not touched."));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn the_real_data_dir_is_refused_as_a_sandbox() {
        let real = Path::new("/data").join(APP_DIR);
        assert!(refuse_real_dir(&real, Some(Path::new("/data"))).unwrap_err().contains(OVERRIDE_VAR));
        assert!(refuse_real_dir(Path::new("/data/dev.local.s3commander/"), Some(Path::new("/data"))).is_err());
        assert!(refuse_real_dir(Path::new("/data"), Some(Path::new("/data"))).is_err());
    }

    #[test]
    fn another_folder_is_fine() {
        assert!(refuse_real_dir(Path::new("/tmp/sandbox"), Some(Path::new("/data"))).is_ok());
        assert!(refuse_real_dir(Path::new("/tmp/sandbox"), None).is_ok());
    }

    #[test]
    fn the_override_wins() {
        assert_eq!(resolve(Some("/tmp/x".into()), Some("/data".into())), Some(PathBuf::from("/tmp/x")));
    }

    #[test]
    fn an_empty_override_is_ignored() {
        assert_eq!(resolve(Some(String::new()), Some("/data".into())), Some(PathBuf::from("/data").join(APP_DIR)));
    }

    #[test]
    fn default_is_the_app_folder_in_the_os_data_dir() {
        assert_eq!(resolve(None, Some("/data".into())), Some(PathBuf::from("/data").join(APP_DIR)));
        assert_eq!(resolve(None, None), None);
    }
}
