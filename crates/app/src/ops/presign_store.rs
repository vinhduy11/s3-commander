//! Dialog state of the presigned URL flow (the `presign-options`, `presign-confirm` and `presign-result` kinds
//! of `ops_store.ts`). Kept in its own store, apart from `OpsStore`, so the phase 4 dialog view keeps its
//! exhaustive match; the busy and error dialogs of this flow still use `OpsStore` (`Dialog::Busy`,
//! `Dialog::Result`). At most one of the two stores shows a dialog at a time (the flow checks both).
//!
//! The result holds live signed URLs: they exist only here, `Debug` never prints them, and `close` drops them.

use std::fmt;

use s3_commander_core::presign::{PresignOutcome, PresignTarget};

use super::observable::{ChangeListener, Observable};

#[derive(Clone, PartialEq)]
pub enum PresignDialog {
    /// Expiry and (for one file) the download file name; `has_folder`: the selection holds a folder.
    Options { bucket: String, items: Vec<PresignTarget>, has_folder: bool },
    /// A folder selection counted: confirm before presigning `count` objects (`capped`: only the first `cap`).
    Confirm { bucket: String, items: Vec<PresignTarget>, expires_secs: u64, download_filename: Option<String>, count: usize, cap: usize, capped: bool },
    /// The URLs (or per-item errors); `total` is the object count before the cap.
    Result { items: Vec<PresignOutcome>, total: usize, capped: bool },
}

impl fmt::Debug for PresignDialog {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PresignDialog::Options { bucket, items, has_folder } => f.debug_struct("Options").field("bucket", bucket).field("items", items).field("has_folder", has_folder).finish(),
            PresignDialog::Confirm { bucket, items, expires_secs, download_filename, count, cap, capped } => f
                .debug_struct("Confirm")
                .field("bucket", bucket)
                .field("items", items)
                .field("expires_secs", expires_secs)
                .field("download_filename", download_filename)
                .field("count", count)
                .field("cap", cap)
                .field("capped", capped)
                .finish(),
            PresignDialog::Result { items, total, capped } => f.debug_struct("Result").field("urls", &format_args!("{} hidden", items.len())).field("total", total).field("capped", capped).finish(),
        }
    }
}

/// Cheap-clone handle: `dialog` / `read` to draw, `set_listener` to be told of a change.
#[derive(Clone, Default)]
pub struct PresignStore(Observable<Option<PresignDialog>>);

impl PresignStore {
    pub fn dialog(&self) -> Option<PresignDialog> {
        self.0.snapshot()
    }

    pub fn read<R>(&self, f: impl FnOnce(&Option<PresignDialog>) -> R) -> R {
        self.0.read(f)
    }

    pub fn is_open(&self) -> bool {
        self.0.read(Option::is_some)
    }

    pub fn set(&self, dialog: Option<PresignDialog>) {
        self.0.update(|current| *current = dialog);
    }

    /// Looks at the dialog and replaces it in one step under one lock (like `OpsStore::update_dialog`), so a
    /// double activation of Generate runs the flow once.
    pub fn update<R>(&self, f: impl FnOnce(Option<PresignDialog>) -> (Option<PresignDialog>, R)) -> R {
        self.0.update(|current| {
            let (next, result) = f(current.take());
            *current = next;
            result
        })
    }

    /// Cancel, Close, Esc and Lock: nothing stays, the URLs are gone.
    pub fn close(&self) {
        if self.is_open() {
            self.set(None);
        }
    }

    pub fn set_listener(&self, listener: ChangeListener) {
        self.0.set_listener(listener);
    }

    pub fn version(&self) -> u64 {
        self.0.version()
    }
}
