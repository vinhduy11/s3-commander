//! What the About dialog says. `GPUI_VERSION` replaces the framework version of the old
//! "Runtime" line.

use s3_commander_core::about::AboutInfo;

pub const APP_NAME: &str = "S3 Commander";
pub const REPO_URL: &str = "https://github.com/vinhduy11/s3-commander";
/// The GPUI release this build links (pinned exactly in `crates/app/Cargo.toml`; a test keeps the two equal).
pub const GPUI_VERSION: &str = "0.2.2";
/// This app's version, shown as "S3 Commander 2.0.0".
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn issues_url() -> String {
    format!("{REPO_URL}/issues")
}

pub fn build_line(build: &str) -> String {
    format!("Build: {build}")
}

/// "Finder", "Explorer" or "file manager", from the platform label ("macOS aarch64").
pub fn file_manager_name(platform: &str) -> &'static str {
    if platform.starts_with("macOS") {
        "Finder"
    } else if platform.starts_with("Windows") {
        "Explorer"
    } else {
        "file manager"
    }
}

pub fn runtime_line(framework_version: &str) -> String {
    format!("Runtime: GPUI {framework_version}")
}

/// The facts of the dialog as plain text, for the clipboard (a bug report).
pub fn about_text(info: &AboutInfo) -> String {
    [
        format!("{APP_NAME} {}", info.version),
        build_line(&info.build),
        format!("Platform: {}", info.platform),
        runtime_line(&info.framework_version),
        format!("Configuration: {}", info.config_dir),
    ]
    .join("\n")
}

#[cfg(test)]
#[path = "about_logic_tests.rs"]
mod tests;
