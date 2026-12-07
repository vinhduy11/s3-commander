//! A drop from the OS file manager uploads through the same flow as F5 (`handleOsDrop` of `os_drop.ts`):
//! plan, conflicts, then a job in the queue. In-app drops reach the flow through
//! `OpsFlow::start_transfer_of` (see `browse::drag_drop`).

use s3_commander_core::transfer_plan::{Location, Mode};

use super::ops_flow::OpsFlow;
use crate::browse::drag_drop_logic::{HitTester, Point};
use crate::browse::ops_targets::Operation;
use crate::browse::os_drop::{OsTarget, group_by_parent, locate_os_drop, resolve_os_drop_target};

impl OpsFlow {
    /// Uploads the dropped `paths` to the panel or folder under `position` (physical pixels, as the OS
    /// reports it; `ratio` is the display scale). Returns the message to show as a toast, if any; nothing
    /// happens (and `None` comes back) while a dialog is open or when the drop is outside both panels.
    pub async fn handle_os_drop(&self, paths: Vec<String>, position: Point, ratio: f64, hit: &dyn HitTester) -> Option<String> {
        if self.store.is_open() || self.overlay_open() {
            return None;
        }
        let target = locate_os_drop(hit, position, ratio);
        let (dest_side, dest) = match self.browse.read(|state| resolve_os_drop_target(state, target.as_ref())) {
            OsTarget::Upload { dest_side, dest } => (dest_side, dest),
            OsTarget::Ignore(message) => return (!message.is_empty()).then_some(message),
        };
        let infos = match self.api.local_stat_paths(paths).await {
            Ok(infos) => infos,
            Err(message) => return Some(message),
        };
        let (parent, items) = match group_by_parent(&infos) {
            Ok(group) => group,
            Err(message) => return Some(message),
        };
        let source = Location::Local { path: parent };
        self.start_transfer_of(Operation { side: dest_side, dest_side, source, dest, items }, Mode::Copy).await;
        None
    }
}

#[cfg(test)]
#[path = "drop_flow_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "drop_flow_os_tests.rs"]
mod os_tests;
