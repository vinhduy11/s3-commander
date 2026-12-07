//! Headless interaction tests of the window root: unlock, focus, Lock, idle auto-lock, settings popover.

use std::cell::Cell;
use std::time::Duration;

use gpui::{Modifiers, TestAppContext, VisualTestContext, point, px};

use super::*;
use crate::test_support::{Sandbox, center, click, init, open, press, wait_until};

struct ManualClock(Cell<u64>);

impl Clock for ManualClock {
    fn now_ms(&self) -> u64 {
        self.0.get()
    }
}

struct Rig {
    sandbox: Sandbox,
    shell: Entity<AppShell>,
    clock: Rc<ManualClock>,
}

fn setup(cx: &mut TestAppContext) -> (Rig, &mut VisualTestContext) {
    init(cx);
    let mut sandbox = Sandbox::new(Some("pw"));
    let (backend, dir, events) = (sandbox.backend.clone(), sandbox.dir.path().to_path_buf(), sandbox.events.take().unwrap());
    let clock = Rc::new(ManualClock(Cell::new(1_000_000)));
    let c = clock.clone();
    let (shell, cx) = open(cx, move |window, cx| {
        let mut shell = AppShell::new(backend, dir, events, None, window, cx);
        shell.set_clock(c);
        shell
    });
    cx.update(|window, _| window.activate_window());
    wait_until(cx, |cx| shell.read_with(cx, |s, _| matches!(s.phase, Phase::Locked(_))));
    (Rig { sandbox, shell, clock }, cx)
}

impl Rig {
    fn unlock(&self, cx: &mut VisualTestContext) {
        cx.simulate_input("pw");
        press(cx, "enter");
        wait_until(cx, |cx| self.shell.read_with(cx, |s, _| matches!(s.phase, Phase::Unlocked(_))));
    }
    fn locked(&self, cx: &VisualTestContext) -> bool {
        self.shell.read_with(cx, |s, _| matches!(s.phase, Phase::Locked(_)))
    }
    fn settings_open(&self, cx: &VisualTestContext) -> bool {
        self.shell.read_with(cx, |s, _| s.settings_open)
    }
    fn active_panel_focused(&self, cx: &mut VisualTestContext) -> bool {
        self.shell.update_in(cx, |s, window, cx| {
            let browser = s.browser.as_ref().unwrap().read(cx);
            browser.active_panel_focused(window)
        })
    }
    /// The 1 s idle tick runs on the executor's fake time.
    fn tick(&self, cx: &mut VisualTestContext, seconds: u64) {
        self.clock.0.set(self.clock.0.get() + seconds * 1000);
        cx.executor().advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
    }
}

#[gpui::test]
async fn unlocking_puts_the_focus_on_the_active_panel(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    rig.unlock(cx);
    cx.run_until_parked();
    assert!(rig.active_panel_focused(cx), "keys work right after unlock without a click");
}

#[gpui::test]
async fn manage_profiles_and_back_returns_the_focus_to_the_panel(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    rig.unlock(cx);
    click(cx, "to-profiles");
    // The profile form's input may hold the focus when Back is pressed; here the focus is simply lost.
    cx.update(|window, _| window.blur());
    assert!(rig.shell.read_with(cx, |s, _| matches!(s.phase, Phase::Unlocked(View::Profiles(_)))));
    click(cx, "back");
    cx.run_until_parked();
    assert!(rig.active_panel_focused(cx));
}

#[gpui::test]
async fn lock_returns_to_the_master_key_screen_and_clears_the_browser(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    rig.unlock(cx);
    rig.shell.update(cx, |s, cx| {
        let browser = s.browser.clone().unwrap();
        browser.update(cx, |b, _| b.top_error = "old error".into());
    });
    click(cx, "lock");
    wait_until(cx, |cx| rig.locked(cx));
    assert!(!rig.sandbox.backend.state.vault_status().unlocked);
    rig.shell.read_with(cx, |s, cx| {
        let browser = s.browser.as_ref().unwrap().read(cx);
        assert!(browser.top_error.is_empty());
        assert!(browser.profiles.is_empty());
        assert_eq!(browser.store.read(|state| state.profile_id.clone()), None);
    });
    // The master key screen takes typing at once, and unlocking again works.
    rig.unlock(cx);
}

#[gpui::test]
async fn idle_auto_lock_fires_after_the_chosen_time_and_activity_postpones_it(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    rig.unlock(cx);
    click(cx, "settings");
    assert!(rig.settings_open(cx));
    click(cx, "auto-lock-1");
    // The saved choice reaches the timer through the settings event.
    wait_until(cx, |cx| rig.shell.read_with(cx, |s, _| s.idle.minutes() == 1));
    rig.tick(cx, 30);
    assert!(!rig.locked(cx));
    // A mouse move is activity: the minute starts over.
    cx.simulate_mouse_move(point(px(5.), px(5.)), None, Modifiers::none());
    rig.tick(cx, 40);
    assert!(!rig.locked(cx), "70 s since the start but only 40 s since the last activity");
    rig.tick(cx, 30);
    wait_until(cx, |cx| rig.locked(cx));
    assert!(!rig.sandbox.backend.state.vault_status().unlocked);
}

#[gpui::test]
async fn never_does_not_lock(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    rig.unlock(cx);
    click(cx, "settings");
    click(cx, "auto-lock-0");
    wait_until(cx, |cx| rig.shell.read_with(cx, |s, _| s.idle.minutes() == 0));
    rig.tick(cx, 24 * 3600);
    assert!(!rig.locked(cx));
}

#[gpui::test]
async fn settings_closes_with_escape_click_away_and_the_button(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    rig.unlock(cx);
    click(cx, "settings");
    assert!(rig.settings_open(cx));
    press(cx, "escape");
    assert!(!rig.settings_open(cx));
    click(cx, "settings");
    assert!(rig.settings_open(cx));
    // Click away: anywhere outside the popover, below the top bar on the left.
    let bar = center(cx, "settings");
    cx.simulate_click(point(px(30.), bar.y + px(200.)), Modifiers::none());
    assert!(!rig.settings_open(cx));
    click(cx, "settings");
    click(cx, "settings");
    assert!(!rig.settings_open(cx), "the button toggles");
}

#[gpui::test]
async fn unlocking_again_after_a_lock_focuses_the_panel_too(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    rig.unlock(cx);
    click(cx, "lock");
    wait_until(cx, |cx| rig.locked(cx));
    rig.unlock(cx);
    cx.run_until_parked();
    assert!(rig.active_panel_focused(cx));
}

#[gpui::test]
async fn clicking_inside_the_settings_popover_keeps_it_open(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    rig.unlock(cx);
    click(cx, "settings");
    click(cx, "auto-lock-5");
    assert!(rig.settings_open(cx), "a click on a choice must not count as click-away");
    wait_until(cx, |cx| rig.shell.read_with(cx, |s, _| s.idle.minutes() == 5));
}

/// Two sandbox folders in the panels (never the home directory): left has a.txt, right is empty.
fn open_sandbox_folders(rig: &Rig, cx: &mut VisualTestContext) -> (PathBuf, PathBuf) {
    let (left, right) = (rig.sandbox.dir.path().join("left"), rig.sandbox.dir.path().join("right"));
    std::fs::create_dir_all(&left).unwrap();
    std::fs::create_dir_all(&right).unwrap();
    std::fs::write(left.join("a.txt"), "hello").unwrap();
    let (l, r) = (left.to_string_lossy().to_string(), right.to_string_lossy().to_string());
    rig.shell.update_in(cx, |s, window, cx| {
        let browser = s.browser.clone().unwrap();
        browser.update(cx, |b, cx| b.dev_setup(l, r, String::new(), window, cx));
    });
    wait_until(cx, |cx| rig.shell.read_with(cx, |s, cx| s.browser.as_ref().unwrap().read(cx).store.read(|state| state.left.row_count() == 2 && state.right.path.ends_with("right"))));
    (left, right)
}

#[gpui::test]
async fn a_copy_started_with_f5_runs_through_the_shell_and_shows_in_the_queue(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    rig.unlock(cx);
    let (_, right) = open_sandbox_folders(&rig, cx);
    click(cx, "row-0-1");
    press(cx, "f5");
    wait_until(cx, |cx| rig.shell.read_with(cx, |s, cx| matches!(s.browser.as_ref().unwrap().read(cx).ops.store.dialog(), Some(crate::ops::ops_store::Dialog::Plan { .. }))));
    press(cx, "enter");
    // The job's events come over the channel the shell consumes, so the row appears and finishes by itself.
    wait_until(cx, |cx| {
        cx.executor().advance_clock(Duration::from_millis(100)); // the shell coalesces job events on a timer
        rig.shell.read_with(cx, |s, cx| s.browser.as_ref().unwrap().read(cx).ops.queue.read(|q| q.jobs.iter().any(|j| j.snapshot.state == s3_commander_core::transfer_job::JobState::Done)))
    });
    assert_eq!(std::fs::read_to_string(right.join("a.txt")).unwrap(), "hello");
    wait_until(cx, |cx| rig.shell.read_with(cx, |s, cx| s.browser.as_ref().unwrap().read(cx).store.read(|state| state.right.row_count() == 2)));
}

#[gpui::test]
async fn lock_closes_the_dialog_and_forgets_the_queue_after_the_vault_is_locked(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    rig.unlock(cx);
    open_sandbox_folders(&rig, cx);
    press(cx, "f7");
    rig.shell.update(cx, |s, cx| {
        let browser = s.browser.clone().unwrap();
        browser.update(cx, |b, _| b.ops.queue.apply_state(crate::queue::queue_fixtures::with_state("old", s3_commander_core::transfer_job::JobState::Failed)));
    });
    assert!(rig.shell.read_with(cx, |s, cx| s.browser.as_ref().unwrap().read(cx).ops.store.is_open()));
    // The dialog's scrim covers the top bar, so the Lock button cannot be clicked; the idle auto-lock takes the same path.
    rig.shell.update_in(cx, |s, window, cx| s.lock(window, cx));
    wait_until(cx, |cx| rig.locked(cx));
    rig.shell.read_with(cx, |s, cx| {
        let browser = s.browser.as_ref().unwrap().read(cx);
        assert!(!browser.ops.store.is_open(), "no stale question waits behind the lock screen");
        assert!(browser.ops.queue.read(|q| q.jobs.is_empty()));
    });
}

#[gpui::test]
async fn after_lock_and_unlock_the_queue_takes_job_events_again(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    rig.unlock(cx);
    click(cx, "lock");
    wait_until(cx, |cx| rig.locked(cx));
    rig.unlock(cx);
    rig.shell.update(cx, |s, cx| {
        let browser = s.browser.clone().unwrap();
        browser.update(cx, |b, _| b.ops.queue.apply_state(crate::queue::queue_fixtures::with_state("again", s3_commander_core::transfer_job::JobState::Running)));
    });
    let rows = rig.shell.read_with(cx, |s, cx| s.browser.as_ref().unwrap().read(cx).ops.queue.read(|q| q.jobs.len()));
    assert_eq!(rows, 1, "the queue was reopened by the unlock");
}

#[gpui::test]
async fn a_copy_after_lock_and_unlock_finishes_and_refreshes_the_panel(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    rig.unlock(cx);
    click(cx, "lock");
    wait_until(cx, |cx| rig.locked(cx));
    rig.unlock(cx);
    let (_, right) = open_sandbox_folders(&rig, cx);
    click(cx, "row-0-1");
    press(cx, "f5");
    wait_until(cx, |cx| rig.shell.read_with(cx, |s, cx| matches!(s.browser.as_ref().unwrap().read(cx).ops.store.dialog(), Some(crate::ops::ops_store::Dialog::Plan { .. }))));
    press(cx, "enter");
    wait_until(cx, |cx| {
        cx.executor().advance_clock(Duration::from_millis(100));
        rig.shell.read_with(cx, |s, cx| s.browser.as_ref().unwrap().read(cx).ops.queue.read(|q| q.jobs.iter().any(|j| j.snapshot.state == s3_commander_core::transfer_job::JobState::Done)))
    });
    assert_eq!(std::fs::read_to_string(right.join("a.txt")).unwrap(), "hello");
    wait_until(cx, |cx| rig.shell.read_with(cx, |s, cx| s.browser.as_ref().unwrap().read(cx).store.read(|state| state.right.row_count() == 2)));
}

#[gpui::test]
async fn lock_keeps_unsaved_viewer_edits_but_no_widget_and_unlock_shows_them_again(cx: &mut TestAppContext) {
    use crate::viewer::viewer_store::{ViewerMode, ViewerSession, ViewerSource, ViewerView};
    let (rig, cx) = setup(cx);
    rig.unlock(cx);
    let browser = rig.shell.read_with(cx, |s, _| s.browser.clone().unwrap());
    let session = ViewerSession {
        side: crate::browse::types::Side::Left,
        profile_id: None,
        name: "a.txt".into(),
        kind: crate::viewer::text_kind::FileKind::Text,
        mode: ViewerMode::Edit,
        source: ViewerSource::Local { path: "/x/a.txt".into() },
        stamp: String::new(),
        bom: false,
        line_ending: crate::viewer::text_kind::LineEnding::Lf,
        saved_text: "saved".into(),
        text: "unsaved secret".into(),
        view: ViewerView::Text,
        delimiter: crate::viewer::csv::Delimiter::Comma,
        header_row: true,
        wrap: false,
        saving: false,
        guard: None,
        close_after_save: false,
        error: String::new(),
    };
    browser.read_with(cx, |b, _| b.ops.viewer.set_session(Some(session)));
    crate::test_support::settle(cx);
    assert!(browser.read_with(cx, |b, cx| b.viewer_view.read(cx).has_widgets()), "the editor is drawn");
    // the top bar is covered while a viewer is open, so the lock comes from the idle path
    rig.shell.update_in(cx, |shell, window, cx| shell.lock(window, cx));
    wait_until(cx, |cx| rig.locked(cx));
    crate::test_support::settle(cx);
    assert!(browser.read_with(cx, |b, cx| !b.viewer_view.read(cx).has_widgets()), "no widget holds the text on the lock screen");
    assert_eq!(browser.read_with(cx, |b, _| b.ops.viewer.session().map(|s| s.text)), Some("unsaved secret".into()), "the edits are kept in memory");
    rig.unlock(cx);
    crate::test_support::settle(cx);
    assert!(browser.read_with(cx, |b, cx| b.viewer_view.read(cx).editor_text(cx)).unwrap_or_default().contains("unsaved secret"), "restored after unlock");
}

struct FakeReleases(&'static str);

impl s3_commander_core::update_check::ReleaseSource for FakeReleases {
    fn latest_release_json(&self) -> s3_commander_core::update_check::SourceFuture {
        let json = self.0.to_string();
        Box::pin(async move { Ok(json) })
    }
}

#[gpui::test]
async fn a_manual_update_check_offers_the_newer_release_in_the_toolbar(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    rig.unlock(cx);
    rig.shell.update(cx, |shell, cx| {
        shell.settings.update(cx, |panel, _| panel.set_source(Arc::new(FakeReleases(r#"{"tag_name":"v99.0.0","html_url":"https://github.com/o/r/releases/tag/v99.0.0","assets":[]}"#))));
    });
    click(cx, "settings");
    click(cx, "update-check");
    wait_until(cx, |cx| rig.shell.read_with(cx, |s, cx| s.settings.read(cx).update_available() == Some("99.0.0")));
    cx.run_until_parked();
    assert!(center(cx, "update-available").x > px(0.), "the toolbar names the update");
    assert!(center(cx, "update-download").x > px(0.), "the popover offers the download");
}

fn dirty_session() -> crate::viewer::viewer_store::ViewerSession {
    use crate::viewer::viewer_store::{ViewerMode, ViewerSession, ViewerSource, ViewerView};
    ViewerSession {
        side: crate::browse::types::Side::Left,
        profile_id: None,
        name: "a.txt".into(),
        kind: crate::viewer::text_kind::FileKind::Text,
        mode: ViewerMode::Edit,
        source: ViewerSource::Local { path: "/x/a.txt".into() },
        stamp: String::new(),
        bom: false,
        line_ending: crate::viewer::text_kind::LineEnding::Lf,
        saved_text: "saved".into(),
        text: "saved plus".into(),
        view: ViewerView::Text,
        delimiter: crate::viewer::csv::Delimiter::Comma,
        header_row: true,
        wrap: false,
        saving: false,
        guard: None,
        close_after_save: false,
        error: String::new(),
    }
}

#[gpui::test]
async fn the_toolbar_does_nothing_behind_an_open_viewer(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    rig.unlock(cx);
    let browser = rig.shell.read_with(cx, |s, _| s.browser.clone().unwrap());
    browser.read_with(cx, |b, _| b.ops.viewer.set_session(Some(dirty_session())));
    crate::test_support::settle(cx);
    for id in ["to-profiles", "settings", "about", "lock"] {
        click(cx, id);
        crate::test_support::settle(cx);
    }
    assert!(rig.shell.read_with(cx, |s, _| matches!(s.phase, Phase::Unlocked(View::Browser))), "Manage profiles and Lock did not act");
    assert!(!rig.settings_open(cx), "Settings did not open");
    assert!(!rig.shell.read_with(cx, |s, _| s.about_store.is_open()), "About did not open");
    assert!(browser.read_with(cx, |b, _| b.ops.viewer.is_open()));
}

#[gpui::test]
async fn closing_about_over_a_viewer_gives_the_keyboard_back_to_the_editor(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    rig.unlock(cx);
    let browser = rig.shell.read_with(cx, |s, _| s.browser.clone().unwrap());
    browser.read_with(cx, |b, _| b.ops.viewer.set_session(Some(dirty_session())));
    crate::test_support::settle(cx);
    rig.shell.update(cx, |s, cx| s.open_about(cx));
    wait_until(cx, |cx| rig.shell.read_with(cx, |s, _| s.about_store.is_open()));
    crate::test_support::settle(cx);
    press(cx, "escape");
    crate::test_support::settle(cx);
    assert!(!rig.shell.read_with(cx, |s, _| s.about_store.is_open()));
    assert!(browser.read_with(cx, |b, _| b.ops.viewer.is_open()), "Esc closed only the About dialog");
    // no click: Esc in the viewer reaches the viewer (it asks about the unsaved text)
    press(cx, "escape");
    crate::test_support::settle(cx);
    assert_eq!(browser.read_with(cx, |b, _| b.ops.viewer.session().and_then(|s| s.guard)), Some(crate::viewer::viewer_store::ViewerGuard::Close));
}

#[gpui::test]
async fn about_copy_reaches_the_system_clipboard(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    rig.unlock(cx);
    rig.shell.update(cx, |s, cx| s.open_about(cx));
    wait_until(cx, |cx| rig.shell.read_with(cx, |s, _| s.about_store.is_open()));
    crate::test_support::settle(cx);
    click(cx, "about-copy");
    crate::test_support::settle(cx);
    let copied = cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default();
    assert!(copied.starts_with("S3 Commander"), "{copied:?}");
}
