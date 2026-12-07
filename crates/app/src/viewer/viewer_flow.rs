//! The viewer flows: open a file (F3 View, F4 Edit, Enter, the context menu), edit state, the unsaved-changes
//! guard and the saves with their conflict handling (`viewer_flow.ts`). Cheap to clone, so a flow can run on
//! any executor. Same dialog rule as `OpsFlow`: nothing opens while another dialog or a viewer is up.
//!
//! Public API for the phase 5b views and `OpsActions` (F3, F4, Enter):
//! - `start(mode, side)`: open the cursor file of a panel (a busy dialog, then the session; a refusal is a
//!   `Dialog::Result` titled "Cannot open" in `OpsStore`);
//! - editing: `set_text`, `switch_to_edit`, `set_view`, `set_delimiter`, `set_header_row`, `set_wrap`;
//! - closing: `request_close` (Esc, the close button; asks first when dirty), `discard_and_close`, `dismiss_guard`
//!   (Cancel of any nested question), `close`;
//! - saving: `save` (Cmd/Ctrl+S, Save, Save in the close question; invalid JSON asks first),
//!   `confirm_invalid_json_save`, `overwrite_save`, `start_save_as_copy`, `submit_copy_name` (server);
//! - `on_lock` when the vault locks.
//! The view reads `ViewerStore` (the session: text, dirty, `guard`, `error`, `saving`).

use std::sync::Arc;

use s3_commander_core::text_doc::SaveOutcome;

use super::csv::{Delimiter, detect_delimiter};
use super::json_tools::validate_json;
use super::text_kind::{FileKind, MAX_VIEW_BYTES, copy_name, file_kind, line_ending_of};
use super::viewer_api::{S3TextSaveArgs, ViewerApi};
use super::viewer_store::{ViewerGuard, ViewerMode, ViewerSession, ViewerSource, ViewerStore, ViewerView};
use crate::browse::browse_store::BrowseStore;
use crate::browse::local_path::{base_name, dir_name, join_local};
use crate::browse::navigation::{child_path, format_size};
use crate::browse::ops_targets::{cursor_target, panel_location};
use crate::browse::types::{PanelSource, Side};
use crate::ops::ops_store::{Dialog, OpsStore};
use crate::ops::save_chooser::SavePathChooser;
use crate::ops::toast::ToastStore;

#[derive(Clone)]
pub struct ViewerFlow {
    browse: BrowseStore,
    ops: OpsStore,
    store: ViewerStore,
    api: Arc<dyn ViewerApi>,
    chooser: Arc<dyn SavePathChooser>,
    toast: ToastStore,
}

/// Where a file lives, as far as refreshing the panels is concerned.
enum Dir {
    Local(String),
    Bucket { bucket: String, prefix: String },
}

fn dir_of(source: &ViewerSource) -> Dir {
    match source {
        ViewerSource::Local { path } => Dir::Local(dir_name(path)),
        ViewerSource::Bucket { bucket, key, .. } => Dir::Bucket { bucket: bucket.clone(), prefix: key[..key.rfind('/').map_or(0, |slash| slash + 1)].to_string() },
    }
}

fn too_large(size: u64) -> String {
    format!(
        "This file is {}; the viewer opens files up to {} MiB. Download it to a Local panel with F5 to open it elsewhere.",
        format_size(size),
        MAX_VIEW_BYTES / (1024 * 1024)
    )
}

impl ViewerFlow {
    pub fn new(browse: BrowseStore, ops: OpsStore, store: ViewerStore, api: Arc<dyn ViewerApi>, chooser: Arc<dyn SavePathChooser>, toast: ToastStore) -> Self {
        Self { browse, ops, store, api, chooser, toast }
    }

    pub fn store(&self) -> &ViewerStore {
        &self.store
    }

    fn refuse(&self, message: impl Into<String>) {
        self.ops.set_dialog(Some(Dialog::Result { title: "Cannot open".into(), lines: vec![message.into()], failed: Vec::new() }));
    }

    // ---- opening

    /// F3 (view) and F4 (edit): the file under the cursor of `side`.
    pub async fn start(&self, mode: ViewerMode, side: Side) {
        if self.ops.is_open() || self.store.is_open() {
            return;
        }
        let (panel, profile_id) = self.browse.read(|state| (state.panel(side).clone(), state.profile_id.clone()));
        let Some(target) = cursor_target(&panel).filter(|target| !target.is_dir) else { return self.refuse("Select a file to open.") };
        if let Some(entry) = panel.entries.iter().find(|entry| entry.name == target.name).filter(|entry| entry.size > MAX_VIEW_BYTES) {
            return self.refuse(too_large(entry.size));
        }
        let (Some(source), Some(_)) = (panel.source.clone(), panel_location(&panel)) else { return self.refuse("Choose a source first.") };
        if source.is_bucket() && profile_id.is_none() {
            return self.refuse("Choose a server profile first.");
        }
        // Claim the dialog slot in one step: a second F3 while the first still waits sees the busy dialog.
        let claimed = self.ops.update_dialog(|dialog| match dialog {
            None => (Some(Dialog::Busy { label: "Opening...".into() }), true),
            open => (open, false),
        });
        if !claimed {
            return;
        }
        let (epoch, lock_epoch) = (self.ops.epoch(), self.store.epoch());
        let opened = match &source {
            PanelSource::Local => {
                let path = child_path(&source, &panel.path, &target.name);
                self.api.local_text_open(path.clone()).await.map(|open| (open.text, open.bom, open.stamp, ViewerSource::Local { path }))
            }
            PanelSource::Bucket(bucket) => {
                let key = format!("{}{}", panel.path, target.name);
                self.api.s3_text_open(profile_id.clone().unwrap_or_default(), bucket.clone(), key.clone()).await.map(|open| {
                    let source = ViewerSource::Bucket { bucket: bucket.clone(), key, etag: open.etag, content_type: open.content_type, metadata: open.metadata, headers: open.headers };
                    (open.text, open.bom, String::new(), source)
                })
            }
        };
        if self.ops.epoch() != epoch || self.store.epoch() != lock_epoch {
            return; // locked meanwhile: nobody waits for this answer
        }
        match opened {
            Err(message) => self.refuse(message),
            Ok((text, bom, stamp, source)) => {
                let kind = file_kind(&target.name);
                let delimiter = if kind == FileKind::Csv { detect_delimiter(&text, &target.name) } else { Delimiter::Comma };
                self.store.set_session(Some(ViewerSession {
                    side,
                    profile_id, // the one the file was opened with, not whatever is selected by now
                    name: target.name,
                    kind,
                    mode,
                    source,
                    stamp,
                    bom,
                    line_ending: line_ending_of(&text),
                    saved_text: text.clone(),
                    text,
                    view: ViewerView::Text,
                    delimiter,
                    header_row: true,
                    wrap: false,
                    saving: false,
                    guard: None,
                    close_after_save: false,
                    error: String::new(),
                }));
                self.ops.set_dialog(None);
            }
        }
    }

    // ---- editing state

    pub fn set_text(&self, text: &str) {
        self.store.patch(|session| {
            session.text = text.to_string();
            session.error.clear();
        });
    }

    pub fn switch_to_edit(&self) {
        self.store.patch(|session| session.mode = ViewerMode::Edit);
    }

    pub fn set_view(&self, view: ViewerView) {
        self.store.patch(|session| session.view = view);
    }

    pub fn set_delimiter(&self, delimiter: Delimiter) {
        self.store.patch(|session| session.delimiter = delimiter);
    }

    pub fn set_header_row(&self, header_row: bool) {
        self.store.patch(|session| session.header_row = header_row);
    }

    pub fn set_wrap(&self, wrap: bool) {
        self.store.patch(|session| session.wrap = wrap);
    }

    // ---- closing

    pub fn close(&self) {
        self.store.set_session(None);
    }

    /// Esc and the close button: closes at once, or asks first when there are unsaved changes.
    pub fn request_close(&self) {
        let dirty = self.store.read(|state| match &state.session {
            Some(session) if !session.saving => Some(session.is_dirty()),
            _ => None,
        });
        match dirty {
            Some(true) => drop(self.store.patch(|session| session.guard = Some(ViewerGuard::Close))),
            Some(false) => self.close(),
            None => {}
        }
    }

    pub fn discard_and_close(&self) {
        self.close();
    }

    /// Cancel of any nested question.
    pub fn dismiss_guard(&self) {
        self.store.patch(|session| {
            session.guard = None;
            session.close_after_save = false;
            session.error.clear();
        });
    }

    /// Lock: unsaved edits stay (see `ViewerStore::keep_unsaved_for_lock`), a clean viewer is dropped, and an
    /// open that has not answered yet opens nothing.
    pub fn on_lock(&self) {
        self.store.on_lock();
    }

    // ---- saving

    /// Save (Cmd/Ctrl+S, the Save button, Save in the close question). Invalid JSON asks first.
    pub async fn save(&self) {
        let Some(current) = self.store.session() else { return };
        if current.mode != ViewerMode::Edit || current.saving || !current.is_dirty() {
            return;
        }
        if current.guard == Some(ViewerGuard::Close) {
            self.store.patch(|session| session.close_after_save = true);
        }
        if current.kind == FileKind::Json && validate_json(&current.text).is_err() {
            self.store.patch(|session| session.guard = Some(ViewerGuard::InvalidJson));
            return;
        }
        self.perform_save(true).await;
    }

    pub async fn confirm_invalid_json_save(&self) {
        self.perform_save(true).await;
    }

    pub async fn overwrite_save(&self) {
        self.perform_save(false).await;
    }

    /// Takes the session for a save: `saving` is set in the same step that checks it, so two presses write once.
    fn begin_save(&self, change: impl FnOnce(&mut ViewerSession)) -> Option<ViewerSession> {
        let free = self.store.read(|state| state.session.as_ref().is_some_and(|session| !session.saving));
        if !free {
            return None;
        }
        self.store.patch(|session| {
            session.saving = true;
            change(session);
        });
        self.store.session()
    }

    /// `check`: refuse when the file or object changed since it was opened.
    async fn perform_save(&self, check: bool) {
        let Some(current) = self.begin_save(|session| {
            session.guard = None;
            session.error.clear();
        }) else {
            return;
        };
        let text = current.text.clone();
        let generation = self.store.generation();
        let outcome = match &current.source {
            ViewerSource::Local { path } => self.api.local_text_save(path.clone(), text.clone(), current.bom, check.then(|| current.stamp.clone())).await,
            ViewerSource::Bucket { bucket, key, etag, content_type, metadata, headers } => {
                self.api
                    .s3_text_save(S3TextSaveArgs {
                        profile_id: current.profile_id.clone().unwrap_or_default(),
                        bucket: bucket.clone(),
                        key: key.clone(),
                        text: text.clone(),
                        bom: current.bom,
                        content_type: content_type.clone(),
                        metadata: metadata.clone(),
                        headers: headers.clone(),
                        expected_etag: check.then(|| etag.clone()),
                        create_only: false,
                    })
                    .await
            }
        };
        if self.store.generation() != generation {
            return; // the session this save belonged to is gone
        }
        match outcome {
            Ok(SaveOutcome::Changed) => drop(self.store.patch(|session| {
                session.saving = false;
                session.guard = Some(ViewerGuard::Conflict);
            })),
            Ok(SaveOutcome::Saved { stamp }) => self.mark_saved(&current, text, stamp, current.source.clone(), "Saved", None).await,
            Err(message) => drop(self.store.patch(|session| {
                session.saving = false;
                session.error = message;
                session.close_after_save = false;
            })),
        }
    }

    /// The text is on disk or on the server now: it becomes the saved text, the panels refresh.
    async fn mark_saved(&self, before: &ViewerSession, text: String, stamp: String, source: ViewerSource, message: &str, name: Option<String>) {
        let closing = self.store.read(|state| state.session.as_ref().is_some_and(|session| session.close_after_save));
        self.store.patch(|session| {
            session.saving = false;
            session.guard = None;
            session.error.clear();
            session.close_after_save = false;
            session.saved_text = text;
            if let Some(name) = name {
                session.name = name;
            }
            match &source {
                ViewerSource::Bucket { bucket, key, content_type, metadata, headers, .. } => {
                    session.source = ViewerSource::Bucket { bucket: bucket.clone(), key: key.clone(), etag: stamp, content_type: content_type.clone(), metadata: metadata.clone(), headers: headers.clone() };
                    session.stamp.clear();
                }
                local => {
                    session.source = local.clone();
                    session.stamp = stamp;
                }
            }
        });
        self.toast.show(message, true);
        if closing {
            self.close();
        }
        self.refresh_around(&[dir_of(&before.source), dir_of(&source)]).await;
    }

    /// Reload every panel that shows the folder the file was in or went to.
    async fn refresh_around(&self, dirs: &[Dir]) {
        let sides: Vec<(Side, String)> = self.browse.read(|state| {
            Side::BOTH
                .into_iter()
                .filter(|side| {
                    let panel = state.panel(*side);
                    dirs.iter().any(|dir| match (dir, &panel.source) {
                        (Dir::Local(path), Some(PanelSource::Local)) => panel.path == *path,
                        (Dir::Bucket { bucket, prefix }, Some(PanelSource::Bucket(shown))) => shown == bucket && panel.path == *prefix,
                        _ => false,
                    })
                })
                .map(|side| (side, state.panel(side).path.clone()))
                .collect()
        });
        for (side, path) in sides {
            self.browse.open_path(side, &path, None).await;
        }
    }

    /// From the conflict question: a new local file (native save dialog) or, on a server, a new name.
    pub async fn start_save_as_copy(&self) {
        let Some(current) = self.store.session() else { return };
        if current.saving {
            return;
        }
        let ViewerSource::Local { path: original } = &current.source else {
            self.store.patch(|session| {
                session.guard = Some(ViewerGuard::CopyName);
                session.error.clear();
            });
            return;
        };
        let Dir::Local(folder) = dir_of(&current.source) else { return };
        let generation = self.store.generation();
        let chosen = match self.chooser.choose_save_path(join_local(&folder, &copy_name(&current.name))).await {
            Ok(Some(path)) => path,
            Ok(None) => return,
            Err(message) => {
                let _ = self.store.patch(|session| session.error = message);
                return;
            }
        };
        if self.store.generation() != generation {
            return; // closed or replaced while the dialog was open
        }
        if chosen == *original {
            // the original is saved through Save or Overwrite, which run the changed-on-disk check
            self.store.patch(|session| session.error = "That is the file being edited: choose another name.".into());
            return;
        }
        let Some(current) = self.begin_save(|session| session.error.clear()) else { return };
        let text = current.text.clone();
        // an existing file is replaced only when the dialog itself asked the user
        let outcome = self.api.local_text_save_copy(chosen.clone(), text.clone(), current.bom, self.chooser.confirms_overwrite()).await;
        if self.store.generation() != generation {
            return;
        }
        match outcome {
            Ok(SaveOutcome::Saved { stamp }) => {
                let name = base_name(&chosen);
                self.mark_saved(&current, text, stamp, ViewerSource::Local { path: chosen }, "Saved a copy", Some(name)).await;
            }
            Ok(SaveOutcome::Changed) => drop(self.store.patch(|session| {
                session.saving = false;
                session.error = "The copy could not be saved.".into();
            })),
            Err(message) => drop(self.store.patch(|session| {
                session.saving = false;
                session.error = message;
            })),
        }
    }

    /// Server "Save as copy": a new object next to the original, refused when the name is taken.
    pub async fn submit_copy_name(&self, name: &str) {
        let Some(ViewerSource::Bucket { .. }) = self.store.read(|state| state.session.as_ref().filter(|session| !session.saving).map(|session| session.source.clone())) else { return };
        let trimmed = name.trim();
        if trimmed.is_empty() || trimmed.contains('/') {
            self.store.patch(|session| session.error = "Enter a name without '/'.".into());
            return;
        }
        let Some(current) = self.begin_save(|session| session.error.clear()) else { return };
        let ViewerSource::Bucket { bucket, key, content_type, metadata, headers, .. } = current.source.clone() else { return };
        let generation = self.store.generation();
        let new_key = format!("{}{trimmed}", &key[..key.rfind('/').map_or(0, |slash| slash + 1)]);
        let text = current.text.clone();
        let outcome = self
            .api
            .s3_text_save(S3TextSaveArgs {
                profile_id: current.profile_id.clone().unwrap_or_default(),
                bucket: bucket.clone(),
                key: new_key.clone(),
                text: text.clone(),
                bom: current.bom,
                content_type: content_type.clone(),
                metadata: metadata.clone(),
                headers: headers.clone(),
                expected_etag: None,
                create_only: true,
            })
            .await;
        if self.store.generation() != generation {
            return;
        }
        match outcome {
            Ok(SaveOutcome::Saved { stamp }) => {
                let copy = ViewerSource::Bucket { bucket, key: new_key, etag: String::new(), content_type, metadata, headers };
                self.mark_saved(&current, text, stamp, copy, "Saved a copy", Some(trimmed.to_string())).await;
            }
            Ok(SaveOutcome::Changed) => drop(self.store.patch(|session| {
                session.saving = false;
                session.error = "The copy could not be saved.".into();
            })),
            Err(message) => drop(self.store.patch(|session| {
                session.saving = false;
                session.error = message;
            })),
        }
    }
}

#[cfg(test)]
#[path = "viewer_flow_tests.rs"]
mod tests;
