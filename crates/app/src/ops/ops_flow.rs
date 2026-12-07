//! The operation flows: select the targets, show the right dialog, call the backend, refresh the panels
//! (`ops_flow.ts`). Dialog state lives in `OpsStore`, panel state in `BrowseStore`; both are cheap-clone
//! handles, so `OpsFlow` is too, and a flow can run on any executor.
//!
//! Public API for the phase 4b views and the keyboard (`OpsActions` calls the `start_*` ones):
//! - copy and move: `start_transfer(mode, side)` (F5, F6), `start_transfer_of(operation, mode)` (a drop),
//!   then the plan dialog's `confirm_plan`, the conflict dialog's `resolve_conflict` / `resolve_all_conflicts`;
//!   a confirmed plan becomes a background job (no busy dialog) and the queue refreshes the panels;
//! - `start_delete` / `confirm_delete`, `start_new_folder`, `start_rename` / `submit_name`;
//! - `start_pattern` / `pattern_preview` / `apply_pattern`;
//! - `cancel_dialog` (Esc, the Cancel button; does nothing while a busy dialog shows).
//!
//! Every `start_*` is ignored while a dialog is open. Errors become a `Dialog::Result` titled "Error".

use std::sync::Arc;

use s3_commander_core::transfer_plan::{ConflictPolicy, ItemFailure, Mode, Resolutions, TransferRequest};

use super::ops_api::OpsApi;
use super::ops_store::{Dialog, NameKind, OpsStore};
use super::panel_refresh::refresh_panel;
use super::pattern_dialog::{PatternPreview, pattern_preview};
use crate::browse::browse_state::PatternMode;
use crate::browse::browse_store::BrowseStore;
use crate::browse::ops_targets::{Operation, cursor_target, panel_location, resolve_operation, select_targets};
use crate::browse::types::Side;
use crate::queue::queue_api::QueueApi;
use crate::queue::queue_events::QueueEvents;
use crate::queue::queue_store::JobMeta;

#[derive(Clone)]
pub struct OpsFlow {
    pub(super) browse: BrowseStore,
    pub(super) store: OpsStore,
    pub(super) api: Arc<dyn OpsApi>,
    queue_api: Arc<dyn QueueApi>,
    events: QueueEvents,
    /// True while the viewer or a presign dialog is up (they have their own stores, `store` does not see them).
    overlay: Option<Arc<dyn Fn() -> bool + Send + Sync>>,
}

impl OpsFlow {
    pub fn new(browse: BrowseStore, store: OpsStore, api: Arc<dyn OpsApi>, queue_api: Arc<dyn QueueApi>, events: QueueEvents) -> Self {
        Self { browse, store, api, queue_api, events, overlay: None }
    }

    pub fn with_overlay(mut self, overlay: Arc<dyn Fn() -> bool + Send + Sync>) -> Self {
        self.overlay = Some(overlay);
        self
    }

    pub(super) fn overlay_open(&self) -> bool {
        self.overlay.as_ref().is_some_and(|overlay| overlay())
    }

    pub fn store(&self) -> &OpsStore {
        &self.store
    }

    fn show(&self, dialog: Option<Dialog>) {
        self.store.set_dialog(dialog);
    }

    fn show_error(&self, message: impl Into<String>) {
        self.show(Some(Dialog::error(message)));
    }

    fn profile_id(&self) -> Option<String> {
        self.browse.read(|state| state.profile_id.clone())
    }

    /// A report with failures becomes a result dialog; a clean one closes the dialog.
    fn show_report(&self, title: &str, failed: Vec<ItemFailure>, summary: &str) {
        if failed.is_empty() {
            self.show(None);
        } else {
            self.show(Some(Dialog::Result { title: title.into(), lines: vec![summary.into()], failed }));
        }
    }

    /// Delete, rename and New folder show a busy dialog without Cancel; transfers have none (the queue cancels them).
    pub fn cancel_dialog(&self) {
        if !self.store.is_busy() {
            self.show(None);
        }
    }

    // ---- copy and move

    pub async fn start_transfer(&self, mode: Mode, side: Side) {
        if self.store.is_open() {
            return;
        }
        match self.browse.read(|state| resolve_operation(state, side)) {
            Err(message) => self.show_error(message),
            Ok(operation) => self.plan_transfer(operation, mode).await,
        }
    }

    /// Entry point for drag and drop: the same plan, conflict, busy and result dialogs as F5 and F6.
    pub async fn start_transfer_of(&self, operation: Operation, mode: Mode) {
        if self.store.is_open() {
            return;
        }
        self.plan_transfer(operation, mode).await;
    }

    async fn plan_transfer(&self, operation: Operation, mode: Mode) {
        let Operation { side, dest_side, source, dest, items } = operation;
        let request = TransferRequest { source, dest, items, mode };
        self.show(Some(Dialog::Busy { label: "Planning...".into() }));
        let epoch = self.store.epoch();
        let answer = self.api.transfer_preview(self.profile_id(), request.clone()).await;
        if self.store.epoch() != epoch {
            return; // locked meanwhile: nobody waits for this answer
        }
        match answer {
            Ok(summary) => self.show(Some(Dialog::Plan { side, dest_side, request, summary })),
            Err(message) => self.show_error(message),
        }
    }

    /// Queue the transfer as a background job: the dialogs close at once and the queue shows progress.
    async fn start_job(&self, side: Side, request: TransferRequest, resolutions: Resolutions) {
        self.show(None);
        self.browse.update(|state| state.clear_marks(side));
        let meta = JobMeta { source: request.source.clone(), dest: request.dest.clone(), mode: request.mode };
        match self.queue_api.transfer_start(self.profile_id(), request, resolutions).await {
            Ok(job_id) => self.events.register_job(&job_id, meta),
            Err(message) => self.show_error(message),
        }
    }

    pub async fn confirm_plan(&self) {
        let ready = self.store.update_dialog(|dialog| match dialog {
            Some(Dialog::Plan { side, dest_side, request, summary }) if summary.conflict_count > 0 => {
                (Some(Dialog::Conflicts { side, dest_side, request, summary, index: 0, per_item: Default::default() }), None)
            }
            Some(Dialog::Plan { side, request, .. }) => (None, Some((side, request))),
            other => (other, None),
        });
        if let Some((side, request)) = ready {
            self.start_job(side, request, Resolutions::default()).await;
        }
    }

    /// Decide the conflict on screen; run once the last one is decided.
    pub async fn resolve_conflict(&self, policy: ConflictPolicy) {
        let ready = self.store.update_dialog(|dialog| match dialog {
            Some(Dialog::Conflicts { side, dest_side, request, summary, index, mut per_item }) => {
                let Some(conflict) = summary.conflicts.get(index) else { return (None, None) };
                per_item.insert(conflict.dest.clone(), policy);
                if index + 1 < summary.conflicts.len() {
                    (Some(Dialog::Conflicts { side, dest_side, request, summary, index: index + 1, per_item }), None)
                } else {
                    (None, Some((side, request, Resolutions { per_item, default: None })))
                }
            }
            other => (other, None),
        });
        if let Some((side, request, resolutions)) = ready {
            self.start_job(side, request, resolutions).await;
        }
    }

    /// "Overwrite all" / "Skip all" / "Keep both all": the policy becomes the default for what is left.
    pub async fn resolve_all_conflicts(&self, policy: ConflictPolicy) {
        let ready = self.store.update_dialog(|dialog| match dialog {
            Some(Dialog::Conflicts { side, request, per_item, .. }) => (None, Some((side, request, Resolutions { per_item, default: Some(policy) }))),
            other => (other, None),
        });
        if let Some((side, request, resolutions)) = ready {
            self.start_job(side, request, resolutions).await;
        }
    }

    // ---- delete

    pub fn start_delete(&self, side: Side) {
        if self.store.is_open() {
            return;
        }
        let (items, location) = self.browse.read(|state| (select_targets(state.panel(side)), panel_location(state.panel(side))));
        match location {
            Some(location) if !items.is_empty() => {
                let permanent = matches!(location, s3_commander_core::transfer_plan::Location::Bucket { .. });
                self.show(Some(Dialog::Delete { side, location, items, permanent }));
            }
            _ => self.show_error(if items.is_empty() { "Nothing selected" } else { "Choose a source first" }),
        }
    }

    pub async fn confirm_delete(&self) {
        let taken = self.store.update_dialog(|dialog| match dialog {
            Some(Dialog::Delete { side, location, items, permanent }) => {
                (Some(Dialog::Busy { label: if permanent { "Deleting..." } else { "Moving to Trash..." }.into() }), Some((side, location, items)))
            }
            other => (other, None),
        });
        let Some((side, location, items)) = taken else { return };
        let epoch = self.store.epoch();
        let answer = self.api.items_delete(self.profile_id(), location, items).await;
        if self.store.epoch() != epoch {
            return; // locked meanwhile
        }
        let outcome = match answer {
            Ok(report) if !report.failed.is_empty() => Some(Dialog::Result {
                title: "Delete finished with errors".into(),
                lines: vec![format!("{} deleted, {} failed", report.deleted, report.failed.len())],
                failed: report.failed,
            }),
            Ok(_) => None,
            Err(message) => Some(Dialog::error(message)),
        };
        self.browse.update(|state| state.clear_marks(side));
        refresh_panel(&self.browse, side, None).await;
        self.show(outcome);
    }

    // ---- new folder and rename

    pub fn start_new_folder(&self, side: Side) {
        if self.store.is_open() {
            return;
        }
        match self.browse.read(|state| panel_location(state.panel(side))) {
            Some(location) => self.show(Some(Dialog::Name { kind: NameKind::NewFolder, side, location, item: None, initial: String::new(), error: String::new() })),
            None => self.show_error("Choose a source first"),
        }
    }

    pub fn start_rename(&self, side: Side) {
        if self.store.is_open() {
            return;
        }
        let (item, location) = self.browse.read(|state| (cursor_target(state.panel(side)), panel_location(state.panel(side))));
        match (item, location) {
            (Some(item), Some(location)) => {
                let initial = item.name.clone();
                self.show(Some(Dialog::Name { kind: NameKind::Rename, side, location, item: Some(item), initial, error: String::new() }));
            }
            (item, _) => self.show_error(if item.is_some() { "Choose a source first" } else { "Nothing selected" }),
        }
    }

    pub async fn submit_name(&self, name: &str) {
        let trimmed = name.trim().to_string();
        let taken = self.store.update_dialog(|dialog| match dialog {
            Some(Dialog::Name { kind, side, location, item, .. }) => {
                let unchanged = kind == NameKind::Rename && item.as_ref().is_some_and(|item| item.name == trimmed);
                if trimmed.is_empty() || unchanged {
                    let error = if trimmed.is_empty() { "Enter a name" } else { "Enter a different name" };
                    return (Some(Dialog::Name { kind, side, location, item, initial: name.to_string(), error: error.into() }), None);
                }
                let label = if kind == NameKind::Rename { "Renaming..." } else { "Creating folder..." };
                (Some(Dialog::Busy { label: label.into() }), Some((kind, side, location, item)))
            }
            other => (other, None),
        });
        let Some((kind, side, location, item)) = taken else { return };
        let (profile_id, epoch) = (self.profile_id(), self.store.epoch());
        let done = match (kind, item.clone()) {
            (NameKind::Rename, Some(target)) => self.api.item_rename(profile_id, location.clone(), target, trimmed.clone()).await.map(|report| report.failed),
            _ => self.api.folder_create(profile_id, location.clone(), trimmed.clone()).await.map(|()| Vec::new()),
        };
        if self.store.epoch() != epoch {
            return; // locked meanwhile
        }
        match done {
            Err(message) => {
                self.show(Some(Dialog::Name { kind, side, location, item, initial: trimmed, error: message }));
                return;
            }
            Ok(failed) => self.show_report("Rename finished with errors", failed, "Some items could not be renamed"),
        }
        refresh_panel(&self.browse, side, Some(&trimmed)).await;
    }

    // ---- select by pattern

    /// Opens the pattern dialog (the `+` and `-` keys and the context menu).
    pub fn start_pattern(&self, side: Side, mode: PatternMode) {
        if !self.store.is_open() {
            self.show(Some(Dialog::SelectPattern { side, mode }));
        }
    }

    /// The live "N of M match" for the open pattern dialog.
    pub fn pattern_preview(&self, pattern: &str) -> Option<PatternPreview> {
        let Some(Dialog::SelectPattern { side, .. }) = self.store.dialog() else { return None };
        Some(self.browse.read(|state| pattern_preview(state.panel(side), pattern)))
    }

    /// Marks (or unmarks) the matches and closes the dialog; false, and nothing changes, when none match.
    pub fn apply_pattern(&self, pattern: &str) -> bool {
        let Some(Dialog::SelectPattern { side, mode }) = self.store.dialog() else { return false };
        if !self.pattern_preview(pattern).is_some_and(PatternPreview::can_apply) {
            return false;
        }
        self.browse.update(|state| state.apply_pattern(side, pattern, mode));
        self.cancel_dialog();
        true
    }
}

#[cfg(test)]
#[path = "ops_flow_tests.rs"]
mod tests;
