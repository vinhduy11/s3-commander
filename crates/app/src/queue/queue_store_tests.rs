use super::*;
use crate::queue::queue_logic::Sample;
use crate::queue::queue_fixtures::{snapshot, with_state};
use s3_commander_core::transfer_job::{JobState, ProgressEvent};

fn meta() -> JobMeta {
    JobMeta {
        source: Location::Local { path: "/home/me".into() },
        dest: Location::Bucket { bucket: "alpha".into(), prefix: "in/".into() },
        mode: Mode::Copy,
    }
}
fn ids(store: &QueueStore) -> Vec<String> {
    store.read(|state| state.jobs.iter().map(|entry| entry.snapshot.id.clone()).collect())
}
fn running(id: &str) -> JobSnapshot {
    with_state(id, JobState::Running)
}

#[test]
fn clear_forgets_jobs_and_collapses_remove_drops_one_job_and_its_meta() {
    let store = QueueStore::default();
    store.apply_state(running("a"));
    store.apply_state(running("b"));
    store.set_meta("a", meta());
    store.set_expanded(true);
    store.remove("a");
    assert_eq!(ids(&store), ["b"]);
    assert!(store.read(|state| state.meta.is_empty()));
    store.clear();
    assert_eq!(store.read(|state| (state.jobs.len(), state.expanded)), (0, false));
}

#[test]
fn a_job_that_runs_again_is_refreshed_again_when_it_finishes_again() {
    let store = QueueStore::default();
    store.apply_state(with_state("a", JobState::Failed));
    store.mark_refreshed("a");
    store.apply_state(with_state("a", JobState::Done));
    assert!(store.read(|state| state.refreshed.contains("a")), "still the same finished state family: kept");
    store.apply_state(with_state("a", JobState::Queued));
    assert!(store.read(|state| state.refreshed.is_empty()), "a retry clears the mark");
}

#[test]
fn progress_goes_to_the_reducer_with_the_given_time() {
    let store = QueueStore::default();
    store.apply_state(snapshot());
    store.apply_progress(ProgressEvent { job_id: "job-1".into(), item_name: "a".into(), item_index: 0, item_count: 3, item_bytes_done: 1, item_bytes_total: 2, job_bytes_done: 5, job_bytes_total: 1000 }, 42);
    assert_eq!(store.read(|state| state.jobs[0].samples.clone()), [Sample { at: 42, bytes: 5 }]);
}

#[test]
fn every_change_notifies_the_listener() {
    let store = QueueStore::default();
    store.apply_state(snapshot());
    store.set_expanded(true);
    assert_eq!(store.version(), 2);
}

#[test]
fn transfers_are_active_while_any_job_is_not_finished() {
    let store = QueueStore::default();
    assert!(!store.transfers_active());
    store.apply_state(with_state("a", JobState::Done));
    assert!(!store.transfers_active());
    store.apply_state(with_state("b", JobState::Cancelling));
    assert!(store.transfers_active());
}

#[test]
fn after_close_state_and_progress_events_do_not_bring_back_rows_until_open() {
    let store = QueueStore::default();
    store.apply_state(snapshot());
    store.close();
    assert!(store.read(|state| state.jobs.is_empty()), "close forgets the jobs");
    store.apply_state(snapshot());
    store.apply_progress(ProgressEvent { job_id: "job-1".into(), item_name: "a".into(), item_index: 0, item_count: 1, item_bytes_done: 1, item_bytes_total: 2, job_bytes_done: 5, job_bytes_total: 10 }, 1);
    assert!(store.read(|state| state.jobs.is_empty()));
    store.open();
    store.apply_state(snapshot());
    assert_eq!(store.read(|state| state.jobs.len()), 1);
}
