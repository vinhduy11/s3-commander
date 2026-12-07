//! What one row of the queue panel shows, computed from a job (the logic of the former React frontend's panel
//! `JobRow`): title, state, bar percent, current item, the facts line, buttons and failures. The phase 4b
//! view only draws it.

use s3_commander_core::transfer_job::JobState;
use s3_commander_core::transfer_plan::ItemFailure;

use super::queue_logic::{JobAction, QueueJob, buttons_for, eta_seconds, format_eta, format_speed, job_bytes, speed_of, state_label};
use crate::browse::navigation::format_size;

#[derive(Debug, Clone, PartialEq)]
pub struct JobRowModel {
    pub id: String,
    pub title: String,
    pub state: JobState,
    pub state_label: &'static str,
    /// 0 to 100, for the progress bar.
    pub percent: u8,
    /// The item being transferred; only while the job runs.
    pub current_name: Option<String>,
    /// "2.0 KB / 4.0 KB", speed, ETA, "Item 2 of 3", "1 skipped": in this order, each only when known.
    pub facts: Vec<String>,
    pub buttons: &'static [JobAction],
    pub message: Option<String>,
    /// "N failed", offered as an expander for a finished job with failures.
    pub failures_label: Option<String>,
    pub failures: Vec<ItemFailure>,
    /// "and N more" when the backend cut the failure list.
    pub more_failures_text: Option<String>,
}

pub fn job_row(job: &QueueJob) -> JobRowModel {
    let snapshot = &job.snapshot;
    let running = snapshot.state == JobState::Running;
    let bytes = job_bytes(job);
    let percent = if bytes.total > 0 { (bytes.done * 100 / bytes.total).min(100) as u8 } else { 0 };
    let speed = if running { speed_of(&job.samples) } else { None };
    let eta = eta_seconds(bytes.total.saturating_sub(bytes.done), speed);
    let current = job.progress.as_ref().map(|event| event.item_name.clone()).or_else(|| snapshot.current_name.clone());
    let item_text = match &job.progress {
        Some(event) if running => format!("Item {} of {}", event.item_index + 1, event.item_count),
        _ => format!("{} of {} items", snapshot.items_done + snapshot.items_skipped, snapshot.item_count),
    };
    let mut facts = Vec::new();
    if bytes.total > 0 {
        facts.push(format!("{} / {}", format_size(bytes.done), format_size(bytes.total)));
    }
    if let Some(speed) = speed {
        facts.push(format_speed(speed));
    }
    if running && eta.is_some() {
        facts.push(format_eta(eta));
    }
    if snapshot.item_count > 0 {
        facts.push(item_text);
    }
    if snapshot.items_skipped > 0 {
        facts.push(format!("{} skipped", snapshot.items_skipped));
    }
    let with_failures = snapshot.state.is_finished() && snapshot.failures_total > 0;
    JobRowModel {
        id: snapshot.id.clone(),
        title: snapshot.title.clone(),
        state: snapshot.state,
        state_label: state_label(snapshot.state),
        percent,
        current_name: if running { current } else { None },
        facts,
        buttons: buttons_for(snapshot.state),
        message: snapshot.message.clone(),
        failures_label: with_failures.then(|| format!("{} failed", snapshot.failures_total)),
        failures: snapshot.failures.clone(),
        more_failures_text: (snapshot.failures_total > snapshot.failures.len()).then(|| format!("and {} more", snapshot.failures_total - snapshot.failures.len())),
    }
}

#[cfg(test)]
#[path = "job_row_tests.rs"]
mod tests;
