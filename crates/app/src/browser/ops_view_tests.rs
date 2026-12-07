//! Headless interaction tests of the operation views inside the browser: dialogs and their keys, the
//! queue panel, the toast, drag and drop. Everything runs on a tempdir; "delete" goes to a trash folder
//! inside it (never the OS Trash) and the vault and servers are never touched.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext};
use s3_commander_core::channel_sink::JobEvent;
use s3_commander_core::local::DroppedPath;
use s3_commander_core::local_ops::TrashBin;
use s3_commander_core::transfer_job::{JobState, ProgressEvent};
use s3_commander_core::transfer_plan::{ConflictPolicy, ItemFailure, Location, Mode, PlanSummary, TopItem, TransferRequest};
use s3_commander_core::transfer_run::{DeleteReport, RunReport};
use tokio::sync::mpsc::UnboundedReceiver;

use super::*;
use crate::browse::app_state_api::joined;
use crate::browse::browse_api::ApiFuture;
use crate::browse::fake_api::ManualClock;
use crate::browse::panel_state::PanelState;
use crate::browse::types::PanelEntry;
use crate::ops::ops_api::{AppStateOpsApi, OpsApi};
use crate::ops::ops_store::{Dialog, NameKind};
use crate::ops::spawner::BackendSpawner;
use crate::queue::queue_api::{AppStateQueueApi, QueueApi, fake::FakeQueueApi};
use crate::queue::queue_fixtures::with_state;
use crate::test_support::{Sandbox, center, click, init, open, press, press_char, settle, wait_until};

const L: Side = Side::Left;
const R: Side = Side::Right;

/// "Moves to the Trash" by renaming into a folder of the sandbox.
struct DirTrash(PathBuf);

impl TrashBin for DirTrash {
    fn move_to_trash(&self, path: &Path) -> Result<(), String> {
        std::fs::create_dir_all(&self.0).map_err(|err| err.to_string())?;
        std::fs::rename(path, self.0.join(path.file_name().unwrap())).map_err(|err| err.to_string())
    }
}

/// The real operations on the sandbox, except delete, which uses `DirTrash`.
struct SandboxOps {
    real: AppStateOpsApi,
    backend: Arc<Backend>,
    trash: PathBuf,
    deletes: Arc<std::sync::atomic::AtomicUsize>,
}

impl OpsApi for SandboxOps {
    fn transfer_preview(&self, profile_id: Option<String>, request: TransferRequest) -> ApiFuture<PlanSummary> {
        self.real.transfer_preview(profile_id, request)
    }
    fn items_delete(&self, profile_id: Option<String>, location: Location, items: Vec<TopItem>) -> ApiFuture<DeleteReport> {
        self.deletes.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let trash = DirTrash(self.trash.clone());
        joined(self.backend.run(move |state| async move { state.items_delete_with(&trash, profile_id.as_deref(), &location, &items).await }))
    }
    fn folder_create(&self, profile_id: Option<String>, location: Location, name: String) -> ApiFuture<()> {
        self.real.folder_create(profile_id, location, name)
    }
    fn item_rename(&self, profile_id: Option<String>, location: Location, item: TopItem, new_name: String) -> ApiFuture<RunReport> {
        self.real.item_rename(profile_id, location, item, new_name)
    }
    fn local_stat_paths(&self, paths: Vec<String>) -> ApiFuture<Vec<DroppedPath>> {
        self.real.local_stat_paths(paths)
    }
}

struct Rig {
    sandbox: Sandbox,
    view: Entity<BrowserView>,
    clock: Arc<ManualClock>,
    fake_queue: Arc<FakeQueueApi>,
    events: UnboundedReceiver<JobEvent>,
    left: PathBuf,
    right: PathBuf,
    trash: PathBuf,
    deletes: Arc<std::sync::atomic::AtomicUsize>,
}

/// Left: alpha/ (inner.txt), beta/, a.txt b.txt c.log d.md. Right: x/, y.txt.
fn make_tree(root: &Path) -> (PathBuf, PathBuf) {
    let (left, right) = (root.join("left"), root.join("right"));
    std::fs::create_dir_all(left.join("alpha")).unwrap();
    std::fs::create_dir_all(left.join("beta")).unwrap();
    std::fs::write(left.join("alpha/inner.txt"), "i").unwrap();
    for name in ["a.txt", "b.txt", "c.log", "d.md"] {
        std::fs::write(left.join(name), name).unwrap();
    }
    std::fs::create_dir_all(right.join("x")).unwrap();
    std::fs::write(right.join("y.txt"), "y").unwrap();
    (left, right)
}

/// `real_queue`: jobs really run on the backend (their events are pumped by `Rig::pump`); otherwise the
/// queue backend is a scripted fake and a test feeds the queue by hand.
fn setup(cx: &mut TestAppContext, real_queue: bool) -> (Rig, &mut VisualTestContext) {
    init(cx);
    let mut sandbox = Sandbox::new(None);
    let events = sandbox.events.take().unwrap();
    let (left, right) = make_tree(sandbox.dir.path());
    let trash = sandbox.dir.path().join("trash");
    let (backend, data) = (sandbox.backend.clone(), sandbox.dir.path().join("data"));
    let clock = Arc::new(ManualClock::default());
    clock.set(10_000);
    let fake_queue = FakeQueueApi::new();
    let deletes = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (b, c, q, t, d) = (backend.clone(), clock.clone(), fake_queue.clone(), trash.clone(), deletes.clone());
    let (view, cx) = open(cx, move |window, cx| {
        BrowserView::with_ops(
            b.clone(),
            data,
            move |store| {
                let api = Arc::new(SandboxOps { real: AppStateOpsApi::new(b.clone()), backend: b.clone(), trash: t, deletes: d });
                let queue_api: Arc<dyn QueueApi> = if real_queue { Arc::new(AppStateQueueApi::new(b.clone())) } else { q };
                Ops::with_parts(store, api, queue_api, Arc::new(BackendSpawner(b)), c)
            },
            window,
            cx,
        )
    });
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    let (l, r) = (left.to_string_lossy().to_string(), right.to_string_lossy().to_string());
    view.update_in(cx, |view, window, cx| view.dev_setup(l, r, String::new(), window, cx));
    wait_until(cx, |cx| view.read_with(cx, |v, _| v.store.read(|s| s.left.row_count() == 7 && s.right.row_count() == 3)));
    (Rig { sandbox, view, clock, fake_queue, events, left, right, trash, deletes }, cx)
}

impl Rig {
    fn dialog(&self, cx: &VisualTestContext) -> Option<Dialog> {
        self.view.read_with(cx, |v, _| v.ops.store.dialog())
    }
    fn dialog_name(&self, cx: &VisualTestContext) -> &'static str {
        match self.dialog(cx) {
            None => "none",
            Some(Dialog::Delete { .. }) => "delete",
            Some(Dialog::Name { .. }) => "name",
            Some(Dialog::Plan { .. }) => "plan",
            Some(Dialog::Conflicts { .. }) => "conflicts",
            Some(Dialog::SelectPattern { .. }) => "pattern",
            Some(Dialog::Busy { .. }) => "busy",
            Some(Dialog::Result { .. }) => "result",
        }
    }
    fn wait_dialog(&self, cx: &mut VisualTestContext, name: &str) {
        wait_until(cx, |cx| self.dialog_name(cx) == name);
        cx.run_until_parked();
    }
    fn cursor(&self, cx: &VisualTestContext, side: Side) -> usize {
        self.view.read_with(cx, |v, _| v.store.read(|s| s.panel(side).cursor))
    }
    fn marked(&self, cx: &VisualTestContext, side: Side) -> Vec<String> {
        self.view.read_with(cx, |v, _| v.store.read(|s| s.panel(side).marked.iter().cloned().collect()))
    }
    fn names(&self, cx: &VisualTestContext, side: Side) -> Vec<String> {
        self.view.read_with(cx, |v, _| v.store.read(|s| s.panel(side).entries.iter().map(|e| e.name.clone()).collect()))
    }
    fn toast(&self, cx: &VisualTestContext) -> Option<(String, bool)> {
        self.view.read_with(cx, |v, _| v.ops.toast.current().map(|t| (t.message, t.ok)))
    }
    fn panel_focused(&self, cx: &mut VisualTestContext) -> bool {
        self.view.update_in(cx, |view, window, _| view.active_panel_focused(window))
    }
    fn queue_states(&self, cx: &VisualTestContext) -> Vec<(String, JobState)> {
        self.view.read_with(cx, |v, _| v.ops.queue.read(|q| q.jobs.iter().map(|j| (j.snapshot.id.clone(), j.snapshot.state)).collect()))
    }
    /// Hands the backend's job events to the queue (the app shell does this in the real app).
    fn pump(&mut self, cx: &mut VisualTestContext) {
        let mut batch = Vec::new();
        while let Ok(event) = self.events.try_recv() {
            batch.push(event);
        }
        if !batch.is_empty() {
            self.view.update(cx, |v, _| v.ops.job_consumer().consume(batch));
        }
    }
    fn wait_jobs_finished(&mut self, cx: &mut VisualTestContext) {
        let start = std::time::Instant::now();
        loop {
            self.pump(cx);
            cx.run_until_parked();
            let states = self.queue_states(cx);
            if !states.is_empty() && states.iter().all(|(_, s)| s.is_finished()) {
                return;
            }
            assert!(start.elapsed().as_secs() < 15, "job did not finish: {states:?}");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
}

fn row(side: usize, index: usize) -> String {
    format!("row-{side}-{index}")
}

fn type_text(cx: &mut VisualTestContext, text: &str) {
    cx.simulate_input(text);
}

// ---- F7 new folder, Esc ----------------------------------------------------------------------------------

#[gpui::test]
async fn f7_opens_the_name_dialog_and_typing_a_name_with_enter_creates_the_folder(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, false);
    click(cx, &row(0, 3));
    press(cx, "f7");
    rig.wait_dialog(cx, "name");
    assert!(matches!(rig.dialog(cx), Some(Dialog::Name { kind: NameKind::NewFolder, .. })));
    assert!(cx.debug_bounds("dialog").is_some(), "the dialog is drawn");
    type_text(cx, "made");
    press(cx, "enter");
    wait_until(cx, |cx| rig.dialog_name(cx) == "none");
    assert!(rig.left.join("made").is_dir(), "created on disk");
    wait_until(cx, |cx| rig.names(cx, L).contains(&"made".to_string()));
    assert!(rig.panel_focused(cx), "the keyboard is back on the panel");
}

#[gpui::test]
async fn an_empty_name_keeps_the_dialog_open_with_an_error(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, false);
    press(cx, "f7");
    rig.wait_dialog(cx, "name");
    press(cx, "enter");
    cx.run_until_parked();
    assert!(matches!(rig.dialog(cx), Some(Dialog::Name { ref error, .. }) if error == "Enter a name"), "{:?}", rig.dialog(cx));
}

#[gpui::test]
async fn esc_cancels_the_name_dialog_and_creates_nothing(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, false);
    press(cx, "f7");
    rig.wait_dialog(cx, "name");
    type_text(cx, "nope");
    press(cx, "escape");
    cx.run_until_parked();
    assert_eq!(rig.dialog_name(cx), "none");
    assert!(!rig.left.join("nope").exists());
    assert!(rig.panel_focused(cx));
}

#[gpui::test]
async fn the_f_key_bar_buttons_open_the_same_dialogs(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, false);
    click(cx, "fkey-5"); // F7
    rig.wait_dialog(cx, "name");
    click(cx, "dialog-cancel");
    cx.run_until_parked();
    assert_eq!(rig.dialog_name(cx), "none");
}

#[gpui::test]
async fn f2_renames_the_cursor_row_through_the_dialog(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, false);
    click(cx, &row(0, 3)); // a.txt
    press(cx, "f2");
    rig.wait_dialog(cx, "name");
    assert!(matches!(rig.dialog(cx), Some(Dialog::Name { kind: NameKind::Rename, ref initial, .. }) if initial == "a.txt"));
    // The old name is selected, so typing replaces it.
    cx.run_until_parked();
    type_text(cx, "z.txt");
    press(cx, "enter");
    wait_until(cx, |cx| rig.dialog_name(cx) == "none");
    let listing: Vec<_> = std::fs::read_dir(&rig.left).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert!(rig.left.join("z.txt").exists() && !rig.left.join("a.txt").exists(), "{listing:?}");
}

// ---- F8 delete ---------------------------------------------------------------------------------------------

#[gpui::test]
async fn f8_shows_the_confirm_and_enter_moves_the_item_to_the_fake_trash(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, false);
    click(cx, &row(0, 3)); // a.txt
    press(cx, "f8");
    rig.wait_dialog(cx, "delete");
    assert!(matches!(rig.dialog(cx), Some(Dialog::Delete { permanent: false, .. })));
    assert!(rig.left.join("a.txt").exists(), "nothing is deleted before the confirm");
    press(cx, "enter");
    wait_until(cx, |cx| rig.dialog_name(cx) == "none");
    assert!(!rig.left.join("a.txt").exists());
    assert!(rig.trash.join("a.txt").exists(), "it went to the fake trash inside the sandbox");
    wait_until(cx, |cx| !rig.names(cx, L).contains(&"a.txt".to_string()));
}

#[gpui::test]
async fn esc_on_the_delete_confirm_deletes_nothing(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, false);
    click(cx, &row(0, 3));
    press(cx, "f8");
    rig.wait_dialog(cx, "delete");
    press(cx, "escape");
    cx.run_until_parked();
    assert_eq!(rig.dialog_name(cx), "none");
    assert!(rig.left.join("a.txt").exists() && !rig.trash.exists());
}

#[gpui::test]
async fn the_delete_confirm_starts_on_the_confirm_button_and_cancel_is_a_click_away(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, false);
    click(cx, &row(0, 3));
    press(cx, "f8");
    rig.wait_dialog(cx, "delete");
    click(cx, "dialog-cancel");
    cx.run_until_parked();
    assert_eq!(rig.dialog_name(cx), "none");
    assert!(rig.left.join("a.txt").exists());
    press(cx, "f8");
    rig.wait_dialog(cx, "delete");
    click(cx, "dialog-move-to-trash");
    wait_until(cx, |cx| rig.dialog_name(cx) == "none");
    assert!(rig.trash.join("a.txt").exists());
}

// ---- focus trap --------------------------------------------------------------------------------------------

#[gpui::test]
async fn tab_stays_inside_the_dialog_and_keys_do_not_reach_the_panels(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, false);
    click(cx, &row(0, 3));
    press(cx, "f8");
    rig.wait_dialog(cx, "delete");
    let focused = |cx: &mut VisualTestContext, name: &str| -> bool {
        let (view, name) = (rig.view.clone(), name.to_string());
        view.update_in(cx, |v, window, _| {
            let ui = v.dialog_ui.as_ref().unwrap();
            let ix = ui.spec.buttons().position(|b| b.label == name).unwrap();
            ui.buttons[ix].is_focused(window)
        })
    };
    assert!(focused(cx, "Move to Trash"), "the confirm button has the initial focus");
    press(cx, "tab");
    assert!(focused(cx, "Cancel"), "tab wraps to the first control");
    press(cx, "shift-tab");
    assert!(focused(cx, "Move to Trash"), "shift-tab wraps back");
    // Keys behind the dialog do nothing.
    let cursor = rig.cursor(cx, L);
    press(cx, "down down f7 f5");
    press(cx, "tab tab tab");
    assert_eq!(rig.cursor(cx, L), cursor);
    assert_eq!(rig.dialog_name(cx), "delete", "F7 and F5 did not replace the dialog");
    assert!(!rig.panel_focused(cx));
    // Enter on a focused Cancel button cancels instead of confirming.
    press(cx, "tab");
    if !focused(cx, "Cancel") {
        press(cx, "tab");
    }
    assert!(focused(cx, "Cancel"));
    press(cx, "enter");
    cx.run_until_parked();
    assert_eq!(rig.dialog_name(cx), "none");
    assert!(rig.left.join("a.txt").exists());
}

#[gpui::test]
async fn a_busy_dialog_ignores_esc_and_holds_the_keyboard(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, false);
    rig.view.update(cx, |v, _| v.ops.store.set_dialog(Some(Dialog::Busy { label: "Deleting...".into() })));
    cx.run_until_parked();
    press(cx, "escape f7 down");
    assert_eq!(rig.dialog_name(cx), "busy");
    assert!(!rig.panel_focused(cx));
}

#[gpui::test]
async fn the_result_dialog_lists_the_failures_and_enter_closes_it(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, false);
    rig.view.update(cx, |v, _| {
        v.ops.store.set_dialog(Some(Dialog::Result { title: "Delete finished with errors".into(), lines: vec!["1 deleted, 1 failed".into()], failed: vec![ItemFailure { name: "b.txt".into(), message: "locked".into() }] }))
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("dialog-ok").is_some());
    press(cx, "enter");
    cx.run_until_parked();
    assert_eq!(rig.dialog_name(cx), "none");
    assert!(rig.panel_focused(cx));
}

// ---- F5 plan, job, conflicts -------------------------------------------------------------------------------

#[gpui::test]
async fn f5_shows_the_plan_and_enter_runs_a_job_that_finishes_and_refreshes_the_panel(cx: &mut TestAppContext) {
    let (mut rig, cx) = setup(cx, true);
    click(cx, &row(0, 3)); // a.txt
    press(cx, "f5");
    rig.wait_dialog(cx, "plan");
    assert!(matches!(rig.dialog(cx), Some(Dialog::Plan { ref summary, .. }) if summary.files == 1 && summary.conflict_count == 0), "{:?}", rig.dialog(cx));
    assert!(!rig.right.join("a.txt").exists(), "nothing is copied before the confirm");
    press(cx, "enter");
    wait_until(cx, |cx| rig.dialog_name(cx) == "none");
    rig.wait_jobs_finished(cx);
    assert_eq!(rig.queue_states(cx)[0].1, JobState::Done);
    assert_eq!(std::fs::read_to_string(rig.right.join("a.txt")).unwrap(), "a.txt");
    wait_until(cx, |cx| rig.names(cx, R).contains(&"a.txt".to_string()));
    // The collapsed queue says so, and expanding shows the row with its Dismiss button.
    click(cx, "queue-head");
    cx.run_until_parked();
    let id = rig.queue_states(cx)[0].0.clone();
    assert!(cx.debug_bounds(Box::leak(format!("queue-dismiss-{id}").into_boxed_str())).is_some());
}

#[gpui::test]
async fn an_existing_file_asks_per_item_and_skip_leaves_it_alone(cx: &mut TestAppContext) {
    let (mut rig, cx) = setup(cx, true);
    std::fs::write(rig.right.join("a.txt"), "old").unwrap();
    std::fs::write(rig.right.join("b.txt"), "oldb").unwrap();
    wait_until(cx, |cx| {
        rig.view.update(cx, |v, cx| {
            let store = v.store.clone();
            cx.spawn(async move |_, _| store.reload_panel(R, false).await).detach();
        });
        rig.names(cx, R).contains(&"b.txt".to_string())
    });
    click(cx, &row(0, 3));
    press(cx, "shift-down"); // a.txt and b.txt
    press(cx, "f5");
    rig.wait_dialog(cx, "plan");
    assert!(matches!(rig.dialog(cx), Some(Dialog::Plan { ref summary, .. }) if summary.conflict_count == 2));
    press(cx, "enter");
    rig.wait_dialog(cx, "conflicts");
    assert!(cx.debug_bounds("dialog-overwrite-all").is_some(), "more conflicts follow, so the all buttons show");
    click(cx, "dialog-skip");
    wait_until(cx, |cx| matches!(rig.dialog(cx), Some(Dialog::Conflicts { index: 1, .. })));
    cx.run_until_parked();
    // (`debug_bounds` keeps the bounds of elements that are gone, so the buttons are read from the spec.)
    let labels = rig.view.read_with(cx, |v, _| v.dialog_ui.as_ref().unwrap().spec.buttons().map(|b| b.label.clone()).collect::<Vec<_>>());
    assert_eq!(labels, ["Overwrite", "Skip", "Keep both", "Cancel"], "the last conflict has no all buttons");
    click(cx, "dialog-overwrite");
    wait_until(cx, |cx| rig.dialog_name(cx) == "none");
    rig.wait_jobs_finished(cx);
    assert_eq!(std::fs::read_to_string(rig.right.join("a.txt")).unwrap(), "old", "skipped");
    assert_eq!(std::fs::read_to_string(rig.right.join("b.txt")).unwrap(), "b.txt", "overwritten");
}

#[gpui::test]
async fn skip_all_decides_every_remaining_conflict_at_once(cx: &mut TestAppContext) {
    let (mut rig, cx) = setup(cx, true);
    for name in ["a.txt", "b.txt", "c.log"] {
        std::fs::write(rig.right.join(name), "old").unwrap();
    }
    wait_until(cx, |cx| {
        rig.view.update(cx, |v, cx| {
            let store = v.store.clone();
            cx.spawn(async move |_, _| store.reload_panel(R, false).await).detach();
        });
        rig.names(cx, R).contains(&"c.log".to_string())
    });
    click(cx, &row(0, 3));
    press(cx, "shift-down shift-down");
    press(cx, "f5");
    rig.wait_dialog(cx, "plan");
    press(cx, "enter");
    rig.wait_dialog(cx, "conflicts");
    click(cx, "dialog-skip-all");
    wait_until(cx, |cx| rig.dialog_name(cx) == "none");
    rig.wait_jobs_finished(cx);
    for name in ["a.txt", "b.txt", "c.log"] {
        assert_eq!(std::fs::read_to_string(rig.right.join(name)).unwrap(), "old");
    }
}

// ---- the queue panel -----------------------------------------------------------------------------------------

fn feed(rig: &Rig, cx: &mut VisualTestContext, states: &[(&str, JobState)]) {
    rig.view.update(cx, |v, _| {
        for (id, state) in states {
            v.ops.queue.apply_state(with_state(id, *state));
        }
    });
    cx.run_until_parked();
}

/// Draws the pending changes (the bounds of the last frame are what `debug_bounds` reports).
fn redraw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.draw(cx).clear());
    cx.run_until_parked();
}

fn has(cx: &mut VisualTestContext, selector: &str) -> bool {
    redraw(cx);
    cx.debug_bounds(Box::leak(selector.to_string().into_boxed_str())).is_some()
}

#[gpui::test]
async fn the_queue_panel_expands_and_cancel_retry_and_dismiss_call_the_backend(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, false);
    feed(&rig, cx, &[("run", JobState::Running), ("bad", JobState::Failed), ("ok", JobState::Done)]);
    assert!(!has(cx, "queue-cancel-run"), "collapsed: only the status line");
    click(cx, "queue-head");
    cx.run_until_parked();
    assert!(has(cx, "queue-cancel-run") && has(cx, "queue-retry-bad") && has(cx, "queue-dismiss-bad") && has(cx, "queue-dismiss-ok"));
    assert!(!has(cx, "queue-retry-ok") && !has(cx, "queue-dismiss-run"), "the buttons follow the state");
    click(cx, "queue-cancel-run");
    wait_until(cx, |_| !rig.fake_queue.cancel.calls().is_empty());
    assert_eq!(rig.fake_queue.cancel.calls(), ["run"]);
    click(cx, "queue-retry-bad");
    wait_until(cx, |_| !rig.fake_queue.retry.calls().is_empty());
    assert_eq!(rig.fake_queue.retry.calls(), ["bad"]);
    click(cx, "queue-dismiss-ok");
    wait_until(cx, |cx| rig.queue_states(cx).len() == 2);
    assert_eq!(rig.fake_queue.dismiss.calls(), ["ok"]);
    click(cx, "queue-clear");
    wait_until(cx, |cx| rig.queue_states(cx).len() == 1);
    assert_eq!(rig.queue_states(cx)[0].0, "run", "Clear finished keeps the running job");
}

#[gpui::test]
async fn a_failed_queue_command_is_a_failure_toast_and_dismiss_still_removes_the_row(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, false);
    rig.fake_queue.dismiss.answer(|_| Err("abort failed".into()));
    feed(&rig, cx, &[("bad", JobState::Failed)]);
    click(cx, "queue-head");
    cx.run_until_parked();
    click(cx, "queue-dismiss-bad");
    wait_until(cx, |cx| rig.queue_states(cx).is_empty());
    assert_eq!(rig.toast(cx), Some(("abort failed".into(), false)));
}

#[gpui::test]
async fn failure_details_open_and_progress_shows_in_the_row(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, false);
    let mut snapshot = with_state("bad", JobState::Failed);
    snapshot.failures_total = 2;
    snapshot.failures = vec![ItemFailure { name: "x.bin".into(), message: "denied".into() }];
    rig.view.update(cx, |v, _| v.ops.queue.apply_state(snapshot));
    click(cx, "queue-head");
    cx.run_until_parked();
    assert!(has(cx, "queue-failed-bad"));
    assert!(rig.view.read_with(cx, |v, _| v.failures_open.is_empty()));
    click(cx, "queue-failed-bad");
    assert!(rig.view.read_with(cx, |v, _| v.failures_open.contains("bad")));
    // Progress of a running job fills the bar (the model is covered by job_row tests; here it must draw).
    feed(&rig, cx, &[("run", JobState::Running)]);
    rig.view.update(cx, |v, _| {
        v.ops.queue.apply_progress(ProgressEvent { job_id: "run".into(), item_index: 0, item_count: 3, item_name: "big.iso".into(), item_bytes_done: 500, item_bytes_total: 1000, job_bytes_done: 500, job_bytes_total: 1000 }, 10_000);
    });
    cx.run_until_parked();
    assert!(has(cx, "queue-bar-run"));
}

#[gpui::test]
async fn esc_collapses_the_open_queue(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, false);
    feed(&rig, cx, &[("run", JobState::Running)]);
    click(cx, "queue-head");
    cx.run_until_parked();
    assert!(rig.view.read_with(cx, |v, _| v.ops.queue.read(|q| q.expanded)));
    press(cx, "escape");
    cx.run_until_parked();
    assert!(!rig.view.read_with(cx, |v, _| v.ops.queue.read(|q| q.expanded)));
}

// ---- pattern dialog ----------------------------------------------------------------------------------------------

#[gpui::test]
async fn the_pattern_dialog_counts_live_and_enter_marks_the_matches(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, false);
    click(cx, &row(0, 3));
    press_char(cx, "+");
    rig.wait_dialog(cx, "pattern");
    let count = |cx: &mut VisualTestContext| rig.view.update(cx, |v, cx| {
        let text = v.pattern_text(cx);
        v.ops.flow.pattern_preview(&text).map(|c| c.text())
    });
    assert_eq!(count(cx).as_deref(), Some("0 of 6 match"), "nothing typed matches nothing");
    type_text(cx, "*.txt");
    cx.run_until_parked();
    assert_eq!(count(cx).as_deref(), Some("2 of 6 match"));
    press(cx, "enter");
    cx.run_until_parked();
    assert_eq!(rig.dialog_name(cx), "none");
    assert_eq!(rig.marked(cx, L), ["a.txt", "b.txt"]);
}

#[gpui::test]
async fn a_pattern_without_matches_does_not_apply_and_minus_deselects(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, false);
    click(cx, &row(0, 3));
    press(cx, "secondary-a");
    assert_eq!(rig.marked(cx, L).len(), 6);
    press_char(cx, "+");
    rig.wait_dialog(cx, "pattern");
    type_text(cx, "*.zip");
    press(cx, "enter");
    cx.run_until_parked();
    assert_eq!(rig.dialog_name(cx), "pattern", "no match, so Enter does nothing");
    press(cx, "escape");
    cx.run_until_parked();
    press_char(cx, "-");
    rig.wait_dialog(cx, "pattern");
    type_text(cx, "*.txt");
    press(cx, "enter");
    cx.run_until_parked();
    assert_eq!(rig.marked(cx, L), ["alpha", "beta", "c.log", "d.md"]);
}

// ---- F3 and friends stay unavailable --------------------------------------------------------------------------------

#[gpui::test]
async fn an_operation_the_actions_do_not_provide_says_so_in_a_toast(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, false);
    // F3, F4 and F9 arrive with phase 5; whatever is not provided answers through `NotYetAvailable`.
    rig.view.update(cx, |v, _| v.set_actions(Rc::new(crate::browser::browser_ops::NotYetAvailable)));
    click(cx, &row(0, 3));
    press(cx, "f3");
    assert_eq!(rig.toast(cx), Some(("View is not available yet".into(), true)));
    press(cx, "f4");
    assert_eq!(rig.toast(cx).map(|t| t.0), Some("Edit is not available yet".into()));
    assert_eq!(rig.dialog_name(cx), "none");
}

// ---- toast --------------------------------------------------------------------------------------------------------------

#[gpui::test]
async fn a_toast_expires_after_three_seconds_and_a_failure_after_six(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, false);
    rig.clock.set(10_000);
    rig.view.update(cx, |v, _| v.ops.toast.show("copied", true));
    cx.run_until_parked();
    assert!(has(cx, "toast") || rig.toast(cx).is_some());
    rig.clock.set(12_900);
    cx.executor().advance_clock(std::time::Duration::from_millis(300));
    cx.run_until_parked();
    assert!(rig.toast(cx).is_some(), "still showing at 2.9 s");
    rig.clock.set(13_000);
    cx.executor().advance_clock(std::time::Duration::from_millis(300));
    cx.run_until_parked();
    assert!(rig.toast(cx).is_none(), "gone at 3 s");
    // A new message replaces the old one; a failure stays for six seconds.
    rig.view.update(cx, |v, _| {
        v.ops.toast.show("one", true);
        v.ops.toast.show("boom", false);
    });
    assert_eq!(rig.toast(cx), Some(("boom".into(), false)));
    rig.clock.set(18_900);
    assert!(rig.toast(cx).is_some());
    rig.clock.set(19_000);
    cx.executor().advance_clock(std::time::Duration::from_millis(300));
    cx.run_until_parked();
    assert!(rig.toast(cx).is_none());
}

// ---- drag and drop ----------------------------------------------------------------------------------------------------

fn down(cx: &mut VisualTestContext, selector: &str, modifiers: Modifiers) -> gpui::Point<gpui::Pixels> {
    let at = center(cx, selector);
    cx.simulate_mouse_down(at, MouseButton::Left, modifiers);
    at
}

fn drag_to(cx: &mut VisualTestContext, from: gpui::Point<gpui::Pixels>, to_selector: &str, modifiers: Modifiers) -> gpui::Point<gpui::Pixels> {
    // A first small step crosses the threshold on the way, like a real pointer.
    cx.simulate_mouse_move(from + gpui::point(gpui::px(8.), gpui::px(0.)), Some(MouseButton::Left), modifiers);
    let to = center(cx, to_selector);
    cx.simulate_mouse_move(to, Some(MouseButton::Left), modifiers);
    to
}

#[gpui::test]
async fn dragging_a_row_onto_the_other_panels_folder_asks_to_copy_into_it(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, false);
    let from = down(cx, &row(0, 3), Modifiers::none()); // a.txt
    assert_eq!(rig.view.read_with(cx, |v, _| v.ops.drag().view().active), false, "a press alone is not a drag");
    let to = drag_to(cx, from, &row(1, 1), Modifiers::none()); // right: x/
    assert!(rig.view.read_with(cx, |v, _| v.ops.drag().view().active));
    assert!(has(cx, "drag-ghost"), "the ghost follows the pointer");
    assert_eq!(rig.view.read_with(cx, |v, _| v.ops.drag().view().verdict), Some(DropCue::Copy));
    assert_eq!(rig.view.read_with(cx, |v, _| v.highlight(R).row_name), Some("x".into()), "the folder row is cued");
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    rig.wait_dialog(cx, "plan");
    let Some(Dialog::Plan { request, .. }) = rig.dialog(cx) else { panic!("plan expected") };
    assert_eq!(request.mode, Mode::Copy);
    assert_eq!(request.dest, Location::Local { path: rig.right.join("x").canonicalize().unwrap().to_string_lossy().to_string() });
    assert_eq!(request.items.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), ["a.txt"]);
    assert!(!rig.view.read_with(cx, |v, _| v.ops.drag().view().active), "the ghost is gone after the drop");
}

#[gpui::test]
async fn shift_while_dropping_moves_instead_of_copying(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, false);
    let shift = Modifiers::shift();
    let from = down(cx, &row(0, 3), Modifiers::none());
    let to = drag_to(cx, from, &row(1, 1), Modifiers::none());
    assert_eq!(rig.view.read_with(cx, |v, _| v.ops.drag().view().verdict), Some(DropCue::Copy));
    cx.simulate_modifiers_change(shift);
    assert_eq!(rig.view.read_with(cx, |v, _| v.ops.drag().view().verdict), Some(DropCue::Move), "the cue follows Shift");
    cx.simulate_mouse_up(to, MouseButton::Left, shift);
    rig.wait_dialog(cx, "plan");
    let Some(Dialog::Plan { request, .. }) = rig.dialog(cx) else { panic!("plan expected") };
    assert_eq!(request.mode, Mode::Move);
}

#[gpui::test]
async fn dropping_a_folder_onto_itself_is_refused_with_a_toast(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, false);
    let from = down(cx, &row(0, 1), Modifiers::none()); // alpha
    let to = drag_to(cx, from, &row(0, 1), Modifiers::none());
    assert_eq!(rig.view.read_with(cx, |v, _| v.ops.drag().view().verdict), Some(DropCue::Refused));
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(rig.dialog_name(cx), "none");
    assert_eq!(rig.toast(cx), Some(("Cannot drop a folder onto itself".into(), false)));
}

#[gpui::test]
async fn esc_cancels_a_drag_and_the_release_does_nothing(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, false);
    let from = down(cx, &row(0, 3), Modifiers::none());
    let to = drag_to(cx, from, &row(1, 1), Modifiers::none());
    assert!(has(cx, "drag-ghost"));
    press(cx, "escape");
    cx.run_until_parked();
    assert!(!rig.view.read_with(cx, |v, _| v.ops.drag().view().active), "the ghost is gone");
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(rig.dialog_name(cx), "none");
}

#[gpui::test]
async fn a_drag_of_a_marked_row_carries_all_marks_and_a_plain_click_still_selects(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, false);
    click(cx, &row(0, 3));
    press(cx, "space space"); // a.txt and b.txt marked
    assert_eq!(rig.marked(cx, L), ["a.txt", "b.txt"]);
    let from = down(cx, &row(0, 3), Modifiers::none());
    assert_eq!(rig.marked(cx, L).len(), 2, "pressing a marked row keeps the marks");
    drag_to(cx, from, &row(1, 1), Modifiers::none());
    assert_eq!(rig.view.read_with(cx, |v, _| v.ops.drag().view().label.clone()), "2 items");
    press(cx, "escape");
    cx.simulate_mouse_up(from, MouseButton::Left, Modifiers::none());
    // A press and release without moving selects just that row.
    let at = down(cx, &row(0, 3), Modifiers::none());
    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    assert!(rig.marked(cx, L).is_empty());
    assert_eq!(rig.cursor(cx, L), 3);
}

#[gpui::test]
async fn a_drag_near_the_bottom_edge_scrolls_the_list(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, false);
    // Many rows so the list scrolls: fill the left panel by hand.
    rig.view.update(cx, |v, _| {
        v.store.update(|s| {
            let mut left = PanelState { source: s.left.source.clone(), path: s.left.path.clone(), ..PanelState::empty() };
            left.entries = (0..200).map(|n| PanelEntry::file(&format!("f{n:03}.txt"), 1, Some(1))).collect();
            s.left = left;
        })
    });
    cx.run_until_parked();
    let from = down(cx, &row(0, 2), Modifiers::none());
    cx.simulate_mouse_move(from + gpui::point(gpui::px(8.), gpui::px(0.)), Some(MouseButton::Left), Modifiers::none());
    let list = rig.view.read_with(cx, |v, _| v.ui[0].list_bounds.get());
    let near_bottom = gpui::point(list.origin.x + gpui::px(40.), list.origin.y + list.size.height - gpui::px(4.));
    cx.simulate_mouse_move(near_bottom, Some(MouseButton::Left), Modifiers::none());
    for _ in 0..5 {
        cx.executor().advance_clock(std::time::Duration::from_millis(40));
        cx.run_until_parked();
    }
    let scrolled = rig.view.read_with(cx, |v, _| f32::from(v.ui[0].scroll.0.borrow().base_handle.offset().y));
    assert!(scrolled < 0.0, "the list scrolled down while dragging near its edge ({scrolled})");
    cx.simulate_mouse_up(near_bottom, MouseButton::Left, Modifiers::none());
}

// ---- OS file drop -----------------------------------------------------------------------------------------------------------

#[gpui::test]
async fn an_os_drop_onto_a_local_panel_says_to_use_a_server_panel(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, false);
    let at = center(cx, &row(1, 2));
    let file = rig.sandbox.dir.path().join("dropped.txt");
    std::fs::write(&file, "d").unwrap();
    rig.view.update(cx, |v, cx| v.on_os_drop(vec![file.to_string_lossy().to_string()], at, cx));
    wait_until(cx, |cx| rig.toast(cx).is_some());
    assert_eq!(rig.toast(cx), Some(("Drop files onto a server panel to upload them".into(), false)));
    assert_eq!(rig.dialog_name(cx), "none");
}

#[gpui::test]
async fn an_os_drop_onto_a_server_panel_starts_the_upload_flow_for_that_folder(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, false);
    rig.view.update(cx, |v, _| {
        v.store.update(|s| {
            s.right = PanelState { source: Some(crate::browse::types::PanelSource::Bucket("alpha".into())), path: "in/".into(), entries: vec![PanelEntry::dir("sub")], ..PanelState::empty() };
        })
    });
    cx.run_until_parked();
    let at = center(cx, &row(1, 1)); // the folder row "sub" (row 0 is "..")
    let file = rig.sandbox.dir.path().join("dropped.txt");
    std::fs::write(&file, "d").unwrap();
    rig.view.update(cx, |v, cx| v.on_os_drop(vec![file.to_string_lossy().to_string()], at, cx));
    // No profile or server in the sandbox: the plan step fails, which proves the F5 flow was entered for the folder.
    wait_until(cx, |cx| matches!(rig.dialog(cx), Some(Dialog::Result { .. } | Dialog::Plan { .. })));
    if let Some(Dialog::Plan { request, .. }) = rig.dialog(cx) {
        assert_eq!(request.dest, Location::Bucket { bucket: "alpha".into(), prefix: "in/sub/".into() });
    }
    settle(cx);
}

#[gpui::test]
async fn an_os_drag_over_a_server_panel_cues_a_copy_and_over_a_local_one_a_refusal(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, false);
    let at = center(cx, &row(1, 2));
    rig.view.update(cx, |v, cx| v.os_drag_hover(at, cx));
    assert!(matches!(rig.view.read_with(cx, |v, _| v.os_hover.clone()), Some((_, DropCue::Refused))));
    assert_eq!(rig.view.read_with(cx, |v, _| v.highlight(R).panel_cue), Some(DropCue::Refused));
}

#[allow(dead_code)]
fn unused(_: ConflictPolicy) {
    let _ = press_char;
}

// ---- delete confirm hardening --------------------------------------------------------------------------------------

fn permanent_delete() -> Dialog {
    Dialog::Delete { side: L, location: Location::Bucket { bucket: "b".into(), prefix: String::new() }, items: vec![TopItem { name: "x.bin".into(), is_dir: false, dest_name: None }], permanent: true }
}

fn delete_count(rig: &Rig) -> usize {
    rig.deletes.load(std::sync::atomic::Ordering::SeqCst)
}

fn held(cx: &mut VisualTestContext, key: &str) {
    let keystroke = gpui::Keystroke::parse(key).unwrap();
    cx.simulate_event(gpui::KeyDownEvent { keystroke, is_held: true });
}

fn button_focused(rig: &Rig, cx: &mut VisualTestContext, label: &str) -> bool {
    let (view, label) = (rig.view.clone(), label.to_string());
    view.update_in(cx, |v, window, _| {
        let ui = v.dialog_ui.as_ref().unwrap();
        let ix = ui.spec.buttons().position(|b| b.label == label).unwrap();
        ui.buttons[ix].is_focused(window)
    })
}

#[gpui::test]
async fn a_permanent_delete_starts_on_cancel_and_enter_does_not_delete(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, false);
    rig.view.update(cx, |v, _| v.ops.store.set_dialog(Some(permanent_delete())));
    cx.run_until_parked();
    assert!(button_focused(&rig, cx, "Cancel"));
    press(cx, "enter");
    cx.run_until_parked();
    assert_eq!(delete_count(&rig), 0, "Enter pressed the focused Cancel");
    assert_eq!(rig.dialog_name(cx), "none");
}

#[gpui::test]
async fn a_permanent_delete_needs_tab_to_the_delete_button_and_then_enter(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, false);
    rig.view.update(cx, |v, _| v.ops.store.set_dialog(Some(permanent_delete())));
    cx.run_until_parked();
    press(cx, "tab");
    assert!(button_focused(&rig, cx, "Delete permanently"));
    press(cx, "enter");
    wait_until(cx, |_| delete_count(&rig) == 1);
}

#[gpui::test]
async fn a_held_enter_or_f_key_never_confirms_or_opens_anything(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, false);
    click(cx, &row(0, 3));
    held(cx, "f8");
    held(cx, "f7");
    held(cx, "f5");
    cx.run_until_parked();
    assert_eq!(rig.dialog_name(cx), "none", "a held F-key opens nothing");
    press(cx, "f8");
    rig.wait_dialog(cx, "delete");
    held(cx, "enter");
    held(cx, "enter");
    cx.run_until_parked();
    assert_eq!(rig.dialog_name(cx), "delete");
    assert_eq!(delete_count(&rig), 0);
}

#[gpui::test]
async fn two_confirms_delete_once(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, false);
    click(cx, &row(0, 3));
    press(cx, "f8");
    rig.wait_dialog(cx, "delete");
    press(cx, "enter enter");
    wait_until(cx, |cx| rig.dialog_name(cx) == "none");
    settle(cx);
    assert_eq!(delete_count(&rig), 1, "the second Enter found the busy dialog");
    // The same through the button.
    click(cx, &row(0, 3));
    press(cx, "f8");
    rig.wait_dialog(cx, "delete");
    click(cx, "dialog-move-to-trash");
    click(cx, "dialog-move-to-trash");
    wait_until(cx, |cx| rig.dialog_name(cx) == "none");
    settle(cx);
    assert_eq!(delete_count(&rig), 2);
}

#[gpui::test]
async fn locking_closes_the_dialog_at_once_and_a_late_confirm_does_nothing(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, false);
    click(cx, &row(0, 3));
    press(cx, "f8");
    rig.wait_dialog(cx, "delete");
    let epoch = rig.view.read_with(cx, |v, _| v.ops.store.epoch());
    rig.view.update(cx, |v, cx| v.on_lock(cx));
    assert_eq!(rig.dialog_name(cx), "none", "closed before the vault lock completes");
    assert!(rig.view.read_with(cx, |v, _| v.ops.store.epoch()) > epoch);
    press(cx, "enter");
    rig.view.update_in(cx, |v, window, cx| v.run_dialog_cmd(crate::browser::dialog_spec::DialogCmd::ConfirmDelete, window, cx));
    cx.run_until_parked();
    assert_eq!(delete_count(&rig), 0);
    assert!(rig.left.join("a.txt").exists());
}

// ---- queue keyboard ----------------------------------------------------------------------------------------------------

#[gpui::test]
async fn the_queue_buttons_are_tab_stops_that_space_and_enter_activate(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, false);
    feed(&rig, cx, &[("run", JobState::Running), ("bad", JobState::Failed)]);
    click(cx, "queue-head");
    cx.run_until_parked();
    // The head is focused; Tab reaches Cancel of the first row, then Retry of the second.
    // Order: head, Clear finished, Cancel (run), Retry (bad), Dismiss (bad).
    press(cx, "tab tab");
    crate::test_support::tap(cx, "space");
    wait_until(cx, |_| !rig.fake_queue.cancel.calls().is_empty());
    assert_eq!(rig.fake_queue.cancel.calls(), ["run"]);
    press(cx, "tab");
    crate::test_support::tap(cx, "enter");
    wait_until(cx, |_| !rig.fake_queue.retry.calls().is_empty());
    assert_eq!(rig.fake_queue.retry.calls(), ["bad"]);
    assert!(rig.fake_queue.dismiss.calls().is_empty(), "only the focused button ran");
}
