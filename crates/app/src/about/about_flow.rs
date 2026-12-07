//! Opening and closing the About dialog and its two actions. The dialog
//! is open while `AboutStore` holds the facts. Opened by the toolbar button and by the native app menu (the
//! 5b shell calls `open` for both, also on the lock screen). Cheap to clone.

use std::sync::Arc;

use s3_commander_core::about::AboutInfo;

use super::about_api::AboutApi;
use super::about_logic::about_text;
use crate::ops::clipboard::Clipboard;
use crate::ops::observable::{ChangeListener, Observable};
use crate::ops::toast::ToastStore;

#[derive(Clone, Default)]
pub struct AboutStore(Observable<Option<AboutInfo>>);

impl AboutStore {
    pub fn info(&self) -> Option<AboutInfo> {
        self.0.snapshot()
    }

    pub fn is_open(&self) -> bool {
        self.0.read(Option::is_some)
    }

    pub fn set_listener(&self, listener: ChangeListener) {
        self.0.set_listener(listener);
    }

    pub fn version(&self) -> u64 {
        self.0.version()
    }
}

#[derive(Clone)]
pub struct AboutFlow {
    store: AboutStore,
    api: Arc<dyn AboutApi>,
    clipboard: Arc<dyn Clipboard>,
    toast: ToastStore,
}

impl AboutFlow {
    pub fn new(store: AboutStore, api: Arc<dyn AboutApi>, clipboard: Arc<dyn Clipboard>, toast: ToastStore) -> Self {
        Self { store, api, clipboard, toast }
    }

    pub fn store(&self) -> &AboutStore {
        &self.store
    }

    /// Loads the facts and opens the dialog; a failure is a toast.
    pub async fn open(&self) {
        match self.api.about_info().await {
            Ok(info) => self.store.0.update(|current| *current = Some(info)),
            Err(message) => self.toast.show(&message, false),
        }
    }

    pub fn close(&self) {
        self.store.0.update(|current| *current = None);
    }

    /// "Open Configuration Folder": a failure is a toast.
    pub async fn open_config_dir(&self) {
        if let Err(message) = self.api.open_config_dir().await {
            self.toast.show(&message, false);
        }
    }

    /// The copy button: the facts as text for a bug report.
    pub fn copy_details(&self) {
        let Some(info) = self.store.info() else { return };
        let copied = self.clipboard.copy_text(&about_text(&info));
        self.toast.show(if copied { "Copied the details" } else { "Could not copy" }, copied);
    }
}

#[cfg(test)]
#[path = "about_flow_tests.rs"]
mod tests;
