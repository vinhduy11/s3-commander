//! Dialog state of the file operations (`ops_store.ts`). Kept apart from the panel store: it is small,
//! transient and never holds secrets. At most one dialog is open at a time. The phase 4b dialog view
//! renders `OpsState::dialog`; the presign dialogs (phase 5) add their variants here.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use s3_commander_core::transfer_plan::{ConflictPolicy, ItemFailure, Location, PlanSummary, TopItem, TransferRequest};

use super::observable::{ChangeListener, Observable};
use crate::browse::browse_state::PatternMode;
use crate::browse::types::Side;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameKind {
    NewFolder,
    Rename,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Dialog {
    /// Confirm a delete; `permanent` on a server panel (the objects cannot be restored), Trash locally.
    Delete { side: Side, location: Location, items: Vec<TopItem>, permanent: bool },
    /// New folder or Rename: the name field with its (error) text; the dialog stays open on an error.
    Name { kind: NameKind, side: Side, location: Location, item: Option<TopItem>, initial: String, error: String },
    /// The dry-run result, to confirm.
    Plan { side: Side, dest_side: Side, request: TransferRequest, summary: PlanSummary },
    /// One conflict at a time: `index` into `summary.conflicts`, `per_item` the decisions so far.
    Conflicts { side: Side, dest_side: Side, request: TransferRequest, summary: PlanSummary, index: usize, per_item: HashMap<String, ConflictPolicy> },
    /// "Select by pattern" / "Deselect by pattern".
    SelectPattern { side: Side, mode: PatternMode },
    /// Working, no Cancel (delete, rename, new folder, planning).
    Busy { label: String },
    /// An error or the failures of an operation; OK closes it.
    Result { title: String, lines: Vec<String>, failed: Vec<ItemFailure> },
}

impl Dialog {
    /// The error dialog: title "Error", one line.
    pub fn error(message: impl Into<String>) -> Dialog {
        Dialog::Result { title: "Error".into(), lines: vec![message.into()], failed: Vec::new() }
    }
}

/// What the dialog view observes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OpsState {
    pub dialog: Option<Dialog>,
}

/// Cheap-clone handle: `read`/`snapshot` to draw, `set_listener` to be told of a change.
#[derive(Clone, Default)]
pub struct OpsStore(Observable<OpsState>, Arc<AtomicU64>);

impl OpsStore {
    pub fn read<R>(&self, f: impl FnOnce(&OpsState) -> R) -> R {
        self.0.read(f)
    }

    pub fn snapshot(&self) -> OpsState {
        self.0.snapshot()
    }

    pub fn dialog(&self) -> Option<Dialog> {
        self.read(|state| state.dialog.clone())
    }

    pub fn is_open(&self) -> bool {
        self.read(|state| state.dialog.is_some())
    }

    pub fn is_busy(&self) -> bool {
        self.read(|state| matches!(state.dialog, Some(Dialog::Busy { .. })))
    }

    pub fn set_dialog(&self, dialog: Option<Dialog>) {
        self.0.update(|state| state.dialog = dialog);
    }

    /// Looks at the dialog and replaces it in one step under one lock: `f` gets the current dialog and
    /// returns the next one plus a result. A flow that takes the dialog this way cannot run twice on a
    /// double activation, because the second caller sees the already replaced dialog.
    pub fn update_dialog<R>(&self, f: impl FnOnce(Option<Dialog>) -> (Option<Dialog>, R)) -> R {
        self.0.update(|state| {
            let (next, result) = f(state.dialog.take());
            state.dialog = next;
            result
        })
    }

    /// Counts the locks: a flow remembers it before it awaits the backend and drops its result when the
    /// epoch moved (the screen it was answering to is gone).
    pub fn epoch(&self) -> u64 {
        self.1.load(Ordering::SeqCst)
    }

    pub fn bump_epoch(&self) {
        self.1.fetch_add(1, Ordering::SeqCst);
    }

    pub fn set_listener(&self, listener: ChangeListener) {
        self.0.set_listener(listener);
    }

    pub fn version(&self) -> u64 {
        self.0.version()
    }
}
