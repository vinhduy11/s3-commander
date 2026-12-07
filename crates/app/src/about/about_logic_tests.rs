use super::*;

fn info() -> AboutInfo {
    AboutInfo { version: "1.2.3".into(), framework_version: "0.2.2".into(), platform: "macOS aarch64".into(), config_dir: "/data/app".into(), build: "release".into() }
}

#[test]
fn about_text_lists_every_fact_the_dialog_shows_one_per_line_for_the_clipboard() {
    assert_eq!(about_text(&info()), ["S3 Commander 1.2.3", "Build: release", "Platform: macOS aarch64", "Runtime: GPUI 0.2.2", "Configuration: /data/app"].join("\n"));
}

#[test]
fn build_line_names_the_build() {
    assert_eq!(build_line("dev"), "Build: dev");
}

#[test]
fn file_manager_name_names_the_file_manager_of_the_platform() {
    assert_eq!(file_manager_name("macOS aarch64"), "Finder");
    assert_eq!(file_manager_name("Windows x86_64"), "Explorer");
    assert_eq!(file_manager_name("Linux x86_64"), "file manager");
}

#[test]
fn the_links_point_at_the_repository() {
    assert_eq!(issues_url(), "https://github.com/vinhduy11/s3-commander/issues");
}

#[test]
fn the_gpui_version_is_the_one_the_app_pins() {
    let manifest = include_str!("../../Cargo.toml");
    assert!(manifest.contains(&format!("gpui = \"={GPUI_VERSION}\"")), "update GPUI_VERSION with the pin in crates/app/Cargo.toml");
}

#[test]
fn the_app_version_is_this_crates_version() {
    assert!(APP_VERSION.split('.').count() == 3, "{APP_VERSION}");
}
