//! Remember the last folder of each panel and open it again at the next launch. Saving watches the
//! state and writes (debounced) what is settled: a panel that is loading, empty or without a source
//! keeps its earlier remembered value. Restoring runs in two stages because a server location needs
//! the bucket list of the profile: local panels at start, server panels when the buckets arrive.
//! This file holds the pure parts; `BrowseStore` runs the plans through the loader.

use super::browse_state::BrowseState;
use super::location_memory::{LocationMemory, PendingWrite, MAX_PATH_CHARS, MAX_PROFILES, Memory, PanelKind, SAVE_DELAY_MS, ServerLocation};
use super::panel_state::PanelState;
use super::types::{PanelSource, Side};

/// The remembered state after taking over what the panels show now.
pub fn snapshot_locations(state: &BrowseState, before: &Memory) -> Memory {
    let mut next = Memory { active: state.active, ..before.clone() };
    for side in Side::BOTH {
        let panel = state.panel(side);
        let Some(source) = &panel.source else { continue };
        let kind = if source.is_bucket() { PanelKind::Server } else { PanelKind::Local };
        if side == Side::Left { next.kinds.left = Some(kind) } else { next.kinds.right = Some(kind) }
        if !is_settled(panel) || panel.path.encode_utf16().count() > MAX_PATH_CHARS {
            continue;
        }
        match (source, &state.profile_id) {
            (PanelSource::Local, _) if !panel.path.is_empty() => next.local.set(side, panel.path.clone()),
            (PanelSource::Bucket(bucket), Some(profile_id)) => {
                let mut sides = next.servers.iter().position(|(id, _)| id == profile_id).map(|at| next.servers.remove(at).1).unwrap_or_default();
                sides.set(side, ServerLocation { bucket: bucket.clone(), prefix: panel.path.clone() });
                next.servers.push((profile_id.clone(), sides)); // re-inserted last: the oldest profiles are the ones dropped at the cap
            }
            _ => {}
        }
    }
    let excess = next.servers.len().saturating_sub(MAX_PROFILES);
    next.servers.drain(..excess);
    next
}

fn is_settled(panel: &PanelState) -> bool {
    panel.source.is_some() && !panel.loading
}

/// Watches the state after every change and saves the remembered locations a moment after navigation settles.
pub struct LocationSaver {
    memory: LocationMemory,
    last_key: String,
    due_at: Option<u64>,
    stopped: bool,
}

fn location_key(state: &BrowseState) -> String {
    let mut parts = vec![format!("{:?}", state.active), format!("{:?}", state.profile_id)];
    for side in Side::BOTH {
        let panel = state.panel(side);
        parts.push(format!("{:?}|{}|{}", panel.source, panel.path, panel.loading));
    }
    parts.join("\u{0}")
}

impl LocationSaver {
    pub fn new(memory: LocationMemory, state: &BrowseState) -> Self {
        Self { last_key: location_key(state), memory, due_at: None, stopped: false }
    }

    pub fn memory(&mut self) -> &mut LocationMemory {
        &mut self.memory
    }

    /// Call after every state change; a change of what is shown restarts the wait.
    pub fn observe(&mut self, state: &BrowseState, now_ms: u64) {
        let key = location_key(state);
        if self.stopped || key == self.last_key {
            return;
        }
        self.last_key = key;
        self.due_at = Some(now_ms + SAVE_DELAY_MS);
    }

    /// Saves when the wait is over; true when it did.
    pub fn poll(&mut self, state: &BrowseState, now_ms: u64) -> bool {
        let due = !self.stopped && self.due_at.is_some_and(|due| now_ms >= due);
        self.poll_writes(state, now_ms).into_iter().for_each(PendingWrite::run);
        due
    }

    /// Stop watching: a pending save is written now.
    pub fn stop(&mut self, state: &BrowseState) {
        self.stop_writes(state).into_iter().for_each(PendingWrite::run);
    }

    /// `poll` that hands the writes back (the delayed locations and any delayed recents) so the caller runs them outside its lock.
    pub fn poll_writes(&mut self, state: &BrowseState, now_ms: u64) -> Vec<PendingWrite> {
        let mut writes = Vec::new();
        if !self.stopped && self.due_at.is_some_and(|due| now_ms >= due) {
            self.due_at = None;
            writes.extend(self.save(state, now_ms));
        }
        writes.extend(self.memory.poll_write(now_ms));
        writes
    }

    /// `stop` that hands the writes back; also takes any other pending write of the memory.
    pub fn stop_writes(&mut self, state: &BrowseState) -> Vec<PendingWrite> {
        let mut writes = Vec::new();
        if !self.stopped && self.due_at.take().is_some() {
            writes.extend(self.save(state, 0));
        }
        self.stopped = true;
        writes.extend(self.memory.take_write());
        writes
    }

    fn save(&mut self, state: &BrowseState, now_ms: u64) -> Option<PendingWrite> {
        self.memory.update(|before| snapshot_locations(state, &before), now_ms);
        self.memory.take_write()
    }
}

/// Local panels to open at start: the remembered folder; first run (nothing remembered) opens home
/// on the left and leaves the right empty. A path of "" means the default start (home).
#[derive(Debug, Clone, PartialEq)]
pub struct LocalRestore {
    pub active: Side,
    pub panels: Vec<(Side, String)>,
}

pub fn plan_local_restore(saved: &Memory, state: &BrowseState) -> LocalRestore {
    let panels = Side::BOTH
        .into_iter()
        .filter(|&side| {
            let kind = saved.kinds.get(side);
            state.panel(side).source.is_none() && (kind == Some(&PanelKind::Local) || (kind.is_none() && side == Side::Left))
        })
        .map(|side| (side, saved.local.get(side).cloned().unwrap_or_default()))
        .collect();
    LocalRestore { active: saved.active, panels }
}

/// Server panels of `profile_id`, once its bucket list is known. A remembered bucket that is gone is
/// replaced by the default start.
pub fn plan_server_restore(saved: &Memory, profile_id: &str, buckets: &[String], state: &BrowseState) -> Vec<(Side, PanelSource, String)> {
    let mut plan = Vec::new();
    for side in Side::BOTH {
        if state.panel(side).source.is_some() {
            continue;
        }
        let kind = saved.kinds.get(side).copied();
        let location = saved.server_of(profile_id).and_then(|sides| sides.get(side));
        match location {
            Some(location) if kind == Some(PanelKind::Server) && buckets.contains(&location.bucket) => {
                plan.push((side, PanelSource::Bucket(location.bucket.clone()), location.prefix.clone()));
            }
            _ if side == Side::Right && kind != Some(PanelKind::Local) && !buckets.is_empty() => plan.push((side, PanelSource::Bucket(buckets[0].clone()), String::new())),
            _ if side == Side::Left && kind == Some(PanelKind::Server) => plan.push((side, PanelSource::Local, String::new())),
            _ => {}
        }
    }
    plan
}

#[cfg(test)]
#[path = "last_location_tests.rs"]
mod tests;
