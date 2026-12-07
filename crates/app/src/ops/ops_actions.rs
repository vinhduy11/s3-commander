//! The real `BrowserActions` (replaces `NotYetAvailable` for F2, F5, F6, F7, F8 and the `+` / `-` pattern
//! dialog): the browser decides WHEN an operation runs and on which panel, this starts the flow. The flows
//! that wait for the backend (copy and move plan a preview first) run on the `Spawner`, so a key press
//! returns at once; the outcome shows in `OpsStore` (the dialog) and the queue. F3 and F4 (and Enter on a
//! file, which the browser maps to View) start the `ViewerFlow`, F9 the `PresignFlow` (phase 5a). Nothing here
//! is a toast: errors are a result dialog.

use std::sync::Arc;

use s3_commander_core::transfer_plan::Mode;

use super::ops_flow::OpsFlow;
use super::presign_flow::PresignFlow;
use super::spawner::Spawner;
use crate::browser::browser_ops::{BrowserActions, BrowserOp, NotYetAvailable};
use crate::browse::types::Side;
use crate::viewer::viewer_flow::ViewerFlow;
use crate::viewer::viewer_store::ViewerMode;

pub struct OpsActions {
    flow: OpsFlow,
    /// `None` until `with_flows`: F3, F4 and F9 then answer `NotYetAvailable` (a wiring without those backends).
    viewer: Option<ViewerFlow>,
    presign: Option<PresignFlow>,
    spawner: Arc<dyn Spawner>,
}

impl OpsActions {
    pub fn new(flow: OpsFlow, spawner: Arc<dyn Spawner>) -> Self {
        Self { flow, viewer: None, presign: None, spawner }
    }

    /// Wires F3, F4, Enter on a file and F9 to the viewer and presign flows.
    pub fn with_flows(mut self, viewer: ViewerFlow, presign: PresignFlow) -> Self {
        self.viewer = Some(viewer);
        self.presign = Some(presign);
        self
    }

    fn view(&self, mode: ViewerMode, side: Side) -> String {
        let Some(viewer) = self.viewer.clone() else { return NotYetAvailable.run(if mode == ViewerMode::View { BrowserOp::View } else { BrowserOp::Edit }, side) };
        self.spawner.spawn(Box::pin(async move { viewer.start(mode, side).await }));
        String::new()
    }

    fn plan(&self, mode: Mode, side: Side) {
        let flow = self.flow.clone();
        self.spawner.spawn(Box::pin(async move { flow.start_transfer(mode, side).await }));
    }
}

impl BrowserActions for OpsActions {
    fn run(&self, op: BrowserOp, side: Side) -> String {
        match op {
            BrowserOp::Rename => self.flow.start_rename(side),
            BrowserOp::Copy => self.plan(Mode::Copy, side),
            BrowserOp::Move => self.plan(Mode::Move, side),
            BrowserOp::NewFolder => self.flow.start_new_folder(side),
            BrowserOp::Delete => self.flow.start_delete(side),
            BrowserOp::SelectPattern(mode) => self.flow.start_pattern(side, mode),
            BrowserOp::View => return self.view(ViewerMode::View, side),
            BrowserOp::Edit => return self.view(ViewerMode::Edit, side),
            BrowserOp::Presign => match &self.presign {
                Some(presign) => presign.start(side),
                None => return NotYetAvailable.run(op, side),
            },
        }
        String::new()
    }
}

#[cfg(test)]
#[path = "ops_actions_tests.rs"]
mod tests;
