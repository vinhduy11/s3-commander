//! State of the open viewer or editor (`viewer_store.ts`). One at a time. Holds the file's text while it is
//! open and nothing after it closes. On Lock only unsaved edits stay (`ViewerStore::on_lock`).
//!
//! The phase 5b view reads `ViewerStore::read` / `session` and draws; every change goes through `ViewerFlow`.

use std::collections::HashMap;

use s3_commander_core::text_s3::ObjectHeaders;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use super::csv::Delimiter;
use super::text_kind::{FileKind, LineEnding};
use crate::browse::types::Side;
use crate::ops::observable::{ChangeListener, Observable};

#[derive(Debug, Clone, PartialEq)]
pub enum ViewerSource {
    Local { path: String },
    Bucket { bucket: String, key: String, etag: String, content_type: Option<String>, metadata: HashMap<String, String>, headers: ObjectHeaders },
}

/// The nested question shown over the viewer, if any.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewerGuard {
    /// Unsaved changes: Save, Discard or Cancel.
    Close,
    /// The file or object changed since it was opened: Overwrite, Save as copy or Cancel.
    Conflict,
    /// Saving JSON that does not parse: Save anyway or Cancel.
    InvalidJson,
    /// Server "Save as copy": asks for the new name.
    CopyName,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewerMode {
    View,
    Edit,
}

/// CSV and TSV files show as plain text or as a table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewerView {
    Text,
    Table,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ViewerSession {
    pub side: Side,
    pub profile_id: Option<String>,
    pub name: String,
    pub kind: FileKind,
    pub mode: ViewerMode,
    pub source: ViewerSource,
    /// Local files: size and modified time at open or last save, checked again before the next save.
    pub stamp: String,
    pub bom: bool,
    pub line_ending: LineEnding,
    /// The text as last read or saved; the file is changed while `text` differs.
    pub saved_text: String,
    pub text: String,
    pub view: ViewerView,
    pub delimiter: Delimiter,
    pub header_row: bool,
    pub wrap: bool,
    pub saving: bool,
    pub guard: Option<ViewerGuard>,
    /// Save was started from the close question: close once it succeeds.
    pub close_after_save: bool,
    pub error: String,
}

impl ViewerSession {
    pub fn is_dirty(&self) -> bool {
        self.text != self.saved_text
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ViewerState {
    pub session: Option<ViewerSession>,
}

/// Cheap-clone handle: `read` / `session` to draw, `set_listener` to be told of a change.
#[derive(Clone, Default)]
pub struct ViewerStore(Observable<ViewerState>, Arc<AtomicU64>, Arc<AtomicU64>);

impl ViewerStore {
    pub fn read<R>(&self, f: impl FnOnce(&ViewerState) -> R) -> R {
        self.0.read(f)
    }

    /// A copy of the open session (it holds the whole text: prefer `read` when drawing).
    pub fn session(&self) -> Option<ViewerSession> {
        self.read(|state| state.session.clone())
    }

    pub fn is_open(&self) -> bool {
        self.read(|state| state.session.is_some())
    }

    pub fn set_session(&self, session: Option<ViewerSession>) {
        self.2.fetch_add(1, Ordering::SeqCst);
        self.0.update(|state| state.session = session);
    }

    /// Changes the open session under one lock; does nothing (and tells nobody) when none is open.
    pub fn patch<R>(&self, f: impl FnOnce(&mut ViewerSession) -> R) -> Option<R> {
        if !self.is_open() {
            return None;
        }
        self.0.update(|state| state.session.as_mut().map(f))
    }

    /// Lock: a session with unsaved edits stays in memory and reopens after unlock (its text is not shown
    /// while locked: the lock screen renders nothing from the browser); a clean one is dropped. A question that
    /// was open is reset; a save in flight keeps `saving` and its answer still lands on this session.
    pub fn keep_unsaved_for_lock(&self) {
        self.0.update(|state| {
            // `saving` stays: a save in flight still writes, a second one must not start next to it.
            state.session = state.session.take().filter(ViewerSession::is_dirty).map(|session| ViewerSession {
                guard: None,
                close_after_save: false,
                error: String::new(),
                ..session
            });
        });
    }

    /// The Lock: `keep_unsaved_for_lock` and any open still waiting for the backend is dropped when it answers.
    pub fn on_lock(&self) {
        self.1.fetch_add(1, Ordering::SeqCst);
        self.keep_unsaved_for_lock();
    }

    /// Counts the sessions opened or closed: a save remembers it before it awaits the backend and drops its
    /// answer when it moved (the session it belonged to is gone, a Lock keeps the same session).
    pub fn generation(&self) -> u64 {
        self.2.load(Ordering::SeqCst)
    }

    /// Counts the locks (see `on_lock`); a flow remembers it before it awaits the backend.
    pub fn epoch(&self) -> u64 {
        self.1.load(Ordering::SeqCst)
    }

    pub fn set_listener(&self, listener: ChangeListener) {
        self.0.set_listener(listener);
    }

    pub fn version(&self) -> u64 {
        self.0.version()
    }
}

#[cfg(test)]
#[path = "viewer_store_tests.rs"]
mod tests;
