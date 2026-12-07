//! Builds everything of phase 4a around one `BrowseStore` and hands the phase 4b views what they need:
//!
//! ```ignore
//! let ops = Ops::new(backend.clone(), browse_store.clone());
//! browser_view.set_actions(Rc::new(ops.actions()));          // F2, F5 to F8, +, - (OpsActions)
//! shell.set_job_consumer(ops.job_consumer());                 // job events -> queue store + panel refresh
//! ops.attach().await;                                         // once after unlock: seed the queue
//! // views read ops.store (dialog), ops.queue (jobs), ops.toast, ops.drag (ghost) and call ops.flow /
//! // ops.queue_actions; on Lock call ops.reset().
//! ```
//!
//! `Ops::with_parts` is the same wiring over any `OpsApi`, `QueueApi` and `Spawner` (the tests use fakes).
//!
//! Phase 5a adds the viewer and presign flows to the same wiring: F3, F4, Enter on a file and F9 start
//! `ops.viewer_flow` / `ops.presign_flow` (state in `ops.viewer` / `ops.presign`, observable like `ops.store`).
//! The native save dialog and the clipboard are platform pieces the phase 5b views supply: `Ops::new` uses
//! `Unavailable` for both (a refusal text, never a crash) and `Ops::with_platform` takes the real ones.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::viewer::viewer_api::{AppStateViewerApi, ViewerApi};
use crate::viewer::viewer_flow::ViewerFlow;
use crate::viewer::viewer_store::ViewerStore;

use s3_commander_core::unlock_throttle::{Clock, SystemClock};

use super::ops_actions::OpsActions;
use super::ops_api::{AppStateOpsApi, OpsApi};
use super::ops_flow::OpsFlow;
use super::clipboard::Clipboard;
use super::ops_store::OpsStore;
use super::presign_api::{AppStatePresignApi, PresignApi};
use super::presign_flow::PresignFlow;
use super::presign_store::PresignStore;
use super::save_chooser::SavePathChooser;
use super::spawner::{BackendSpawner, Spawner};
use super::toast::ToastStore;
use crate::backend::Backend;
use crate::browse::browse_store::BrowseStore;
use crate::browse::drag_drop::DragController;
use crate::event_batch::JobEventConsumer;
use crate::queue::queue_actions::QueueActions;
use crate::queue::queue_api::{AppStateQueueApi, QueueApi};
use crate::queue::queue_events::QueueEvents;
use crate::queue::queue_store::QueueStore;

pub struct Ops {
    /// The open dialog (observe it to draw the dialog).
    pub store: OpsStore,
    /// The transfer jobs (observe it to draw the queue panel).
    pub queue: QueueStore,
    pub toast: ToastStore,
    pub flow: OpsFlow,
    pub events: QueueEvents,
    pub queue_actions: QueueActions,
    /// The in-app drag in progress; the view feeds it the pointer (see `browse::drag_drop`).
    pub drag: Arc<Mutex<DragController>>,
    /// The open viewer or editor (observe it to draw the viewer) and the flow that changes it.
    pub viewer: ViewerStore,
    pub viewer_flow: ViewerFlow,
    /// The open presigned URL dialog (options, folder confirmation, result) and its flow.
    pub presign: PresignStore,
    pub presign_flow: PresignFlow,
    /// False for `with_parts`: F3, F4 and F9 stay `NotYetAvailable` there (no viewer or presign backend).
    flows_wired: bool,
    spawner: Arc<dyn Spawner>,
}

/// The pieces the phase 5a flows need besides the stores: backends, the native save dialog and the clipboard.
pub struct ExtraParts {
    pub viewer_api: Arc<dyn ViewerApi>,
    pub presign_api: Arc<dyn PresignApi>,
    pub chooser: Arc<dyn SavePathChooser>,
    pub clipboard: Arc<dyn Clipboard>,
}

/// The save dialog and the clipboard until the phase 5b views supply the native ones: every call is refused
/// with a message ("Save as copy is not available yet", a failed copy), nothing is written or copied.
pub struct Unavailable;

impl SavePathChooser for Unavailable {
    fn choose_save_path(&self, _default_path: String) -> crate::browse::browse_api::ApiFuture<Option<String>> {
        Box::pin(async { Err("The save dialog is not available yet".to_string()) })
    }
}

impl Clipboard for Unavailable {
    fn copy_text(&self, _text: &str) -> bool {
        false
    }
}

impl Ops {
    pub fn new(backend: Arc<Backend>, browse: BrowseStore) -> Self {
        Self::with_platform(backend, browse, Arc::new(Unavailable), Arc::new(Unavailable))
    }

    /// `new` with the native save dialog and the clipboard (phase 5b).
    pub fn with_platform(backend: Arc<Backend>, browse: BrowseStore, chooser: Arc<dyn SavePathChooser>, clipboard: Arc<dyn Clipboard>) -> Self {
        let spawner = Arc::new(BackendSpawner(backend.clone()));
        let extra = ExtraParts {
            viewer_api: Arc::new(AppStateViewerApi::new(backend.clone())),
            presign_api: Arc::new(AppStatePresignApi::new(backend.clone())),
            chooser,
            clipboard,
        };
        Self::with_extras(browse, Arc::new(AppStateOpsApi::new(backend.clone())), Arc::new(AppStateQueueApi::new(backend)), spawner, Arc::new(SystemClock), extra)
    }

    /// The wiring over fakes for the file operations; no viewer or presign backend: `actions()` leaves F3, F4
    /// and F9 `NotYetAvailable` (the flows exist and can be driven by hand, their backends answer "not available").
    pub fn with_parts(browse: BrowseStore, api: Arc<dyn OpsApi>, queue_api: Arc<dyn QueueApi>, spawner: Arc<dyn Spawner>, clock: Arc<dyn Clock + Send + Sync>) -> Self {
        let extra = ExtraParts { viewer_api: Arc::new(Unavailable), presign_api: Arc::new(Unavailable), chooser: Arc::new(Unavailable), clipboard: Arc::new(Unavailable) };
        Self { flows_wired: false, ..Self::with_extras(browse, api, queue_api, spawner, clock, extra) }
    }

    pub fn with_extras(
        browse: BrowseStore,
        api: Arc<dyn OpsApi>,
        queue_api: Arc<dyn QueueApi>,
        spawner: Arc<dyn Spawner>,
        clock: Arc<dyn Clock + Send + Sync>,
        extra: ExtraParts,
    ) -> Self {
        let queue = QueueStore::default();
        let toast = ToastStore::new(clock.clone());
        let events = QueueEvents::new(queue.clone(), browse.clone(), queue_api.clone(), spawner.clone(), clock);
        let store = OpsStore::default();
        let viewer = ViewerStore::default();
        let viewer_flow = ViewerFlow::new(browse.clone(), store.clone(), viewer.clone(), extra.viewer_api, extra.chooser.clone(), toast.clone());
        let presign = PresignStore::default();
        let presign_flow = PresignFlow::new(browse.clone(), store.clone(), presign.clone(), extra.presign_api, extra.chooser, extra.clipboard, toast.clone());
        let overlay: Arc<dyn Fn() -> bool + Send + Sync> = {
            let (viewer, presign) = (viewer.clone(), presign.clone());
            Arc::new(move || viewer.is_open() || presign.is_open())
        };
        let flow = OpsFlow::new(browse, store.clone(), api, queue_api.clone(), events.clone()).with_overlay(overlay);
        let queue_actions = QueueActions::new(queue.clone(), queue_api, toast.clone());
        Self { store, queue, toast, flow, events, queue_actions, drag: Arc::default(), viewer, viewer_flow, presign, presign_flow, flows_wired: true, spawner }
    }

    /// The actions for `BrowserView::set_actions`.
    pub fn actions(&self) -> OpsActions {
        let actions = OpsActions::new(self.flow.clone(), self.spawner.clone());
        if self.flows_wired { actions.with_flows(self.viewer_flow.clone(), self.presign_flow.clone()) } else { actions }
    }

    /// For `AppShell::set_job_consumer`.
    pub fn job_consumer(&self) -> Box<dyn JobEventConsumer> {
        Box::new(self.events.clone())
    }

    /// Once after unlock: takes job events again and loads the jobs the backend already holds. Call it
    /// right after unlocking: events that arrive between the lock and this call are dropped.
    pub async fn attach(&self) {
        self.queue.open();
        self.events.seed().await;
    }

    /// Lock: no stale question waits behind the lock screen, the queue is forgotten and ignores late
    /// events until `attach`, and a preview or result still in flight is discarded when it arrives. The
    /// presigned URLs are dropped; a viewer with unsaved edits keeps them (a clean one closes).
    pub fn on_lock(&self) {
        self.reset();
    }

    /// Same as `on_lock`.
    pub fn reset(&self) {
        self.store.set_dialog(None);
        self.store.bump_epoch();
        self.presign_flow.on_lock();
        self.viewer_flow.on_lock();
        self.queue.close();
        self.drag().abort();
    }

    pub fn drag(&self) -> MutexGuard<'_, DragController> {
        self.drag.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

// What the viewer and presign flows call when no backend is wired (`Ops::with_parts`).
impl ViewerApi for Unavailable {
    fn local_text_open(&self, _path: String) -> crate::browse::browse_api::ApiFuture<s3_commander_core::text_doc::LocalTextOpen> {
        Box::pin(async { Err("The viewer is not available".to_string()) })
    }
    fn local_text_save(&self, _path: String, _text: String, _bom: bool, _expected_stamp: Option<String>) -> crate::browse::browse_api::ApiFuture<s3_commander_core::text_doc::SaveOutcome> {
        Box::pin(async { Err("The viewer is not available".to_string()) })
    }
    fn local_text_save_copy(&self, _path: String, _text: String, _bom: bool, _overwrite: bool) -> crate::browse::browse_api::ApiFuture<s3_commander_core::text_doc::SaveOutcome> {
        Box::pin(async { Err("The viewer is not available".to_string()) })
    }
    fn s3_text_open(&self, _profile_id: String, _bucket: String, _key: String) -> crate::browse::browse_api::ApiFuture<s3_commander_core::text_s3::S3TextOpen> {
        Box::pin(async { Err("The viewer is not available".to_string()) })
    }
    fn s3_text_save(&self, _args: crate::viewer::viewer_api::S3TextSaveArgs) -> crate::browse::browse_api::ApiFuture<s3_commander_core::text_doc::SaveOutcome> {
        Box::pin(async { Err("The viewer is not available".to_string()) })
    }
}

impl PresignApi for Unavailable {
    fn presign_preview(&self, _profile_id: String, _bucket: String, _items: Vec<s3_commander_core::presign::PresignTarget>) -> crate::browse::browse_api::ApiFuture<s3_commander_core::presign::PresignPreview> {
        Box::pin(async { Err("Presigned URLs are not available".to_string()) })
    }
    fn presign_urls(&self, _profile_id: String, _bucket: String, _items: Vec<s3_commander_core::presign::PresignTarget>, _expires_secs: u64, _download_filename: Option<String>) -> crate::browse::browse_api::ApiFuture<s3_commander_core::presign::PresignReport> {
        Box::pin(async { Err("Presigned URLs are not available".to_string()) })
    }
    fn write_text_file(&self, _path: String, _contents: String, _overwrite: bool) -> crate::browse::browse_api::ApiFuture<()> {
        Box::pin(async { Err("Presigned URLs are not available".to_string()) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browse::fake_api::rig;
    use crate::ops::ops_api::fake::FakeOpsApi;
    use crate::ops::ops_store::Dialog;
    use crate::ops::spawner::manual::ManualSpawner;
    use crate::queue::queue_api::fake::FakeQueueApi;
    use crate::queue::queue_fixtures::with_state;
    use s3_commander_core::transfer_job::JobState;

    fn ops() -> (Ops, Arc<FakeQueueApi>) {
        let rig = rig();
        let queue_api = FakeQueueApi::new();
        let ops = Ops::with_parts(rig.store.clone(), FakeOpsApi::new(), queue_api.clone(), Arc::new(ManualSpawner::default()), rig.clock.clone());
        (ops, queue_api)
    }

    #[tokio::test]
    async fn attach_seeds_the_queue_from_the_backend() {
        let (ops, queue_api) = ops();
        queue_api.list.answer(|_| Ok(vec![with_state("old", JobState::Failed)]));
        ops.attach().await;
        assert_eq!(ops.queue.read(|state| state.jobs.len()), 1);
    }

    #[tokio::test]
    async fn reset_on_lock_closes_the_dialog_and_forgets_the_queue_and_any_drag() {
        let (ops, _) = ops();
        ops.store.set_dialog(Some(Dialog::Busy { label: "x".into() }));
        ops.queue.apply_state(with_state("a", JobState::Running));
        ops.drag().press_row(crate::browse::types::Side::Left, "a.txt", 0.0, 0.0, 0, false);
        ops.reset();
        assert!(ops.store.dialog().is_none());
        assert!(ops.queue.read(|state| state.jobs.is_empty()));
        assert!(!ops.drag().is_pressed());
    }

    #[tokio::test]
    async fn events_after_the_lock_do_not_resurrect_rows_until_the_next_attach() {
        let (ops, _) = ops();
        ops.queue.apply_state(with_state("a", JobState::Running));
        ops.reset();
        ops.events.on_state(with_state("a", JobState::Running));
        assert!(ops.queue.read(|state| state.jobs.is_empty()), "a late event after the lock");
        ops.attach().await;
        ops.events.on_state(with_state("b", JobState::Running));
        assert_eq!(ops.queue.read(|state| state.jobs.len()), 1);
    }

    #[tokio::test]
    async fn on_lock_is_reset_and_a_plan_in_flight_is_dropped() {
        let rig = rig();
        let fake = FakeOpsApi::new();
        let answer = fake.preview.defer();
        let ops = Ops::with_parts(rig.store.clone(), fake, FakeQueueApi::new(), Arc::new(ManualSpawner::default()), rig.clock.clone());
        rig.store.update(|state| {
            state.left.source = Some(crate::browse::types::PanelSource::Local);
            state.left.path = "/h".into();
            state.left.entries = vec![crate::browse::types::PanelEntry::file("a", 1, None)];
            state.left.cursor = 1;
            state.right.source = Some(crate::browse::types::PanelSource::Local);
            state.right.path = "/g".into();
        });
        let flow = ops.flow.clone();
        let planning = tokio::spawn(async move { flow.start_transfer(s3_commander_core::transfer_plan::Mode::Copy, crate::browse::types::Side::Left).await });
        tokio::task::yield_now().await;
        assert!(ops.store.is_busy());
        ops.on_lock();
        answer.send(Ok(crate::ops::ops_test_support::summary(vec![]))).unwrap();
        planning.await.unwrap();
        assert!(ops.store.dialog().is_none());
    }

    #[test]
    fn the_wiring_hands_out_the_browser_actions_and_the_job_consumer() {
        let (ops, _) = ops();
        let _actions = ops.actions();
        let _consumer: Box<dyn JobEventConsumer> = ops.job_consumer();
    }

    fn wired() -> (Ops, crate::browse::fake_api::Rig, Arc<ManualSpawner>, Arc<crate::viewer::viewer_api::fake::FakeViewerApi>) {
        use crate::ops::clipboard::fake::FakeClipboard;
        use crate::ops::presign_api::fake::FakePresignApi;
        use crate::ops::save_chooser::fake::FakeChooser;
        let rig = rig();
        let viewer_api = crate::viewer::viewer_api::fake::FakeViewerApi::new();
        let spawner = Arc::new(ManualSpawner::default());
        let extra = ExtraParts { viewer_api: viewer_api.clone(), presign_api: FakePresignApi::new(), chooser: FakeChooser::new(), clipboard: Arc::new(FakeClipboard::default()) };
        let ops = Ops::with_extras(rig.store.clone(), FakeOpsApi::new(), FakeQueueApi::new(), spawner.clone(), rig.clock.clone(), extra);
        (ops, rig, spawner, viewer_api)
    }

    #[tokio::test]
    async fn actions_start_the_viewer_flow_when_the_extras_are_wired_and_stay_not_available_with_parts() {
        use crate::browser::browser_ops::BrowserActions;
        let (ops, rig, spawner, viewer_api) = wired();
        rig.store.update(|state| {
            state.left.source = Some(crate::browse::types::PanelSource::Local);
            state.left.path = "/h".into();
            state.left.entries = vec![crate::browse::types::PanelEntry::file("a.txt", 1, None)];
            state.left.cursor = 1;
        });
        viewer_api.local_open.answer(|_| Ok(s3_commander_core::text_doc::LocalTextOpen { text: "x".into(), bom: false, size: 1, stamp: "1:1".into() }));
        assert_eq!(ops.actions().run(crate::browser::browser_ops::BrowserOp::View, crate::browse::types::Side::Left), "");
        spawner.run_all().await;
        assert!(ops.viewer.is_open());
        let (plain, ..) = ops_with_parts();
        assert_eq!(plain.actions().run(crate::browser::browser_ops::BrowserOp::View, crate::browse::types::Side::Left), "View is not available yet");
    }

    fn ops_with_parts() -> (Ops, Arc<FakeQueueApi>) {
        ops()
    }

    #[tokio::test]
    async fn lock_drops_the_presigned_urls_and_keeps_only_unsaved_viewer_edits() {
        use crate::ops::presign_store::PresignDialog;
        use crate::viewer::viewer_store::{ViewerSession, ViewerSource};
        let (ops, ..) = wired();
        ops.presign.set(Some(PresignDialog::Result { items: vec![], total: 0, capped: false }));
        let session = |text: &str| ViewerSession {
            side: crate::browse::types::Side::Left,
            profile_id: None,
            name: "a.txt".into(),
            kind: crate::viewer::text_kind::FileKind::Text,
            mode: crate::viewer::viewer_store::ViewerMode::Edit,
            source: ViewerSource::Local { path: "/h/a.txt".into() },
            stamp: "1:1".into(),
            bom: false,
            line_ending: crate::viewer::text_kind::LineEnding::Lf,
            saved_text: "saved".into(),
            text: text.into(),
            view: crate::viewer::viewer_store::ViewerView::Text,
            delimiter: crate::viewer::csv::Delimiter::Comma,
            header_row: true,
            wrap: false,
            saving: false,
            guard: None,
            close_after_save: false,
            error: String::new(),
        };
        ops.viewer.set_session(Some(session("unsaved")));
        ops.on_lock();
        assert!(ops.presign.dialog().is_none());
        assert_eq!(ops.viewer.session().map(|s| s.text), Some("unsaved".into()));
        ops.viewer.set_session(Some(session("saved")));
        ops.on_lock();
        assert!(!ops.viewer.is_open());
    }
}
