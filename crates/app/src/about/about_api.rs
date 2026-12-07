//! What the About dialog needs from the backend: the facts and the file manager call. The real
//! implementation forwards to `AppState` and opens the folder through a `FolderOpener`; tests use a fake.

use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use s3_commander_core::about::AboutInfo;

use super::about_logic::{APP_VERSION, GPUI_VERSION};
use crate::backend::Backend;
use crate::browse::app_state_api::joined;
use crate::browse::browse_api::ApiFuture;

pub trait AboutApi: Send + Sync {
    fn about_info(&self) -> ApiFuture<AboutInfo>;
    /// Opens the app's data folder (vault, settings) in the file manager.
    fn open_config_dir(&self) -> ApiFuture<()>;
}

/// Shows a folder in the OS file manager.
pub trait FolderOpener: Send + Sync {
    fn open_folder(&self, path: &Path) -> Result<(), String>;
}

/// The program and arguments that show `path` in the file manager of `os` (a `std::env::consts::OS` value).
pub fn file_manager_command(os: &str, path: &Path) -> (&'static str, Vec<String>) {
    let program = match os {
        "macos" => "open",
        "windows" => "explorer",
        _ => "xdg-open",
    };
    (program, vec![path.to_string_lossy().into_owned()])
}

/// Finder, Explorer or the desktop's default file manager, started as a detached child.
pub struct SystemFileManager;

impl FolderOpener for SystemFileManager {
    fn open_folder(&self, path: &Path) -> Result<(), String> {
        let (program, args) = file_manager_command(std::env::consts::OS, path);
        // the child is not waited for: explorer.exe exits non-zero even when it worked
        Command::new(program).args(args).spawn().map(drop).map_err(|err| err.to_string())
    }
}

pub struct AppStateAboutApi {
    backend: Arc<Backend>,
    opener: Arc<dyn FolderOpener>,
}

impl AppStateAboutApi {
    pub fn new(backend: Arc<Backend>, opener: Arc<dyn FolderOpener>) -> Self {
        Self { backend, opener }
    }
}

impl AboutApi for AppStateAboutApi {
    fn about_info(&self) -> ApiFuture<AboutInfo> {
        let info = self.backend.state.about_info(APP_VERSION, GPUI_VERSION);
        Box::pin(async move { Ok(info) })
    }

    fn open_config_dir(&self) -> ApiFuture<()> {
        let opener = self.opener.clone();
        joined(self.backend.blocking(move |state| state.open_config_dir(|dir| opener.open_folder(dir))))
    }
}

#[cfg(test)]
pub mod fake {
    use std::sync::Arc;

    use super::*;
    use crate::browse::fake_api::Script;

    pub struct FakeAboutApi {
        pub info: Script<(), AboutInfo>,
        pub open: Script<(), ()>,
    }

    impl FakeAboutApi {
        pub fn new() -> Arc<Self> {
            Arc::new(Self { info: Script::new(Box::new(|_| Err("no info scripted".into()))), open: Script::new(Box::new(|_| Ok(()))) })
        }
    }

    impl AboutApi for FakeAboutApi {
        fn about_info(&self) -> ApiFuture<AboutInfo> {
            self.info.run(())
        }
        fn open_config_dir(&self) -> ApiFuture<()> {
            self.open.run(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_os_has_its_file_manager_program_and_gets_the_folder() {
        let path = Path::new("/data/app");
        assert_eq!(file_manager_command("macos", path), ("open", vec!["/data/app".to_string()]));
        assert_eq!(file_manager_command("windows", path).0, "explorer");
        assert_eq!(file_manager_command("linux", path).0, "xdg-open");
    }
}
