//! Pure logic of the transfer queue: the job rows, the reducer for the state and progress events, speed
//! and ETA, the status line and which buttons a job state offers. No GPUI, no store.
//! The job snapshots and progress events are the core types (`JobSnapshot`, `ProgressEvent`).

use s3_commander_core::transfer_job::{JobSnapshot, JobState, ProgressEvent};

use crate::browse::navigation::format_size;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sample {
    /// Milliseconds on the queue's clock.
    pub at: u64,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct QueueJob {
    pub snapshot: JobSnapshot,
    pub progress: Option<ProgressEvent>,
    pub samples: Vec<Sample>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobAction {
    Cancel,
    Retry,
    Dismiss,
}

impl JobAction {
    pub fn label(self) -> &'static str {
        match self {
            JobAction::Cancel => "Cancel",
            JobAction::Retry => "Retry",
            JobAction::Dismiss => "Dismiss",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bytes {
    pub done: u64,
    pub total: u64,
}

/// Speed is measured over the last few seconds, so it follows the transfer but does not jump.
pub const SPEED_WINDOW_MS: u64 = 5000;

pub fn state_label(state: JobState) -> &'static str {
    match state {
        JobState::Queued => "Queued",
        JobState::Running => "Running",
        JobState::Done => "Done",
        JobState::Failed => "Failed",
        JobState::Cancelling => "Cancelling",
        JobState::Cancelled => "Cancelled",
    }
}

/// A state event adds a job at the end or replaces it in place; progress only survives while it keeps running.
pub fn apply_state_event(jobs: &mut Vec<QueueJob>, incoming: JobSnapshot) {
    let still_running = incoming.state == JobState::Running;
    match jobs.iter_mut().find(|entry| entry.snapshot.id == incoming.id) {
        None => jobs.push(QueueJob { snapshot: incoming, progress: None, samples: Vec::new() }),
        Some(entry) => {
            if !still_running {
                entry.progress = None;
                entry.samples.clear();
            }
            entry.snapshot = incoming;
        }
    }
}

/// Progress for a running job; unknown and finished jobs are ignored (a late event must not revive a row).
/// True when the event was applied.
pub fn apply_progress_event(jobs: &mut [QueueJob], event: ProgressEvent, now_ms: u64) -> bool {
    let Some(target) = jobs.iter_mut().find(|entry| entry.snapshot.id == event.job_id) else { return false };
    if target.snapshot.state != JobState::Running {
        return false;
    }
    target.samples.push(Sample { at: now_ms, bytes: event.job_bytes_done });
    let oldest = now_ms.saturating_sub(SPEED_WINDOW_MS);
    target.samples.retain(|sample| sample.at >= oldest);
    target.progress = Some(event);
    true
}

pub fn remove_job(jobs: &mut Vec<QueueJob>, job_id: &str) {
    jobs.retain(|entry| entry.snapshot.id != job_id);
}

/// Bytes of the job: the newer of the last state event and the last progress event.
pub fn job_bytes(job: &QueueJob) -> Bytes {
    let progress = job.progress.as_ref();
    Bytes {
        done: job.snapshot.bytes_done.max(progress.map_or(0, |event| event.job_bytes_done)),
        total: job.snapshot.bytes_total.max(progress.map_or(0, |event| event.job_bytes_total)),
    }
}

/// Bytes per second between the first and last sample of the window; `None` until there are two.
pub fn speed_of(samples: &[Sample]) -> Option<f64> {
    let (first, last) = (samples.first()?, samples.last()?);
    (samples.len() >= 2 && last.at > first.at).then(|| (last.bytes as f64 - first.bytes as f64) * 1000.0 / (last.at - first.at) as f64)
}

/// Whole seconds left at `speed`; `None` while the speed is unknown or zero.
pub fn eta_seconds(remaining_bytes: u64, speed: Option<f64>) -> Option<u64> {
    if remaining_bytes == 0 {
        return Some(0);
    }
    speed.filter(|speed| *speed > 0.0).map(|speed| (remaining_bytes as f64 / speed).ceil() as u64)
}

pub fn format_speed(bytes_per_second: f64) -> String {
    format!("{}/s", format_size(bytes_per_second.round().max(0.0) as u64))
}

pub fn format_eta(seconds: Option<u64>) -> String {
    let Some(seconds) = seconds else { return String::new() };
    let (hours, minutes, rest) = (seconds / 3600, seconds % 3600 / 60, seconds % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{rest:02}") } else { format!("{minutes}:{rest:02}") }
}

/// The collapsed one-liner: "Idle", or "2 running, 1 queued, 40%".
pub fn status_text(jobs: &[QueueJob]) -> String {
    let running: Vec<&QueueJob> = jobs.iter().filter(|entry| matches!(entry.snapshot.state, JobState::Running | JobState::Cancelling)).collect();
    let queued = jobs.iter().filter(|entry| entry.snapshot.state == JobState::Queued).count();
    if running.is_empty() && queued == 0 {
        let failed = jobs.iter().filter(|entry| entry.snapshot.state == JobState::Failed).count();
        return if failed > 0 { format!("Idle, {failed} failed") } else { "Idle".into() };
    }
    let totals = running.iter().map(|entry| job_bytes(entry)).fold(Bytes { done: 0, total: 0 }, |sum, bytes| Bytes { done: sum.done + bytes.done, total: sum.total + bytes.total });
    let mut parts = Vec::new();
    if !running.is_empty() {
        parts.push(format!("{} running", running.len()));
    }
    if queued > 0 {
        parts.push(format!("{queued} queued"));
    }
    if totals.total > 0 {
        parts.push(format!("{}%", totals.done * 100 / totals.total));
    }
    parts.join(", ")
}

/// Which buttons a state offers; to change that, edit this table.
pub fn buttons_for(state: JobState) -> &'static [JobAction] {
    match state {
        JobState::Queued | JobState::Running => &[JobAction::Cancel],
        JobState::Cancelling => &[],
        JobState::Failed | JobState::Cancelled => &[JobAction::Retry, JobAction::Dismiss],
        JobState::Done => &[JobAction::Dismiss],
    }
}

#[cfg(test)]
#[path = "queue_logic_tests.rs"]
mod tests;
