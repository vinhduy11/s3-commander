// What the About dialog shows: versions, platform and the folder that holds the app's own files.

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AboutInfo {
    pub version: String,
    pub tauri_version: String,
    pub platform: String,
    pub config_dir: String,
    /// "release" or "dev" (a debug build).
    pub build: String,
}

/// `macOS aarch64`, `Windows x86_64`, `Linux x86_64` from the `std::env::consts` values.
pub fn platform_label(os: &str, arch: &str) -> String {
    let name = match os {
        "macos" => "macOS",
        "windows" => "Windows",
        "linux" => "Linux",
        other => other,
    };
    format!("{name} {arch}")
}

/// Id of the custom "About" menu item, and the event the frontend listens for.
pub const MENU_ID: &str = "about";
pub const EVENT: &str = "about:open";

/// macOS: the app menu's native "About" panel (generic icon, version only) is replaced by an item
/// that opens the app's own About dialog. The other items of the default menu stay (Edit keeps copy/paste).
#[cfg(target_os = "macos")]
pub fn use_custom_about_menu(app: &tauri::AppHandle) -> tauri::Result<()> {
    use tauri::menu::{Menu, MenuItem, MenuItemKind};
    let menu = Menu::default(app)?;
    if let Some(MenuItemKind::Submenu(app_menu)) = menu.items()?.into_iter().next() {
        for item in app_menu.items()? {
            if matches!(&item, MenuItemKind::Predefined(predefined) if predefined.text()?.starts_with("About")) {
                app_menu.remove(&item)?;
            }
        }
        let about = MenuItem::with_id(app, MENU_ID, format!("About {}", app.package_info().name), true, None::<&str>)?;
        app_menu.insert(&about, 0)?;
    }
    app.set_menu(menu)?;
    Ok(())
}

pub fn build_label() -> &'static str {
    if cfg!(debug_assertions) { "dev" } else { "release" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn platform_label_names_the_os_and_keeps_the_arch() {
        assert_eq!(platform_label("macos", "aarch64"), "macOS aarch64");
        assert_eq!(platform_label("windows", "x86_64"), "Windows x86_64");
        assert_eq!(platform_label("linux", "x86_64"), "Linux x86_64");
        assert_eq!(platform_label("freebsd", "x86_64"), "freebsd x86_64");
    }

    #[test]
    fn build_label_is_dev_or_release() {
        assert!(matches!(build_label(), "dev" | "release"));
    }
}
