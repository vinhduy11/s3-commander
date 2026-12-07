//! The quiet update check at launch, through the real shell: when it runs and when it must not. A counting
//! fake replaces GitHub; the tests are debug builds, so a release-like gate is set with `set_dev(false)`.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use gpui::{TestAppContext, VisualTestContext};
use s3_commander_core::settings::AppSettings;
use s3_commander_core::update_check::{ReleaseSource, SourceFuture};

use super::*;
use crate::test_support::{Sandbox, click, init, open, press, wait_until};

struct Counting(Arc<AtomicUsize>);

impl ReleaseSource for Counting {
    fn latest_release_json(&self) -> SourceFuture {
        self.0.fetch_add(1, Ordering::SeqCst);
        Box::pin(async { Ok(r#"{"tag_name":"v1.0.0","html_url":"https://github.com/o/r/x"}"#.to_string()) })
    }
}

struct Rig {
    shell: Entity<AppShell>,
    calls: Arc<AtomicUsize>,
    _sandbox: Sandbox,
}

fn setup(cx: &mut TestAppContext, enabled: bool, dev: Option<bool>) -> (Rig, &mut VisualTestContext) {
    init(cx);
    let mut sandbox = Sandbox::new(Some("pw"));
    sandbox.backend.state.settings_set(AppSettings { check_updates_at_launch: enabled, ..AppSettings::default() }).unwrap();
    let (backend, dir, events) = (sandbox.backend.clone(), sandbox.dir.path().to_path_buf(), sandbox.events.take().unwrap());
    let (shell, cx) = open(cx, move |window, cx| AppShell::new(backend, dir, events, None, window, cx));
    let calls = Arc::new(AtomicUsize::new(0));
    let fake = Arc::new(Counting(calls.clone()));
    shell.update(cx, |shell, cx| {
        shell.settings.update(cx, |panel, _| {
            panel.set_source(fake);
            if let Some(dev) = dev {
                panel.set_dev(dev);
            }
        })
    });
    cx.update(|window, _| window.activate_window());
    wait_until(cx, |cx| shell.read_with(cx, |s, _| matches!(s.phase, Phase::Locked(_))));
    (Rig { shell, calls, _sandbox: sandbox }, cx)
}

impl Rig {
    fn unlock(&self, cx: &mut VisualTestContext) {
        cx.simulate_input("pw");
        press(cx, "enter");
        wait_until(cx, |cx| self.shell.read_with(cx, |s, _| matches!(s.phase, Phase::Unlocked(_))));
        // The settings load of the unlock, then the 5 s launch timer.
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_secs(6));
        cx.run_until_parked();
    }
    fn calls(&self, cx: &mut VisualTestContext) -> usize {
        // The check itself runs on the app's tokio runtime: give it real time before counting.
        std::thread::sleep(Duration::from_millis(300));
        cx.run_until_parked();
        self.calls.load(Ordering::SeqCst)
    }
}

#[gpui::test]
async fn the_check_runs_once_after_unlock_when_enabled(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, true, Some(false));
    rig.unlock(cx);
    assert_eq!(rig.calls(cx), 1);
}

#[gpui::test]
async fn the_check_does_not_run_when_the_setting_is_off(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, false, Some(false));
    rig.unlock(cx);
    assert_eq!(rig.calls(cx), 0);
}

#[gpui::test]
async fn the_check_does_not_run_in_a_dev_build(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, true, Some(true));
    rig.unlock(cx);
    assert_eq!(rig.calls(cx), 0);
}

#[gpui::test]
async fn lock_and_unlock_in_one_launch_checks_only_once(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, true, Some(false));
    rig.unlock(cx);
    assert_eq!(rig.calls(cx), 1);
    click(cx, "lock");
    wait_until(cx, |cx| rig.shell.read_with(cx, |s, _| matches!(s.phase, Phase::Locked(_))));
    rig.unlock(cx);
    assert_eq!(rig.calls(cx), 1, "the second unlock of the same launch does not check again");
}

#[gpui::test]
async fn a_debug_build_is_a_dev_gate_by_default(cx: &mut TestAppContext) {
    // No `set_dev`: the panel's own default, `cfg!(debug_assertions)`, which is true in tests.
    let (rig, cx) = setup(cx, true, None);
    rig.unlock(cx);
    assert_eq!(rig.calls(cx), 0);
}
