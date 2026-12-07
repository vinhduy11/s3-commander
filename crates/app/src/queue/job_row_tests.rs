use super::*;
use crate::queue::queue_fixtures::snapshot;
use crate::queue::queue_logic::apply_progress_event;
use s3_commander_core::transfer_job::{JobSnapshot, JobState, ProgressEvent};
use s3_commander_core::transfer_plan::ItemFailure;

fn job(snap: JobSnapshot) -> QueueJob {
    QueueJob { snapshot: snap, progress: None, samples: Vec::new() }
}
fn progress(index: usize, done: u64) -> ProgressEvent {
    ProgressEvent { job_id: "job-1".into(), item_name: "big.bin".into(), item_index: index, item_count: 3, item_bytes_done: 10, item_bytes_total: 20, job_bytes_done: done, job_bytes_total: 4096 }
}

#[test]
fn shows_title_state_current_item_bytes_percent_speed_eta_and_item_counts() {
    let mut jobs = vec![job(JobSnapshot { bytes_total: 4096, bytes_done: 1024, ..snapshot() })];
    apply_progress_event(&mut jobs, progress(1, 1024), 0);
    apply_progress_event(&mut jobs, progress(1, 2048), 1000);
    let row = job_row(&jobs[0]);
    assert_eq!(row.title, "Upload 3 items to alpha/in/");
    assert_eq!(row.state_label, "Running");
    assert_eq!(row.current_name.as_deref(), Some("big.bin"));
    assert_eq!(row.facts, ["2.0 KB / 4.0 KB", "1.0 KB/s", "0:02", "Item 2 of 3"]);
    assert_eq!(row.percent, 50);
}

#[test]
fn a_finished_row_counts_items_instead_and_shows_skipped_and_has_no_speed_or_eta() {
    let row = job_row(&job(JobSnapshot { state: JobState::Done, items_done: 2, items_skipped: 1, bytes_total: 0, ..snapshot() }));
    assert_eq!(row.facts, ["3 of 3 items", "1 skipped"]);
    assert_eq!(row.current_name, None);
    assert_eq!(row.percent, 0);
}

#[test]
fn the_buttons_follow_the_state_table() {
    assert_eq!(job_row(&job(snapshot())).buttons, [JobAction::Cancel]);
    assert_eq!(job_row(&job(JobSnapshot { state: JobState::Failed, ..snapshot() })).buttons, [JobAction::Retry, JobAction::Dismiss]);
}

#[test]
fn percent_never_exceeds_one_hundred() {
    assert_eq!(job_row(&job(JobSnapshot { bytes_total: 10, bytes_done: 99, ..snapshot() })).percent, 100);
}

#[test]
fn lists_failures_behind_a_count_and_the_job_message_only_for_finished_jobs() {
    let failures = vec![ItemFailure { name: "/home/me/a.bin".into(), message: "access denied".into() }, ItemFailure { name: "/home/me/b.bin".into(), message: "timeout".into() }];
    let row = job_row(&job(JobSnapshot { state: JobState::Failed, message: Some("cannot list the folder".into()), items_failed: 2, failures_total: 2, failures, ..snapshot() }));
    assert_eq!(row.message.as_deref(), Some("cannot list the folder"));
    assert_eq!(row.failures_label.as_deref(), Some("2 failed"));
    assert_eq!(row.failures.len(), 2);
    assert_eq!(row.more_failures_text, None);
    let running = job_row(&job(JobSnapshot { failures_total: 2, ..snapshot() }));
    assert_eq!(running.failures_label, None);
}

#[test]
fn says_when_the_failure_list_is_cut() {
    let row = job_row(&job(JobSnapshot { state: JobState::Failed, items_failed: 300, failures_total: 300, failures: vec![ItemFailure { name: "a".into(), message: "x".into() }], ..snapshot() }));
    assert_eq!(row.failures_label.as_deref(), Some("300 failed"));
    assert_eq!(row.more_failures_text.as_deref(), Some("and 299 more"));
}
