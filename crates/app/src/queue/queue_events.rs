//! Connects the backend's job events to the queue store and refreshes the panels when a job finishes
//!. The events arrive coalesced through `JobEventConsumer` (see `event_batch`); the
//! flow that started a job calls `register_job` with where it was going, and the job may already have
//! finished by then.

use std::sync::Arc;

use s3_commander_core::channel_sink::JobEvent;
use s3_commander_core::transfer_job::{JobSnapshot, ProgressEvent};
use s3_commander_core::transfer_plan::{Location, Mode};
use s3_commander_core::unlock_throttle::Clock;

use super::queue_api::QueueApi;
use super::queue_store::{JobMeta, QueueStore};
use crate::browse::browse_store::BrowseStore;
use crate::browse::ops_targets::panel_location;
use crate::browse::types::Side;
use crate::event_batch::JobEventConsumer;
use crate::ops::panel_refresh::refresh_panel;
use crate::ops::spawner::Spawner;

#[derive(Clone)]
pub struct QueueEvents {
    store: QueueStore,
    browse: BrowseStore,
    api: Arc<dyn QueueApi>,
    spawner: Arc<dyn Spawner>,
    clock: Arc<dyn Clock + Send + Sync>,
}

impl QueueEvents {
    pub fn new(store: QueueStore, browse: BrowseStore, api: Arc<dyn QueueApi>, spawner: Arc<dyn Spawner>, clock: Arc<dyn Clock + Send + Sync>) -> Self {
        Self { store, browse, api, spawner, clock }
    }

    pub fn store(&self) -> &QueueStore {
        &self.store
    }

    /// The panels showing the job's destination (and, for a move, its source) as they are now.
    fn panels_to_refresh(&self, meta: &JobMeta) -> Vec<Side> {
        let shown = |location: &Location| -> Vec<Side> {
            self.browse.read(|state| Side::BOTH.into_iter().filter(|side| panel_location(state.panel(*side)).as_ref() == Some(location)).collect())
        };
        let mut sides = shown(&meta.dest);
        if meta.mode == Mode::Move {
            for side in shown(&meta.source) {
                if !sides.contains(&side) {
                    sides.push(side);
                }
            }
        }
        sides
    }

    /// Once per finished state, when both the finished job and what the flow registered about it are known.
    fn refresh_if_finished(&self, job_id: &str) {
        let due = self.store.read(|state| {
            let job = state.jobs.iter().find(|entry| entry.snapshot.id == job_id)?;
            let meta = state.meta.get(job_id)?;
            (job.snapshot.state.is_finished() && !state.refreshed.contains(job_id)).then(|| meta.clone())
        });
        let Some(meta) = due else { return };
        self.store.mark_refreshed(job_id);
        for side in self.panels_to_refresh(&meta) {
            let browse = self.browse.clone();
            self.spawner.spawn(Box::pin(async move { refresh_panel(&browse, side, None).await }));
        }
    }

    /// The flow that started the job tells where it was going; the job may already have finished.
    pub fn register_job(&self, job_id: &str, meta: JobMeta) {
        self.store.set_meta(job_id, meta);
        self.refresh_if_finished(job_id);
    }

    pub fn on_state(&self, snapshot: JobSnapshot) {
        let id = snapshot.id.clone();
        self.store.apply_state(snapshot);
        self.refresh_if_finished(&id);
    }

    pub fn on_progress(&self, event: ProgressEvent) {
        self.store.apply_progress(event, self.clock.now_ms());
    }

    /// Loads the jobs the backend already holds (the events still arrive when this fails).
    pub async fn seed(&self) {
        if let Ok(jobs) = self.api.transfer_list().await {
            jobs.into_iter().for_each(|snapshot| self.on_state(snapshot));
        }
    }
}

impl JobEventConsumer for QueueEvents {
    fn consume(&mut self, events: Vec<JobEvent>) {
        for event in events {
            match event {
                JobEvent::State(snapshot) => self.on_state(snapshot),
                JobEvent::Progress(progress) => self.on_progress(progress),
            }
        }
    }
}

#[cfg(test)]
#[path = "queue_events_tests.rs"]
mod tests;
