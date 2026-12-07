use super::*;
use crate::queue::queue_fixtures::snapshot;
use s3_commander_core::transfer_job::{JobSnapshot, JobState, ProgressEvent};

fn progress(done: u64) -> ProgressEvent {
    ProgressEvent { job_id: "job-1".into(), item_name: "big.bin".into(), item_index: 0, item_count: 3, item_bytes_done: 100, item_bytes_total: 500, job_bytes_done: done, job_bytes_total: 1000 }
}
fn job(snap: JobSnapshot) -> QueueJob {
    QueueJob { snapshot: snap, progress: None, samples: Vec::new() }
}
fn snap(id: &str) -> JobSnapshot {
    JobSnapshot { id: id.into(), ..snapshot() }
}
fn state_of(id: &str, state: JobState) -> JobSnapshot {
    JobSnapshot { id: id.into(), state, ..snapshot() }
}
fn ids(jobs: &[QueueJob]) -> Vec<&str> {
    jobs.iter().map(|entry| entry.snapshot.id.as_str()).collect()
}
fn sample(at: u64, bytes: u64) -> Sample {
    Sample { at, bytes }
}

// ---- event reducer

#[test]
fn a_state_event_adds_a_new_job_at_the_end_and_replaces_a_known_one_in_place() {
    let mut jobs = Vec::new();
    apply_state_event(&mut jobs, snap("a"));
    apply_state_event(&mut jobs, snap("b"));
    assert_eq!(ids(&jobs), ["a", "b"]);
    apply_state_event(&mut jobs, state_of("a", JobState::Done));
    let states: Vec<_> = jobs.iter().map(|entry| (entry.snapshot.id.as_str(), entry.snapshot.state)).collect();
    assert_eq!(states, [("a", JobState::Done), ("b", JobState::Running)]);
}

#[test]
fn a_progress_event_updates_the_running_job_and_records_a_speed_sample() {
    let mut jobs = vec![job(snapshot())];
    assert!(apply_progress_event(&mut jobs, progress(100), 1000));
    let progress = jobs[0].progress.as_ref().unwrap();
    assert_eq!((progress.item_name.as_str(), progress.job_bytes_done), ("big.bin", 100));
    assert_eq!(jobs[0].samples, [sample(1000, 100)]);
}

#[test]
fn progress_for_an_unknown_job_or_a_finished_job_is_ignored() {
    let mut unknown = vec![job(snap("x"))];
    assert!(!apply_progress_event(&mut unknown, progress(100), 1));
    assert_eq!(unknown, vec![job(snap("x"))]);
    let mut done = vec![job(state_of("job-1", JobState::Done))];
    let before = done.clone();
    assert!(!apply_progress_event(&mut done, progress(100), 1));
    assert_eq!(done, before);
}

#[test]
fn samples_older_than_the_window_are_dropped() {
    let mut jobs = vec![job(snapshot())];
    apply_progress_event(&mut jobs, progress(10), 0);
    apply_progress_event(&mut jobs, progress(20), 1000);
    apply_progress_event(&mut jobs, progress(30), SPEED_WINDOW_MS + 1500);
    let bytes: Vec<u64> = jobs[0].samples.iter().map(|sample| sample.bytes).collect();
    assert_eq!(bytes, [30]);
}

#[test]
fn a_state_event_that_leaves_running_clears_the_progress_and_the_samples_running_keeps_them() {
    let mut jobs = vec![job(snapshot())];
    apply_progress_event(&mut jobs, progress(100), 1000);
    apply_state_event(&mut jobs, state_of("job-1", JobState::Running));
    assert_eq!(jobs[0].samples.len(), 1);
    apply_state_event(&mut jobs, state_of("job-1", JobState::Failed));
    assert!(jobs[0].samples.is_empty());
    assert!(jobs[0].progress.is_none());
}

#[test]
fn remove_job_drops_one_job() {
    let mut jobs = vec![job(snap("a")), job(snap("b"))];
    remove_job(&mut jobs, "a");
    assert_eq!(ids(&jobs), ["b"]);
}

#[test]
fn bytes_shown_never_go_below_what_the_last_progress_event_said() {
    let mut jobs = vec![job(JobSnapshot { bytes_done: 50, ..snapshot() })];
    apply_progress_event(&mut jobs, progress(300), 5);
    assert_eq!(job_bytes(&jobs[0]), Bytes { done: 300, total: 1000 });
    apply_state_event(&mut jobs, JobSnapshot { state: JobState::Done, bytes_done: 1000, ..snapshot() });
    assert_eq!(job_bytes(&jobs[0]), Bytes { done: 1000, total: 1000 });
}

// ---- speed and ETA

#[test]
fn speed_is_bytes_over_time_between_the_first_and_last_sample_of_the_window() {
    assert_eq!(speed_of(&[sample(0, 0), sample(1000, 1000), sample(2000, 3000)]), Some(1500.0));
}

#[test]
fn no_speed_with_fewer_than_two_samples_or_no_time_between_them() {
    assert_eq!(speed_of(&[]), None);
    assert_eq!(speed_of(&[sample(0, 5)]), None);
    assert_eq!(speed_of(&[sample(7, 5), sample(7, 9)]), None);
}

#[test]
fn a_speed_of_zero_stalled_is_reported_as_zero_not_as_unknown() {
    assert_eq!(speed_of(&[sample(0, 5), sample(1000, 5)]), Some(0.0));
}

#[test]
fn eta_is_the_remaining_bytes_over_the_speed_rounded_up_unknown_without_a_speed() {
    assert_eq!(eta_seconds(3000, Some(1000.0)), Some(3));
    assert_eq!(eta_seconds(2500, Some(1000.0)), Some(3));
    assert_eq!(eta_seconds(0, Some(1000.0)), Some(0));
    assert_eq!(eta_seconds(100, Some(0.0)), None);
    assert_eq!(eta_seconds(100, None), None);
}

#[test]
fn formats_speed_and_time() {
    assert_eq!(format_speed(1536.0), "1.5 KB/s");
    assert_eq!(format_speed(0.0), "0 B/s");
    assert_eq!(format_eta(Some(5)), "0:05");
    assert_eq!(format_eta(Some(65)), "1:05");
    assert_eq!(format_eta(Some(3725)), "1:02:05");
    assert_eq!(format_eta(None), "");
}

// ---- status text and buttons

#[test]
fn status_is_idle_with_no_active_job() {
    assert_eq!(status_text(&[]), "Idle");
    assert_eq!(status_text(&[job(state_of("a", JobState::Done))]), "Idle");
}

#[test]
fn status_counts_running_and_queued_jobs_with_the_overall_percentage_of_the_running_ones() {
    let jobs = [
        job(JobSnapshot { id: "a".into(), bytes_total: 1000, bytes_done: 400, ..snapshot() }),
        job(JobSnapshot { id: "b".into(), bytes_total: 1000, bytes_done: 400, ..snapshot() }),
        job(JobSnapshot { id: "c".into(), state: JobState::Queued, bytes_total: 0, ..snapshot() }),
    ];
    assert_eq!(status_text(&jobs), "2 running, 1 queued, 40%");
}

#[test]
fn status_omits_what_is_zero_counts_cancelling_as_running_and_mentions_failures_when_idle() {
    assert_eq!(status_text(&[job(JobSnapshot { state: JobState::Queued, bytes_total: 0, ..snapshot() })]), "1 queued");
    assert_eq!(status_text(&[job(JobSnapshot { state: JobState::Cancelling, bytes_total: 0, ..snapshot() })]), "1 running");
    assert_eq!(status_text(&[job(state_of("a", JobState::Failed)), job(state_of("b", JobState::Done))]), "Idle, 1 failed");
}

#[test]
fn each_state_offers_its_buttons() {
    use JobAction::*;
    let table: [(JobState, &[JobAction]); 6] = [
        (JobState::Queued, &[Cancel]),
        (JobState::Running, &[Cancel]),
        (JobState::Cancelling, &[]),
        (JobState::Failed, &[Retry, Dismiss]),
        (JobState::Cancelled, &[Retry, Dismiss]),
        (JobState::Done, &[Dismiss]),
    ];
    for (state, expected) in table {
        assert_eq!(buttons_for(state), expected, "{state:?}");
    }
}

#[test]
fn the_speed_follows_the_last_window_not_the_whole_transfer() {
    let mut jobs = vec![job(snapshot())];
    apply_progress_event(&mut jobs, progress(0), 0);
    apply_progress_event(&mut jobs, progress(100), 10_000);
    apply_progress_event(&mut jobs, progress(200), 11_000);
    // the sample at 0 is older than the window: 100 B over 1 s, not 200 B over 11 s
    assert_eq!(jobs[0].samples.len(), 2);
    assert_eq!(speed_of(&jobs[0].samples), Some(100.0));
}

#[test]
fn a_sample_exactly_one_window_old_is_kept_and_one_millisecond_older_is_not() {
    let mut jobs = vec![job(snapshot())];
    apply_progress_event(&mut jobs, progress(1), 5_000);
    apply_progress_event(&mut jobs, progress(2), 5_000 + SPEED_WINDOW_MS);
    assert_eq!(jobs[0].samples.len(), 2);
    apply_progress_event(&mut jobs, progress(3), 5_001 + SPEED_WINDOW_MS);
    assert_eq!(jobs[0].samples.iter().map(|sample| sample.bytes).collect::<Vec<_>>(), [2, 3]);
}
