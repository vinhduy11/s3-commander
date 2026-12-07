use std::sync::Arc;

use super::*;
use crate::browse::browse_store::BrowseStore;
use crate::browse::fake_api::{Rig, listing, page, rig};
use crate::browse::panel_state::PanelState;
use crate::browse::types::{PanelEntry, PanelSource};
use crate::ops::spawner::manual::ManualSpawner;
use crate::queue::queue_api::fake::FakeQueueApi;
use crate::queue::queue_fixtures::with_state;
use s3_commander_core::channel_sink::JobEvent;
use s3_commander_core::transfer_job::{JobState, ProgressEvent};

const L: Side = Side::Left;
const R: Side = Side::Right;

struct Setup {
    rig: Rig,
    events: QueueEvents,
    spawner: Arc<ManualSpawner>,
    api: Arc<FakeQueueApi>,
}

fn file(name: &str) -> PanelEntry {
    PanelEntry::file(name, 1, Some(1))
}

fn setup() -> Setup {
    let rig = rig();
    rig.store.update(|state| {
        state.profile_id = Some("p1".into());
        state.left = PanelState { source: Some(PanelSource::Local), path: "/home/me".into(), entries: vec![file("a.txt")], cursor: 1, ..PanelState::empty() };
        state.right = PanelState { source: Some(PanelSource::Bucket("alpha".into())), path: "in/".into(), entries: vec![file("old.txt")], cursor: 1, ..PanelState::empty() };
    });
    rig.api.local.answer(|_| Ok(listing("/home/me", vec![file("a.txt")])));
    rig.api.bucket.answer(|_| Ok(page(vec![file("old.txt")], None)));
    let spawner = Arc::new(ManualSpawner::default());
    let api = FakeQueueApi::new();
    let events = QueueEvents::new(QueueStore::default(), rig.store.clone(), api.clone(), spawner.clone(), rig.clock.clone());
    Setup { rig, events, spawner, api }
}

fn meta(mode: Mode) -> JobMeta {
    JobMeta { source: Location::Local { path: "/home/me".into() }, dest: Location::Bucket { bucket: "alpha".into(), prefix: "in/".into() }, mode }
}
fn state_event(id: &str, state: JobState) -> JobEvent {
    JobEvent::State(with_state(id, state))
}
fn local_calls(s: &Setup) -> usize {
    s.rig.api.local.calls().len()
}
fn bucket_calls(s: &Setup) -> usize {
    s.rig.api.bucket.calls().len()
}
fn store_of(s: &Setup) -> BrowseStore {
    s.rig.store.clone()
}

#[tokio::test]
async fn consume_feeds_the_store_with_state_and_progress_events() {
    let mut s = setup();
    let progress = ProgressEvent { job_id: "j1".into(), item_name: "a.txt".into(), item_index: 0, item_count: 3, item_bytes_done: 5, item_bytes_total: 10, job_bytes_done: 5, job_bytes_total: 1000 };
    s.events.consume(vec![state_event("j1", JobState::Running), JobEvent::Progress(progress)]);
    let (id, item) = s.events.store().read(|state| (state.jobs[0].snapshot.id.clone(), state.jobs[0].progress.as_ref().map(|p| p.item_name.clone())));
    assert_eq!((id.as_str(), item.as_deref()), ("j1", Some("a.txt")));
}

#[tokio::test]
async fn seeds_the_store_from_the_jobs_the_backend_already_holds() {
    let s = setup();
    s.api.list.answer(|_| Ok(vec![with_state("old", JobState::Failed)]));
    s.events.seed().await;
    assert_eq!(s.events.store().read(|state| state.jobs.iter().map(|job| job.snapshot.id.clone()).collect::<Vec<_>>()), ["old"]);
}

#[tokio::test]
async fn a_failed_job_list_is_ignored() {
    let s = setup();
    s.api.list.answer(|_| Err("boom".into()));
    s.events.seed().await;
    assert!(s.events.store().read(|state| state.jobs.is_empty()));
}

#[tokio::test]
async fn a_finished_upload_refreshes_the_destination_panel_only_once() {
    let mut s = setup();
    s.events.register_job("j1", meta(Mode::Copy));
    s.events.consume(vec![state_event("j1", JobState::Running)]);
    s.spawner.run_all().await;
    assert_eq!((bucket_calls(&s), local_calls(&s)), (0, 0));
    s.events.consume(vec![state_event("j1", JobState::Done), state_event("j1", JobState::Done)]);
    s.spawner.run_all().await;
    assert_eq!((bucket_calls(&s), local_calls(&s)), (1, 0));
    assert_eq!(s.rig.api.bucket.calls()[0].2, "in/");
}

#[tokio::test]
async fn a_finished_move_refreshes_both_panels_and_failed_and_cancelled_jobs_refresh_too() {
    let mut s = setup();
    s.events.register_job("j1", meta(Mode::Move));
    s.events.consume(vec![state_event("j1", JobState::Failed)]);
    s.spawner.run_all().await;
    assert_eq!((local_calls(&s), bucket_calls(&s)), (1, 1));
    s.events.register_job("j2", meta(Mode::Copy));
    s.events.consume(vec![state_event("j2", JobState::Cancelled)]);
    s.spawner.run_all().await;
    assert_eq!(local_calls(&s) + bucket_calls(&s), 3);
}

#[tokio::test]
async fn the_cursor_row_is_kept_after_a_refresh() {
    let mut s = setup();
    store_of(&s).update(|state| state.set_cursor(R, 1));
    s.events.register_job("j1", meta(Mode::Copy));
    s.events.consume(vec![state_event("j1", JobState::Done)]);
    s.spawner.run_all().await;
    assert_eq!(store_of(&s).read(|state| state.panel(R).cursor), 1);
    let _ = L;
}

#[tokio::test]
async fn a_panel_that_moved_elsewhere_is_not_refreshed() {
    let mut s = setup();
    store_of(&s).update(|state| state.right.path = "other/".into());
    s.events.register_job("j1", meta(Mode::Copy));
    s.events.consume(vec![state_event("j1", JobState::Done)]);
    s.spawner.run_all().await;
    assert_eq!((local_calls(&s), bucket_calls(&s)), (0, 0));
}

#[tokio::test]
async fn a_job_that_finished_before_its_id_was_registered_is_refreshed_at_registration() {
    let mut s = setup();
    s.events.consume(vec![state_event("j1", JobState::Done)]);
    s.spawner.run_all().await;
    assert_eq!(bucket_calls(&s), 0);
    s.events.register_job("j1", meta(Mode::Copy));
    s.spawner.run_all().await;
    assert_eq!(bucket_calls(&s), 1);
}

#[tokio::test]
async fn a_retried_job_refreshes_again_when_it_finishes_again() {
    let mut s = setup();
    s.events.register_job("j1", meta(Mode::Copy));
    s.events.consume(vec![state_event("j1", JobState::Failed), state_event("j1", JobState::Queued), state_event("j1", JobState::Done)]);
    s.spawner.run_all().await;
    assert_eq!(bucket_calls(&s), 2);
}
