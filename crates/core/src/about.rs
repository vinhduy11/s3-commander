// What the About dialog shows: versions, platform and the folder that holds the app's own files.

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AboutInfo {
    pub version: String,
    /// The UI framework version, number only ("0.2.2" for GPUI).
    pub framework_version: String,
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

pub fn build_label() -> &'static str {
    if cfg!(debug_assertions) { "dev" } else { "release" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_framework_version_is_serialised_as_framework_version() {
        let info = AboutInfo { version: "1".into(), framework_version: "0.2.2".into(), platform: "p".into(), config_dir: "c".into(), build: "dev".into() };
        let json = serde_json::to_value(&info).unwrap();
        assert_eq!(json["framework_version"], "0.2.2");
        assert!(json.get("tauri_version").is_none());
    }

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
