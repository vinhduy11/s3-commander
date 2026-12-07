//! The presigned URL flow: options dialog, confirmation for a folder, result dialog (`presign_flow.ts`). The
//! URLs exist only in the open `PresignStore` dialog: never logged, never persisted. Cheap to clone, so a
//! flow can run on any executor. Same dialog rule as `OpsFlow`: nothing opens while another dialog is up.
//!
//! Public API for the phase 5b views and `OpsActions` (F9, the context menu):
//! - `start(side)` (F9): opens `PresignDialog::Options` in `PresignStore`, or an error `Dialog::Result` titled
//!   "Presigned URL" in `OpsStore`;
//! - Generate: `submit_options(expires_secs, download_filename)` (use `presign_logic::expiry_choice` for the
//!   seconds); a folder selection is counted and confirmed first (`PresignDialog::Confirm`, then `confirm`);
//! - the result: `copy_presigned(text, ok_message)` (one URL, or `join_urls` for Copy all with
//!   `copy_all_message`), `save_urls` (native save dialog, then the file);
//! - `close` (Cancel, Close, Esc) and `on_lock`.
//! The busy ("Counting objects...", "Generating URLs...") and error dialogs are `OpsStore` dialogs; the views
//! must treat `PresignStore::is_open()` like an open dialog when they decide whether a key acts.

use std::sync::Arc;

use s3_commander_core::presign::PresignTarget;

use super::clipboard::Clipboard;
use super::ops_store::{Dialog, OpsStore};
use super::presign_api::PresignApi;
use super::presign_logic::join_urls;
use super::presign_store::{PresignDialog, PresignStore};
use super::save_chooser::SavePathChooser;
use super::toast::ToastStore;
use crate::browse::browse_store::BrowseStore;
use crate::browse::ops_targets::presign_selection;
use crate::browse::types::Side;

pub const SAVE_FILE_NAME: &str = "presigned-urls.txt";
const COPY_FAILED: &str = "Copy failed: select the URL and press Ctrl or Cmd+C";

#[derive(Clone)]
pub struct PresignFlow {
    browse: BrowseStore,
    ops: OpsStore,
    store: PresignStore,
    api: Arc<dyn PresignApi>,
    chooser: Arc<dyn SavePathChooser>,
    clipboard: Arc<dyn Clipboard>,
    toast: ToastStore,
}

impl PresignFlow {
    pub fn new(
        browse: BrowseStore,
        ops: OpsStore,
        store: PresignStore,
        api: Arc<dyn PresignApi>,
        chooser: Arc<dyn SavePathChooser>,
        clipboard: Arc<dyn Clipboard>,
        toast: ToastStore,
    ) -> Self {
        Self { browse, ops, store, api, chooser, clipboard, toast }
    }

    pub fn store(&self) -> &PresignStore {
        &self.store
    }

    fn show_error(&self, message: impl Into<String>) {
        self.ops.set_dialog(Some(Dialog::Result { title: "Presigned URL".into(), lines: vec![message.into()], failed: Vec::new() }));
    }

    fn profile_id(&self) -> String {
        self.browse.read(|state| state.profile_id.clone()).unwrap_or_default()
    }

    /// F9 and "Copy presigned URL": the marked items, else the cursor item, of the server panel `side`.
    pub fn start(&self, side: Side) {
        if self.ops.is_open() || self.store.is_open() {
            return;
        }
        let panel = self.browse.read(|state| state.panel(side).clone());
        if !panel.source.as_ref().is_some_and(|source| source.is_bucket()) {
            return self.show_error("Presigned URLs are available on a server panel only.");
        }
        match presign_selection(&panel) {
            None => self.show_error("Nothing selected"),
            Some(selection) => self.store.set(Some(PresignDialog::Options { bucket: selection.bucket, items: selection.items, has_folder: selection.has_folder })),
        }
    }

    /// Options chosen: a folder selection is counted and confirmed first, files are presigned directly.
    pub async fn submit_options(&self, expires_secs: u64, download_filename: &str) {
        let options = self.store.update(|dialog| match dialog {
            Some(PresignDialog::Options { bucket, items, has_folder }) => (None, Some((bucket, items, has_folder))),
            other => (other, None),
        });
        let Some((bucket, items, has_folder)) = options else { return };
        let filename = Some(download_filename.trim()).filter(|name| !name.is_empty()).map(str::to_string);
        if !has_folder {
            return self.generate(bucket, items, expires_secs, filename).await;
        }
        self.ops.set_dialog(Some(Dialog::Busy { label: "Counting objects...".into() }));
        let epoch = self.ops.epoch();
        let answer = self.api.presign_preview(self.profile_id(), bucket.clone(), items.clone()).await;
        if self.ops.epoch() != epoch {
            return; // locked meanwhile: nobody waits for this answer
        }
        match answer {
            Ok(preview) if preview.object_count == 0 => self.show_error("No objects under the selection."),
            Ok(preview) => {
                self.ops.set_dialog(None);
                self.store.set(Some(PresignDialog::Confirm {
                    bucket,
                    items,
                    expires_secs,
                    download_filename: filename,
                    count: preview.object_count,
                    cap: preview.cap,
                    capped: preview.capped,
                }));
            }
            Err(message) => self.show_error(message),
        }
    }

    /// The folder confirmation's Generate button.
    pub async fn confirm(&self) {
        let confirmed = self.store.update(|dialog| match dialog {
            Some(PresignDialog::Confirm { bucket, items, expires_secs, download_filename, .. }) => (None, Some((bucket, items, expires_secs, download_filename))),
            other => (other, None),
        });
        if let Some((bucket, items, expires_secs, download_filename)) = confirmed {
            self.generate(bucket, items, expires_secs, download_filename).await;
        }
    }

    async fn generate(&self, bucket: String, items: Vec<PresignTarget>, expires_secs: u64, download_filename: Option<String>) {
        self.ops.set_dialog(Some(Dialog::Busy { label: "Generating URLs...".into() }));
        let epoch = self.ops.epoch();
        let answer = self.api.presign_urls(self.profile_id(), bucket, items, expires_secs, download_filename).await;
        if self.ops.epoch() != epoch {
            return; // locked meanwhile: the URLs must not appear behind the lock screen
        }
        match answer {
            Ok(report) => {
                self.ops.set_dialog(None);
                self.store.set(Some(PresignDialog::Result { items: report.items, total: report.total, capped: report.capped }));
            }
            Err(message) => self.show_error(message),
        }
    }

    /// Copy (one URL) and Copy all (`join_urls`): `ok_message` is the toast when it worked.
    pub fn copy_presigned(&self, text: &str, ok_message: &str) {
        let copied = self.clipboard.copy_text(text);
        self.toast.show(if copied { ok_message } else { COPY_FAILED }, copied);
    }

    /// "Save as text file": the native save dialog, then one URL per line.
    pub async fn save_urls(&self) {
        let Some(contents) = self.store.read(|dialog| match dialog {
            Some(PresignDialog::Result { items, .. }) => Some(join_urls(items)),
            _ => None,
        }) else {
            return;
        };
        let epoch = self.ops.epoch();
        let chosen = self.chooser.choose_save_path(SAVE_FILE_NAME.to_string()).await;
        if self.ops.epoch() != epoch {
            return; // locked while the dialog was open: the URLs must not be written
        }
        let written = match chosen {
            Ok(None) => return,
            Ok(Some(path)) => self.api.write_text_file(path, format!("{contents}\n"), self.chooser.confirms_overwrite()).await,
            Err(message) => Err(message),
        };
        match written {
            Ok(()) => self.toast.show("Saved the URL list", true),
            Err(message) => self.toast.show(&format!("Save failed: {message}"), false),
        }
    }

    /// Cancel, Close and Esc: the dialog and any URL in it are gone.
    pub fn close(&self) {
        self.store.close();
    }

    /// Lock: the URLs are dropped and a generation still in flight shows nothing when it answers.
    pub fn on_lock(&self) {
        self.ops.bump_epoch();
        self.store.close();
    }
}

#[cfg(test)]
#[path = "presign_flow_tests.rs"]
mod tests;
