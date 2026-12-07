use std::rc::Rc;
use std::sync::Arc;

use super::*;
use crate::browse::browse_state::PatternMode;
use crate::browser::browser_ops::{BrowserActions, BrowserOp};
use crate::event_batch::JobEventConsumer;
use crate::ops::ops_store::{Dialog, NameKind};
use crate::ops::ops_test_support::*;
use crate::queue::queue_fixtures::with_state;
use s3_commander_core::channel_sink::JobEvent;
use s3_commander_core::transfer_job::JobState;
use s3_commander_core::text_doc::LocalTextOpen;
use s3_commander_core::transfer_plan::Mode;

use crate::ops::clipboard::fake::FakeClipboard;
use crate::ops::presign_api::fake::FakePresignApi;
use crate::ops::presign_store::{PresignDialog, PresignStore};
use crate::ops::save_chooser::fake::FakeChooser;
use crate::viewer::viewer_api::fake::FakeViewerApi;
use crate::viewer::viewer_flow::ViewerFlow;
use crate::viewer::viewer_store::{ViewerMode, ViewerStore};

struct Phase5 {
    actions: OpsActions,
    viewer_api: Arc<FakeViewerApi>,
    viewer: ViewerStore,
    presign: PresignStore,
}

/// The actions with the viewer and presign flows of phase 5a on the same stores and fakes as the setup.
fn phase5(s: &Setup) -> Phase5 {
    let viewer_api = FakeViewerApi::new();
    let viewer = ViewerStore::default();
    let presign = PresignStore::default();
    let chooser = FakeChooser::new();
    let viewer_flow = ViewerFlow::new(s.rig.store.clone(), s.store.clone(), viewer.clone(), viewer_api.clone(), chooser.clone(), s.toast.clone());
    let presign_flow = PresignFlow::new(s.rig.store.clone(), s.store.clone(), presign.clone(), FakePresignApi::new(), chooser, Arc::new(FakeClipboard::default()), s.toast.clone());
    Phase5 { actions: OpsActions::new(s.flow.clone(), s.spawner.clone()).with_flows(viewer_flow, presign_flow), viewer_api, viewer, presign }
}

fn actions(s: &Setup) -> OpsActions {
    phase5(s).actions
}

#[tokio::test]
async fn the_f_keys_open_their_dialogs_and_say_nothing() {
    let s = setup();
    let actions = actions(&s);
    assert_eq!(actions.run(BrowserOp::Rename, L), "");
    assert!(matches!(s.store.dialog(), Some(Dialog::Name { kind: NameKind::Rename, .. })));
    s.flow.cancel_dialog();
    assert_eq!(actions.run(BrowserOp::NewFolder, L), "");
    assert!(matches!(s.store.dialog(), Some(Dialog::Name { kind: NameKind::NewFolder, .. })));
    s.flow.cancel_dialog();
    assert_eq!(actions.run(BrowserOp::Delete, R), "");
    assert!(matches!(s.store.dialog(), Some(Dialog::Delete { permanent: true, .. })));
    s.flow.cancel_dialog();
    assert_eq!(actions.run(BrowserOp::SelectPattern(PatternMode::Deselect), L), "");
    assert_eq!(s.store.dialog(), Some(Dialog::SelectPattern { side: L, mode: PatternMode::Deselect }));
    assert_eq!(s.spawner.pending(), 0, "these need no background task");
}

#[tokio::test]
async fn copy_and_move_plan_in_the_background() {
    for (op, mode) in [(BrowserOp::Copy, Mode::Copy), (BrowserOp::Move, Mode::Move)] {
        let s = setup();
        s.ops.preview.answer(|_| Ok(summary(vec![])));
        assert_eq!(actions(&s).run(op, L), "");
        assert!(s.ops.preview.calls().is_empty(), "the key returns at once");
        s.spawner.run_all().await;
        assert_eq!(s.ops.preview.calls()[0].1.mode, mode);
        assert!(matches!(s.store.dialog(), Some(Dialog::Plan { .. })));
    }
}

#[tokio::test]
async fn without_the_viewer_and_presign_flows_f3_f4_and_f9_stay_not_available() {
    let s = setup();
    let actions = OpsActions::new(s.flow.clone(), s.spawner.clone());
    assert_eq!(actions.run(BrowserOp::View, L), "View is not available yet");
    assert_eq!(actions.run(BrowserOp::Edit, L), "Edit is not available yet");
    assert_eq!(actions.run(BrowserOp::Presign, R), "Presign is not available yet");
    assert!(s.store.dialog().is_none());
}

#[tokio::test]
async fn f3_and_f4_open_the_cursor_file_in_the_background_and_say_nothing() {
    for (op, mode) in [(BrowserOp::View, ViewerMode::View), (BrowserOp::Edit, ViewerMode::Edit)] {
        let s = setup();
        let p = phase5(&s);
        p.viewer_api.local_open.answer(|_| Ok(LocalTextOpen { text: "hello".into(), bom: false, size: 5, stamp: "5:1".into() }));
        s.rig.store.update(|state| state.set_cursor(L, 1));
        assert_eq!(p.actions.run(op, L), "");
        assert!(p.viewer_api.local_open.calls().is_empty(), "the key returns at once");
        s.spawner.run_all().await;
        assert_eq!(p.viewer_api.local_open.calls(), vec!["/home/me/a.txt".to_string()]);
        let session = p.viewer.session().unwrap();
        assert_eq!((session.mode, session.name.as_str()), (mode, "a.txt"));
    }
}

#[tokio::test]
async fn a_folder_under_the_cursor_is_refused_with_a_dialog_not_a_toast() {
    let s = setup();
    let p = phase5(&s);
    s.rig.store.update(|state| state.set_cursor(L, 0));
    assert_eq!(p.actions.run(BrowserOp::View, L), "");
    s.spawner.run_all().await;
    assert!(matches!(s.store.dialog(), Some(Dialog::Result { title, .. }) if title == "Cannot open"));
    assert!(!p.viewer.is_open());
}

#[tokio::test]
async fn f9_opens_the_presign_options_at_once_for_a_server_panel() {
    let s = setup();
    let p = phase5(&s);
    assert_eq!(p.actions.run(BrowserOp::Presign, R), "");
    assert_eq!(s.spawner.pending(), 0, "nothing waits for the backend yet");
    assert!(matches!(p.presign.dialog(), Some(PresignDialog::Options { bucket, .. }) if bucket == "alpha"));
}

#[tokio::test]
async fn f9_on_a_local_panel_is_an_error_dialog() {
    let s = setup();
    let p = phase5(&s);
    assert_eq!(p.actions.run(BrowserOp::Presign, L), "");
    assert!(matches!(s.store.dialog(), Some(Dialog::Result { title, .. }) if title == "Presigned URL"));
    assert!(p.presign.dialog().is_none());
}

#[tokio::test]
async fn it_can_be_handed_to_the_browser_view_as_its_actions() {
    let s = setup();
    let shared: Rc<dyn BrowserActions> = Rc::new(actions(&s));
    assert_eq!(shared.run(BrowserOp::NewFolder, L), "");
}

#[tokio::test]
async fn copy_to_the_end_a_confirmed_plan_becomes_a_job_whose_finish_refreshes_the_panels() {
    let s = setup();
    s.ops.preview.answer(|_| Ok(summary(vec![])));
    s.queue.start.answer(|_| Ok("job-5".into()));
    actions(&s).run(BrowserOp::Copy, L);
    s.spawner.run_all().await;
    s.flow.confirm_plan().await;
    assert!(s.store.dialog().is_none());
    let mut consumer = s.events.clone();
    consumer.consume(vec![JobEvent::State(with_state("job-5", JobState::Running)), JobEvent::State(with_state("job-5", JobState::Done))]);
    s.spawner.run_all().await;
    assert_eq!(s.rig.api.bucket.calls().len(), 1, "the destination panel reloaded once");
    assert!(s.rig.api.local.calls().is_empty(), "a copy leaves the source panel alone");
}
