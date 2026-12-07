use std::sync::Arc;

use super::*;
use crate::browse::fake_api::ManualClock;
use crate::queue::queue_api::fake::FakeQueueApi;
use crate::queue::queue_fixtures::with_state;
use s3_commander_core::transfer_job::JobState;

fn setup(jobs: &[(&str, JobState)]) -> (QueueActions, QueueStore, Arc<FakeQueueApi>, ToastStore) {
    let store = QueueStore::default();
    jobs.iter().for_each(|(id, state)| store.apply_state(with_state(id, *state)));
    let api = FakeQueueApi::new();
    let toast = ToastStore::new(Arc::new(ManualClock::default()));
    (QueueActions::new(store.clone(), api.clone(), toast.clone()), store, api, toast)
}
fn ids(store: &QueueStore) -> Vec<String> {
    store.read(|state| state.jobs.iter().map(|job| job.snapshot.id.clone()).collect())
}

#[tokio::test]
async fn cancel_retry_and_dismiss_call_their_commands_with_the_job_id_and_dismiss_removes_the_row() {
    let (actions, store, api, _) = setup(&[("run", JobState::Running), ("bad", JobState::Failed)]);
    actions.run_action(JobAction::Cancel, "run").await;
    assert_eq!(api.cancel.calls(), ["run"]);
    actions.run_action(JobAction::Retry, "bad").await;
    assert_eq!(api.retry.calls(), ["bad"]);
    actions.run_action(JobAction::Dismiss, "bad").await;
    assert_eq!(api.dismiss.calls(), ["bad"]);
    assert_eq!(ids(&store), ["run"]);
}

#[tokio::test]
async fn a_failed_dismiss_still_removes_the_row_and_says_what_went_wrong() {
    let (actions, store, api, toast) = setup(&[("bad", JobState::Failed)]);
    api.dismiss.answer(|_| Err("could not abort the incomplete upload u1".into()));
    actions.run_action(JobAction::Dismiss, "bad").await;
    assert!(ids(&store).is_empty());
    let shown = toast.current().unwrap();
    assert!(!shown.ok && shown.message.contains("could not abort the incomplete upload u1"));
}

#[tokio::test]
async fn a_failed_cancel_or_retry_is_told_in_a_toast_and_keeps_the_row() {
    let (actions, store, api, toast) = setup(&[("run", JobState::Running)]);
    api.cancel.answer(|_| Err("no such job".into()));
    actions.run_action(JobAction::Cancel, "run").await;
    assert_eq!(ids(&store), ["run"]);
    assert_eq!(toast.current().map(|t| t.message), Some("no such job".into()));
}

#[tokio::test]
async fn clear_finished_dismisses_every_finished_job_and_keeps_the_running_and_queued_ones() {
    let (actions, store, api, _) = setup(&[("d", JobState::Done), ("f", JobState::Failed), ("c", JobState::Cancelled), ("run", JobState::Running), ("q", JobState::Queued)]);
    assert!(actions.has_finished());
    actions.clear_finished().await;
    let mut dismissed = api.dismiss.calls();
    dismissed.sort();
    assert_eq!(dismissed, ["c", "d", "f"]);
    assert_eq!(ids(&store), ["run", "q"]);
}

#[test]
fn clear_finished_is_not_offered_while_nothing_has_finished() {
    let (actions, ..) = setup(&[("run", JobState::Running)]);
    assert!(!actions.has_finished());
}
