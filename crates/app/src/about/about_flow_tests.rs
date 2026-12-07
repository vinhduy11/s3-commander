//! Tests ported from the former React frontend, the parts that are logic: closed until opened, the facts, the folder, copying, closing.

use std::sync::Arc;

use s3_commander_core::about::AboutInfo;

use super::*;
use crate::about::about_api::fake::FakeAboutApi;
use crate::browse::fake_api::ManualClock;
use crate::ops::clipboard::fake::FakeClipboard;

struct Setup {
    api: Arc<FakeAboutApi>,
    clipboard: Arc<FakeClipboard>,
    toast: ToastStore,
    flow: AboutFlow,
}

fn info() -> AboutInfo {
    AboutInfo { version: "1.2.3".into(), framework_version: "0.2.2".into(), platform: "macOS aarch64".into(), config_dir: "/data/app".into(), build: "release".into() }
}

fn setup() -> Setup {
    let api = FakeAboutApi::new();
    api.info.answer(|_| Ok(info()));
    let clipboard = Arc::new(FakeClipboard::default());
    let toast = ToastStore::new(Arc::new(ManualClock::default()));
    let flow = AboutFlow::new(AboutStore::default(), api.clone(), clipboard.clone(), toast.clone());
    Setup { api, clipboard, toast, flow }
}

fn toast(s: &Setup) -> Option<(String, bool)> {
    s.toast.current().map(|toast| (toast.message, toast.ok))
}

#[tokio::test]
async fn it_is_closed_until_opened_and_then_holds_the_facts() {
    let s = setup();
    assert!(!s.flow.store().is_open());
    s.flow.open().await;
    assert_eq!(s.flow.store().info(), Some(info()));
}

#[tokio::test]
async fn it_closes() {
    let s = setup();
    s.flow.open().await;
    s.flow.close();
    assert!(!s.flow.store().is_open());
}

#[tokio::test]
async fn a_failure_to_load_the_facts_is_a_failure_toast_and_opens_nothing() {
    let s = setup();
    s.api.info.answer(|_| Err("no data folder".into()));
    s.flow.open().await;
    assert!(!s.flow.store().is_open());
    assert_eq!(toast(&s), Some(("no data folder".into(), false)));
}

#[tokio::test]
async fn it_opens_the_configuration_folder_and_shows_a_failure_as_a_toast() {
    let s = setup();
    s.flow.open_config_dir().await;
    assert_eq!(s.api.open.calls().len(), 1);
    assert_eq!(toast(&s), None);
    s.api.open.answer(|_| Err("no file manager".into()));
    s.flow.open_config_dir().await;
    assert_eq!(toast(&s), Some(("no file manager".into(), false)));
}

#[tokio::test]
async fn it_copies_the_details() {
    let s = setup();
    s.flow.open().await;
    s.flow.copy_details();
    assert_eq!(s.clipboard.copied(), vec![about_text(&info())]);
    assert_eq!(toast(&s), Some(("Copied the details".into(), true)));
}

#[tokio::test]
async fn a_refused_copy_says_so_as_a_failure() {
    let s = setup();
    s.flow.open().await;
    s.clipboard.refuse();
    s.flow.copy_details();
    assert_eq!(toast(&s), Some(("Could not copy".into(), false)));
}

#[tokio::test]
async fn copy_does_nothing_while_the_dialog_is_closed() {
    let s = setup();
    s.flow.copy_details();
    assert!(s.clipboard.copied().is_empty());
}
