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
