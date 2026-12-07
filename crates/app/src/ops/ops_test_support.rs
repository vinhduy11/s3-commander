//! Test support for the operation flows: a browse store on a fake listing api, scripted ops and queue
//! backends, a manual spawner and clock, wired into one `OpsFlow` (left: local `/home/me` with a.txt,
//! b.txt, c.txt and the cursor on c.txt; right: bucket `alpha`, `in/`, old.txt; profile `p1`).

use std::sync::Arc;

use s3_commander_core::transfer_plan::{ConflictInfo, Direction, PlanSummary};

use super::ops_api::fake::FakeOpsApi;
use super::ops_flow::OpsFlow;
use super::ops_store::OpsStore;
use super::spawner::manual::ManualSpawner;
use super::toast::ToastStore;
use crate::browse::fake_api::{Rig, listing, page, rig};
use crate::browse::panel_state::PanelState;
use crate::browse::types::{PanelEntry, PanelSource, Side};
use crate::queue::queue_api::fake::FakeQueueApi;
use crate::queue::queue_events::QueueEvents;
use crate::queue::queue_store::QueueStore;

pub const L: Side = Side::Left;
pub const R: Side = Side::Right;

pub struct Setup {
    pub rig: Rig,
    pub ops: Arc<FakeOpsApi>,
    pub queue: Arc<FakeQueueApi>,
    pub spawner: Arc<ManualSpawner>,
    pub events: QueueEvents,
    pub store: OpsStore,
    pub toast: ToastStore,
    pub flow: OpsFlow,
}

pub fn file(name: &str) -> PanelEntry {
    PanelEntry::file(name, 1, Some(1))
}

pub fn setup() -> Setup {
    let rig = rig();
    rig.store.update(|state| {
        state.profile_id = Some("p1".into());
        state.set_active(L);
        state.left = PanelState { source: Some(PanelSource::Local), path: "/home/me".into(), entries: vec![file("a.txt"), file("b.txt"), file("c.txt")], cursor: 3, ..PanelState::empty() };
        state.right = PanelState { source: Some(PanelSource::Bucket("alpha".into())), path: "in/".into(), entries: vec![file("old.txt")], cursor: 1, ..PanelState::empty() };
    });
    rig.api.local.answer(|_| Ok(listing("/home/me", vec![file("a.txt")])));
    rig.api.bucket.answer(|_| Ok(page(vec![file("a.txt")], None)));
    let ops = FakeOpsApi::new();
    let queue = FakeQueueApi::new();
    let spawner = Arc::new(ManualSpawner::default());
    let events = QueueEvents::new(QueueStore::default(), rig.store.clone(), queue.clone(), spawner.clone(), rig.clock.clone());
    let store = OpsStore::default();
    let toast = ToastStore::new(rig.clock.clone());
    let flow = OpsFlow::new(rig.store.clone(), store.clone(), ops.clone(), queue.clone(), events.clone());
    Setup { rig, ops, queue, spawner, events, store, toast, flow }
}

pub fn conflict(name: &str) -> ConflictInfo {
    ConflictInfo { dest: format!("alpha/in/{name}"), incoming_size: 5, incoming_modified: Some(100), existing_size: Some(3), existing_modified: Some(50) }
}

pub fn summary(conflicts: Vec<ConflictInfo>) -> PlanSummary {
    PlanSummary { direction: Direction::Upload, files: 3, dirs: 0, total_bytes: 30, conflict_count: conflicts.len(), conflicts }
}
