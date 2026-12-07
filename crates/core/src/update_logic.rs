//! Pure rules of the update check (ported from the former React frontend): version compare, the release
//! JSON of the GitHub Releases API, which asset belongs to this platform, the state machine, the launch
//! gate and the status line. No network and no UI here. The app never replaces its own binary: an available
//! update is a link to the release page and to the file for this platform.

use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    /// Without the leading `v`.
    pub version: String,
    pub notes: String,
    pub page_url: String,
    /// The download for this platform; `None` when the release has no file for it.
    pub asset_url: Option<String>,
}

/// `2.0.1`, `v2.0.1`, `2.0.1-rc.1` as numbers; anything else is `None`. A pre-release suffix is ignored
/// (the API's `latest` never returns pre-releases).
pub fn parse_version(text: &str) -> Option<(u64, u64, u64)> {
    let core = text.trim().trim_start_matches('v').split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let mut next = || parts.next()?.parse::<u64>().ok();
    let version = (next()?, next()?, next()?);
    parts.next().is_none().then_some(version)
}

/// Compares the numbers only. A pre-release current version (`2.1.0-rc.1`) therefore equals its final
/// (`2.1.0`): the GitHub `latest` release is never a pre-release, and offering `2.1.0` to a user on its
/// release candidate would be noise, while `2.1.1` is still offered.
pub fn is_newer(candidate: &str, current: &str) -> bool {
    matches!((parse_version(candidate), parse_version(current)), (Some(a), Some(b)) if a > b)
}

/// The file-name part that marks a release asset for this platform (`macos-arm64`, `macos-x64`, `windows-x64`).
pub fn platform_tag(os: &str, arch: &str) -> Option<&'static str> {
    match (os, arch) {
        ("macos", "aarch64") => Some("macos-arm64"),
        ("macos", "x86_64") => Some("macos-x64"),
        ("windows", "x86_64") => Some("windows-x64"),
        _ => None,
    }
}

/// Reads the `releases/latest` JSON. A link is kept only when it starts with `<repo_url>/` (compared with the
/// trailing slash, so `.../repo-evil` and `github.com.evil.example` fail), for the page and the asset alike:
/// a changed or forged response can never make the app open an address outside this repository.
pub fn parse_release(json: &str, os: &str, arch: &str, repo_url: &str) -> Result<ReleaseInfo, String> {
    let allowed = format!("{}/", repo_url.trim_end_matches('/'));
    let value: Value = serde_json::from_str(json).map_err(|_| "The update server sent an unreadable answer.".to_string())?;
    let text = |key: &str| value.get(key).and_then(Value::as_str).unwrap_or_default();
    let tag = text("tag_name");
    if parse_version(tag).is_none() {
        return Err("The update server sent a release without a version.".into());
    }
    let page_url = text("html_url");
    let page_url = if page_url.starts_with(&allowed) { page_url.to_string() } else { String::new() };
    let tag_part = platform_tag(os, arch);
    let asset_url = value.get("assets").and_then(Value::as_array).and_then(|assets| {
        assets.iter().find_map(|asset| {
            let name = asset.get("name")?.as_str()?;
            let url = asset.get("browser_download_url")?.as_str()?;
            (tag_part.is_some_and(|tag| name.contains(tag)) && url.starts_with(&allowed)).then(|| url.to_string())
        })
    });
    Ok(ReleaseInfo { version: tag.trim_start_matches('v').to_string(), notes: text("body").to_string(), page_url, asset_url })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdatePhase {
    Idle,
    Checking,
    UpToDate,
    Available,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateState {
    pub phase: UpdatePhase,
    pub release: Option<ReleaseInfo>,
    pub error: String,
}

impl Default for UpdateState {
    fn default() -> Self {
        Self { phase: UpdatePhase::Idle, release: None, error: String::new() }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateEvent {
    CheckStarted,
    /// `None` when this version is the newest.
    CheckFinished(Option<ReleaseInfo>),
    CheckFailed { message: String, silent: bool },
}

pub fn reduce(state: UpdateState, event: UpdateEvent) -> UpdateState {
    match event {
        UpdateEvent::CheckStarted => UpdateState { phase: UpdatePhase::Checking, error: String::new(), ..state },
        UpdateEvent::CheckFinished(Some(release)) => UpdateState { phase: UpdatePhase::Available, release: Some(release), error: String::new() },
        UpdateEvent::CheckFinished(None) => UpdateState { phase: UpdatePhase::UpToDate, ..UpdateState::default() },
        // A failed quiet check at launch must not nag: back to idle with no message.
        UpdateEvent::CheckFailed { silent: true, .. } => UpdateState { phase: UpdatePhase::Idle, release: state.release, error: String::new() },
        UpdateEvent::CheckFailed { message, silent: false } => UpdateState { phase: UpdatePhase::Error, release: state.release, error: message },
    }
}

/// Decides the one quiet check per launch. The request (5 s after unlock) can arrive before the settings file
/// has been read; it then waits for the load, so a setting that is off never produces a check.
#[derive(Debug)]
pub struct LaunchGate {
    dev: bool,
    loaded: bool,
    enabled: bool,
    wanted: bool,
    checked: bool,
}

impl LaunchGate {
    pub fn new(dev: bool) -> Self {
        Self { dev, loaded: false, enabled: false, wanted: false, checked: false }
    }

    /// The launch timer fired. `true` means: check now.
    pub fn request(&mut self) -> bool {
        self.wanted = true;
        self.decide()
    }

    /// The settings file was (re)read. `true` means: a waiting request may check now.
    pub fn settings_loaded(&mut self, enabled: bool) -> bool {
        self.loaded = true;
        self.enabled = enabled;
        self.decide()
    }

    fn decide(&mut self) -> bool {
        if !self.wanted || !self.loaded {
            return false;
        }
        self.wanted = false;
        let run = should_check_at_launch(self.dev, self.enabled, self.checked);
        self.checked |= run;
        run
    }
}

/// The quiet launch check: release builds only, when the setting is on, once per launch.
pub fn should_check_at_launch(dev: bool, enabled: bool, already_checked: bool) -> bool {
    !dev && enabled && !already_checked
}

/// One line for the Settings popover.
pub fn status_line(state: &UpdateState) -> String {
    let version = state.release.as_ref().map(|r| r.version.as_str()).unwrap_or_default();
    match state.phase {
        UpdatePhase::Checking => "Checking for updates...".into(),
        UpdatePhase::UpToDate => "You are up to date.".into(),
        UpdatePhase::Available => format!("Update {version} available."),
        UpdatePhase::Error => state.error.clone(),
        UpdatePhase::Idle => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found() -> ReleaseInfo {
        ReleaseInfo { version: "1.0.1".into(), notes: "Fixes".into(), page_url: "https://github.com/o/r/releases/tag/v1.0.1".into(), asset_url: None }
    }
    fn run(events: Vec<UpdateEvent>) -> UpdateState {
        events.into_iter().fold(UpdateState::default(), reduce)
    }

    #[test]
    fn starts_idle() {
        assert_eq!(UpdateState::default().phase, UpdatePhase::Idle);
    }

    #[test]
    fn idle_to_checking_to_up_to_date() {
        assert_eq!(run(vec![UpdateEvent::CheckStarted]).phase, UpdatePhase::Checking);
        assert_eq!(run(vec![UpdateEvent::CheckStarted, UpdateEvent::CheckFinished(None)]).phase, UpdatePhase::UpToDate);
    }

    #[test]
    fn checking_to_available_keeps_the_release() {
        let state = run(vec![UpdateEvent::CheckStarted, UpdateEvent::CheckFinished(Some(found()))]);
        assert_eq!(state.phase, UpdatePhase::Available);
        assert_eq!(state.release, Some(found()));
    }

    #[test]
    fn a_manual_check_failure_is_an_error_with_the_message() {
        let state = run(vec![UpdateEvent::CheckStarted, UpdateEvent::CheckFailed { message: "offline".into(), silent: false }]);
        assert_eq!((state.phase, state.error.as_str()), (UpdatePhase::Error, "offline"));
    }

    #[test]
    fn a_silent_check_failure_goes_back_to_idle_with_no_message() {
        let state = run(vec![UpdateEvent::CheckStarted, UpdateEvent::CheckFailed { message: "offline".into(), silent: true }]);
        assert_eq!((state.phase, state.error.as_str()), (UpdatePhase::Idle, ""));
    }

    #[test]
    fn a_failed_check_keeps_an_update_found_earlier() {
        let state = run(vec![UpdateEvent::CheckFinished(Some(found())), UpdateEvent::CheckStarted, UpdateEvent::CheckFailed { message: "x".into(), silent: false }]);
        assert_eq!(state.release, Some(found()));
    }

    #[test]
    fn launch_gating() {
        assert!(should_check_at_launch(false, true, false));
        assert!(!should_check_at_launch(true, true, false), "never in a dev build");
        assert!(!should_check_at_launch(false, false, false), "never when the setting is off");
        assert!(!should_check_at_launch(false, true, true), "only once per launch");
    }

    #[test]
    fn status_line_has_a_text_per_phase() {
        let mut state = UpdateState::default();
        assert_eq!(status_line(&state), "");
        state.phase = UpdatePhase::Checking;
        assert_eq!(status_line(&state), "Checking for updates...");
        state.phase = UpdatePhase::UpToDate;
        assert_eq!(status_line(&state), "You are up to date.");
        state = run(vec![UpdateEvent::CheckFinished(Some(found()))]);
        assert_eq!(status_line(&state), "Update 1.0.1 available.");
        state = run(vec![UpdateEvent::CheckFailed { message: "offline".into(), silent: false }]);
        assert_eq!(status_line(&state), "offline");
    }

    #[test]
    fn versions_parse_and_compare_numerically() {
        assert_eq!(parse_version("v2.0.1"), Some((2, 0, 1)));
        assert_eq!(parse_version("2.0.1-rc.1"), Some((2, 0, 1)));
        assert_eq!(parse_version("2.0"), None);
        assert_eq!(parse_version("2.0.1.4"), None);
        assert_eq!(parse_version("latest"), None);
        assert!(is_newer("2.0.10", "2.0.9"), "10 is newer than 9, not a text compare");
        assert!(is_newer("v2.1.0", "2.0.9"));
        assert!(!is_newer("2.0.0", "2.0.0"));
        assert!(!is_newer("1.9.9", "2.0.0"));
        assert!(!is_newer("garbage", "2.0.0"));
    }

    const REPO: &str = "https://github.com/o/r";

    const RELEASE: &str = r#"{"tag_name":"v2.0.1","html_url":"https://github.com/o/r/releases/tag/v2.0.1","body":"Notes",
      "assets":[{"name":"S3-Commander-2.0.1-macos-arm64.dmg","browser_download_url":"https://github.com/o/r/releases/download/v2.0.1/S3-Commander-2.0.1-macos-arm64.dmg"},
                {"name":"S3-Commander-2.0.1-windows-x64.zip","browser_download_url":"https://github.com/o/r/releases/download/v2.0.1/S3-Commander-2.0.1-windows-x64.zip"}]}"#;

    #[test]
    fn a_release_picks_the_asset_of_this_platform() {
        let mac = parse_release(RELEASE, "macos", "aarch64", REPO).unwrap();
        assert_eq!((mac.version.as_str(), mac.notes.as_str()), ("2.0.1", "Notes"));
        assert!(mac.asset_url.unwrap().ends_with("macos-arm64.dmg"));
        assert!(parse_release(RELEASE, "windows", "x86_64", REPO).unwrap().asset_url.unwrap().ends_with("windows-x64.zip"));
        assert_eq!(parse_release(RELEASE, "macos", "x86_64", REPO).unwrap().asset_url, None, "no Intel file in this release");
        assert_eq!(parse_release(RELEASE, "linux", "x86_64", REPO).unwrap().asset_url, None);
    }

    #[test]
    fn links_off_github_are_dropped() {
        let json = r#"{"tag_name":"v2.0.1","html_url":"https://evil.example/x","assets":[{"name":"a-macos-arm64.dmg","browser_download_url":"http://evil.example/a"}]}"#;
        let release = parse_release(json, "macos", "aarch64", REPO).unwrap();
        assert_eq!((release.page_url.as_str(), release.asset_url), ("", None));
    }

    fn page_and_asset_for(url: &str) -> (String, Option<String>) {
        let json = format!(r#"{{"tag_name":"v2.0.1","html_url":"{url}tag","assets":[{{"name":"a-macos-arm64.dmg","browser_download_url":"{url}a.dmg"}}]}}"#);
        let release = parse_release(&json, "macos", "aarch64", REPO).unwrap();
        (release.page_url, release.asset_url)
    }

    #[test]
    fn only_links_inside_this_repository_are_kept() {
        let ok = page_and_asset_for("https://github.com/o/r/releases/");
        assert_eq!((ok.0.as_str(), ok.1.is_some()), ("https://github.com/o/r/releases/tag", true));
        for bad in ["https://github.com/other/r/", "https://github.com.evil.example/o/r/", "http://github.com/o/r/", "https://github.com/o/r-evil/", "https://github.com/o/rr/"] {
            assert_eq!(page_and_asset_for(bad), (String::new(), None), "{bad} must be dropped");
        }
    }

    #[test]
    fn the_repository_url_may_end_with_a_slash() {
        let json = r#"{"tag_name":"v2.0.1","html_url":"https://github.com/o/r/x"}"#;
        assert_eq!(parse_release(json, "macos", "aarch64", "https://github.com/o/r/").unwrap().page_url, "https://github.com/o/r/x");
    }

    #[test]
    fn a_pre_release_current_version_equals_its_final() {
        assert!(!is_newer("2.1.0", "2.1.0-rc.1"));
        assert!(is_newer("2.1.1", "2.1.0-rc.1"));
    }

    #[test]
    fn the_launch_gate_runs_once_after_the_settings_are_read() {
        let mut gate = LaunchGate::new(false);
        assert!(!gate.request(), "the settings are not loaded yet: wait, never guess");
        assert!(gate.settings_loaded(true), "the waiting request runs when the load says on");
        assert!(!gate.request(), "only once per launch");
        assert!(!gate.settings_loaded(true));
    }

    #[test]
    fn a_slow_load_that_says_off_never_produces_a_check() {
        let mut gate = LaunchGate::new(false);
        assert!(!gate.request());
        assert!(!gate.settings_loaded(false));
        assert!(!gate.request());
        assert!(!gate.settings_loaded(true), "a later reload does not revive the finished request");
    }

    #[test]
    fn the_launch_gate_is_closed_in_a_dev_build_and_after_a_check() {
        let mut dev = LaunchGate::new(true);
        dev.settings_loaded(true);
        assert!(!dev.request());
        let mut gate = LaunchGate::new(false);
        gate.settings_loaded(true);
        assert!(gate.request());
        assert!(!gate.request());
    }

    #[test]
    fn a_bad_answer_is_an_error() {
        assert!(parse_release("<html>", "macos", "aarch64", REPO).is_err());
        assert!(parse_release(r#"{"tag_name":"nightly"}"#, "macos", "aarch64", REPO).is_err());
        assert!(parse_release("{}", "macos", "aarch64", REPO).is_err());
    }
}
