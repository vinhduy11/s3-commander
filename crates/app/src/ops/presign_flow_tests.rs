//! `presign_flow.test.tsx`, the parts that are flow logic (the dialog texts and buttons are the phase 5b views).
//! Left: local `/home/me`; right: bucket `alpha`, `in/` with a.txt (row 1), b.txt (row 2) and the folder d
//! (row 3); profile `p1`.

use std::sync::Arc;

use s3_commander_core::presign::{PresignOutcome, PresignPreview, PresignReport, PresignTarget};

use super::PresignFlow;
use super::SAVE_FILE_NAME;
use crate::browse::fake_api::{Rig, rig};
use crate::browse::panel_state::PanelState;
use crate::browse::types::{PanelEntry, PanelSource, Side};
use crate::ops::clipboard::fake::FakeClipboard;
use crate::ops::ops_store::{Dialog, OpsStore};
use crate::ops::presign_api::fake::FakePresignApi;
use crate::ops::presign_store::{PresignDialog, PresignStore};
use crate::ops::save_chooser::fake::FakeChooser;
use crate::ops::toast::ToastStore;

const R: Side = Side::Right;
const SECRET: &str = "X-Amz-Signature=abc";

struct Setup {
    rig: Rig,
    api: Arc<FakePresignApi>,
    chooser: Arc<FakeChooser>,
    clipboard: Arc<FakeClipboard>,
    ops: OpsStore,
    store: PresignStore,
    toast: ToastStore,
    flow: PresignFlow,
}

fn file(name: &str) -> PanelEntry {
    PanelEntry::file(name, 1, Some(1))
}

fn setup() -> Setup {
    let rig = rig();
    rig.store.update(|state| {
        state.profile_id = Some("p1".into());
        state.set_active(R);
        state.left = PanelState { source: Some(PanelSource::Local), path: "/home/me".into(), entries: vec![file("l.txt")], cursor: 1, ..PanelState::empty() };
        state.right = PanelState {
            source: Some(PanelSource::Bucket("alpha".into())),
            path: "in/".into(),
            entries: vec![file("a.txt"), file("b.txt"), PanelEntry::dir("d")],
            cursor: 1,
            ..PanelState::empty()
        };
    });
    let api = FakePresignApi::new();
    let chooser = FakeChooser::new();
    let clipboard = Arc::new(FakeClipboard::default());
    let ops = OpsStore::default();
    let store = PresignStore::default();
    let toast = ToastStore::new(rig.clock.clone());
    let flow = PresignFlow::new(rig.store.clone(), ops.clone(), store.clone(), api.clone(), chooser.clone(), clipboard.clone(), toast.clone());
    Setup { rig, api, chooser, clipboard, ops, store, toast, flow }
}

fn cursor(s: &Setup, row: i64) {
    s.rig.store.update(|state| state.set_cursor(R, row));
}

fn outcome(name: &str) -> PresignOutcome {
    PresignOutcome { key: format!("in/{name}"), name: name.into(), url: Some(format!("https://s3.example.test/alpha/in/{name}?{SECRET}")), expires_at: Some(1_800_000_000), error: None }
}

fn report(names: &[&str]) -> PresignReport {
    PresignReport { items: names.iter().map(|name| outcome(name)).collect(), total: names.len(), capped: false }
}

fn target(key: &str, is_dir: bool) -> PresignTarget {
    PresignTarget { key: key.into(), is_dir }
}

fn result_lines(s: &Setup) -> Vec<String> {
    match s.ops.dialog() {
        Some(Dialog::Result { title, lines, .. }) => {
            assert_eq!(title, "Presigned URL");
            lines
        }
        other => panic!("expected a result dialog, got {other:?}"),
    }
}

fn toast(s: &Setup) -> Option<(String, bool)> {
    s.toast.current().map(|toast| (toast.message, toast.ok))
}

// ---- starting

#[tokio::test]
async fn opens_the_options_dialog_for_the_cursor_file_of_a_server_panel() {
    let s = setup();
    s.flow.start(R);
    assert_eq!(s.store.dialog(), Some(PresignDialog::Options { bucket: "alpha".into(), items: vec![target("in/a.txt", false)], has_folder: false }));
    assert!(s.ops.dialog().is_none());
}

#[tokio::test]
async fn refuses_a_local_panel_an_empty_selection_and_an_open_dialog() {
    let s = setup();
    s.flow.start(Side::Left);
    assert_eq!(result_lines(&s), vec!["Presigned URLs are available on a server panel only.".to_string()]);
    s.ops.set_dialog(None);
    cursor(&s, 0);
    s.flow.start(R);
    assert_eq!(result_lines(&s), vec!["Nothing selected".to_string()]);
    s.ops.set_dialog(Some(Dialog::Busy { label: "x".into() }));
    cursor(&s, 1);
    s.flow.start(R);
    assert_eq!(s.ops.dialog(), Some(Dialog::Busy { label: "x".into() }));
    assert!(s.store.dialog().is_none());
}

#[tokio::test]
async fn does_not_open_over_its_own_dialog() {
    let s = setup();
    s.flow.start(R);
    s.rig.store.update(|state| state.toggle_mark(R, "b.txt"));
    s.flow.start(R);
    assert_eq!(s.store.dialog(), Some(PresignDialog::Options { bucket: "alpha".into(), items: vec![target("in/a.txt", false)], has_folder: false }));
}

// ---- options

#[tokio::test]
async fn generates_for_a_file_straight_away_and_shows_the_result() {
    let s = setup();
    s.api.urls.answer(|_| Ok(report(&["a.txt"])));
    s.flow.start(R);
    s.flow.submit_options(3600, "").await;
    assert_eq!(s.api.urls.calls(), vec![("p1".to_string(), "alpha".to_string(), vec![target("in/a.txt", false)], 3600, None)]);
    assert!(s.api.preview.calls().is_empty());
    assert!(matches!(s.store.dialog(), Some(PresignDialog::Result { total: 1, capped: false, .. })));
    assert!(s.ops.dialog().is_none(), "the busy dialog is gone");
}

#[tokio::test]
async fn sends_the_trimmed_download_file_name_or_none() {
    let s = setup();
    s.api.urls.answer(|_| Ok(report(&["a.txt"])));
    s.flow.start(R);
    s.flow.submit_options(900, "  report.txt ").await;
    assert_eq!(s.api.urls.calls()[0].4, Some("report.txt".to_string()));
    s.store.close();
    s.flow.start(R);
    s.flow.submit_options(900, "   ").await;
    assert_eq!(s.api.urls.calls()[1].4, None);
}

#[tokio::test]
async fn a_second_generate_while_the_first_runs_does_nothing() {
    let s = setup();
    let answer = s.api.urls.defer();
    s.flow.start(R);
    let flow = s.flow.clone();
    let first = tokio::spawn(async move { flow.submit_options(3600, "").await });
    tokio::task::yield_now().await;
    assert_eq!(s.ops.dialog(), Some(Dialog::Busy { label: "Generating URLs...".into() }));
    s.flow.submit_options(3600, "").await;
    answer.send(Ok(report(&["a.txt"]))).unwrap();
    first.await.unwrap();
    assert_eq!(s.api.urls.calls().len(), 1);
}

#[tokio::test]
async fn submit_does_nothing_without_the_options_dialog() {
    let s = setup();
    s.flow.submit_options(3600, "").await;
    s.flow.confirm().await;
    assert!(s.api.urls.calls().is_empty() && s.api.preview.calls().is_empty());
}

#[tokio::test]
async fn a_backend_error_is_shown_as_an_error_dialog_without_any_url() {
    let s = setup();
    s.api.urls.answer(|_| Err("expiry cannot be more than 7 days".into()));
    s.flow.start(R);
    s.flow.submit_options(999_999_999, "").await;
    assert_eq!(result_lines(&s), vec!["expiry cannot be more than 7 days".to_string()]);
    assert!(s.store.dialog().is_none());
}

// ---- folder expansion

#[tokio::test]
async fn counts_the_objects_first_and_asks_to_confirm_before_presigning() {
    let s = setup();
    cursor(&s, 3);
    s.api.preview.answer(|_| Ok(PresignPreview { object_count: 42, cap: 1000, capped: false }));
    s.api.urls.answer(|_| Ok(report(&["d/x", "d/y"])));
    s.flow.start(R);
    s.flow.submit_options(3600, "").await;
    assert_eq!(s.api.preview.calls(), vec![("p1".to_string(), "alpha".to_string(), vec![target("in/d/", true)])]);
    assert!(s.api.urls.calls().is_empty());
    assert_eq!(
        s.store.dialog(),
        Some(PresignDialog::Confirm { bucket: "alpha".into(), items: vec![target("in/d/", true)], expires_secs: 3600, download_filename: None, count: 42, cap: 1000, capped: false })
    );
    s.flow.confirm().await;
    assert_eq!(s.api.urls.calls(), vec![("p1".to_string(), "alpha".to_string(), vec![target("in/d/", true)], 3600, None)]);
    assert!(matches!(s.store.dialog(), Some(PresignDialog::Result { .. })));
}

#[tokio::test]
async fn a_capped_selection_is_flagged_and_cancelling_runs_nothing() {
    let s = setup();
    cursor(&s, 3);
    s.api.preview.answer(|_| Ok(PresignPreview { object_count: 5000, cap: 1000, capped: true }));
    s.flow.start(R);
    s.flow.submit_options(3600, "").await;
    assert!(matches!(s.store.dialog(), Some(PresignDialog::Confirm { count: 5000, cap: 1000, capped: true, .. })));
    s.flow.close();
    assert!(s.store.dialog().is_none());
    assert!(s.api.urls.calls().is_empty());
}

#[tokio::test]
async fn an_empty_folder_reports_that_there_is_nothing_to_presign() {
    let s = setup();
    cursor(&s, 3);
    s.api.preview.answer(|_| Ok(PresignPreview { object_count: 0, cap: 1000, capped: false }));
    s.flow.start(R);
    s.flow.submit_options(3600, "").await;
    assert_eq!(result_lines(&s), vec!["No objects under the selection.".to_string()]);
    assert!(s.store.dialog().is_none());
}

#[tokio::test]
async fn a_preview_error_is_shown() {
    let s = setup();
    cursor(&s, 3);
    s.api.preview.answer(|_| Err("access denied".into()));
    s.flow.start(R);
    s.flow.submit_options(3600, "").await;
    assert_eq!(result_lines(&s), vec!["access denied".to_string()]);
}

#[tokio::test]
async fn marked_items_are_presigned_together() {
    let s = setup();
    s.rig.store.update(|state| {
        state.toggle_mark(R, "a.txt");
        state.toggle_mark(R, "b.txt");
    });
    s.api.urls.answer(|_| Ok(report(&["a.txt", "b.txt"])));
    s.flow.start(R);
    s.flow.submit_options(3600, "").await; // the view passes "" unless `is_single_file`
    let call = &s.api.urls.calls()[0];
    assert_eq!(call.2, vec![target("in/a.txt", false), target("in/b.txt", false)]);
    assert_eq!(call.4, None);
}

// ---- result

async fn open_result(s: &Setup, names: &[&str]) {
    let report = report(names);
    s.api.urls.answer(move |_| Ok(PresignReport { items: report.items.clone(), total: report.total, capped: report.capped }));
    s.flow.start(R);
    s.flow.submit_options(3600, "").await;
}

#[tokio::test]
async fn copy_copies_that_text_and_toasts_copied() {
    let s = setup();
    open_result(&s, &["a.txt", "b.txt"]).await;
    s.flow.copy_presigned("https://x/b", "Copied");
    assert_eq!(s.clipboard.copied(), vec!["https://x/b".to_string()]);
    assert_eq!(toast(&s), Some(("Copied".into(), true)));
}

#[tokio::test]
async fn a_failed_copy_shows_a_failure_toast() {
    let s = setup();
    s.clipboard.refuse();
    s.flow.copy_presigned("x", "Copied");
    assert_eq!(toast(&s), Some(("Copy failed: select the URL and press Ctrl or Cmd+C".into(), false)));
}

#[tokio::test]
async fn save_as_text_file_picks_a_path_and_writes_one_url_per_line() {
    let s = setup();
    s.chooser.choose.answer(|_| Ok(Some("/home/me/urls.txt".into())));
    open_result(&s, &["a.txt", "b.txt"]).await;
    s.flow.save_urls().await;
    assert_eq!(s.chooser.choose.calls(), vec![SAVE_FILE_NAME.to_string()]);
    assert_eq!(
        s.api.write.calls(),
        vec![(
            "/home/me/urls.txt".to_string(),
            format!("https://s3.example.test/alpha/in/a.txt?{SECRET}\nhttps://s3.example.test/alpha/in/b.txt?{SECRET}\n"),
            false
        )]
    );
    assert_eq!(toast(&s), Some(("Saved the URL list".into(), true)));
}

#[tokio::test]
async fn cancelling_the_save_dialog_writes_nothing_and_a_write_error_is_a_failure_toast() {
    let s = setup();
    open_result(&s, &["a.txt", "b.txt"]).await;
    s.flow.save_urls().await; // the scripted dialog cancels
    assert!(s.api.write.calls().is_empty());
    assert_eq!(toast(&s), None);
    s.chooser.choose.answer(|_| Ok(Some("/home/me/urls.txt".into())));
    s.api.write.answer(|_| Err("permission denied".into()));
    s.flow.save_urls().await;
    assert_eq!(toast(&s), Some(("Save failed: permission denied".into(), false)));
}

#[tokio::test]
async fn a_save_dialog_that_fails_is_a_failure_toast() {
    let s = setup();
    open_result(&s, &["a.txt"]).await;
    s.chooser.choose.answer(|_| Err("no dialog".into()));
    s.flow.save_urls().await;
    assert_eq!(toast(&s), Some(("Save failed: no dialog".into(), false)));
}

#[tokio::test]
async fn save_urls_does_nothing_without_a_result() {
    let s = setup();
    s.flow.save_urls().await;
    assert!(s.chooser.choose.calls().is_empty());
}

#[tokio::test]
async fn closing_the_dialog_drops_the_urls_from_the_store() {
    let s = setup();
    open_result(&s, &["a.txt", "b.txt"]).await;
    assert!(format!("{:?}", s.store.dialog().map(|dialog| matches!(dialog, PresignDialog::Result { .. }))).contains("true"));
    s.flow.close();
    assert!(s.store.dialog().is_none());
    assert!(!format!("{:?}{:?}", s.store.dialog(), s.ops.dialog()).contains(SECRET));
}

#[tokio::test]
async fn debug_never_prints_a_url() {
    let s = setup();
    open_result(&s, &["a.txt"]).await;
    let printed = format!("{:?}", s.store.dialog());
    assert!(!printed.contains(SECRET) && !printed.contains("https://"), "{printed}");
    assert!(printed.contains("1 hidden"));
}

#[tokio::test]
async fn lock_drops_the_urls_and_a_generation_still_in_flight_shows_nothing() {
    let s = setup();
    open_result(&s, &["a.txt"]).await;
    s.flow.on_lock();
    assert!(s.store.dialog().is_none());

    let answer = s.api.urls.defer();
    s.flow.start(R);
    let flow = s.flow.clone();
    let generating = tokio::spawn(async move { flow.submit_options(3600, "").await });
    tokio::task::yield_now().await;
    s.flow.on_lock();
    s.ops.bump_epoch(); // what `Ops::reset` does
    s.ops.set_dialog(None);
    answer.send(Ok(report(&["a.txt"]))).unwrap();
    generating.await.unwrap();
    assert!(s.store.dialog().is_none() && s.ops.dialog().is_none());
}

#[tokio::test]
async fn urls_are_never_put_in_a_toast_or_an_error_text() {
    let s = setup();
    open_result(&s, &["a.txt", "b.txt"]).await;
    s.flow.copy_presigned("https://x/a", "Copied");
    assert!(!toast(&s).unwrap().0.contains("https://"));
}

#[tokio::test]
async fn the_urls_are_written_over_an_existing_file_only_when_the_dialog_asked_the_user() {
    let s = setup();
    s.chooser.confirms.store(true, std::sync::atomic::Ordering::SeqCst);
    s.chooser.choose.answer(|_| Ok(Some("/home/me/urls.txt".into())));
    open_result(&s, &["a.txt"]).await;
    s.flow.save_urls().await;
    assert!(s.api.write.calls()[0].2);
}

#[tokio::test]
async fn a_file_chosen_after_the_lock_is_not_written() {
    let s = setup();
    open_result(&s, &["a.txt", "b.txt"]).await;
    let dialog = s.chooser.choose.defer();
    let flow = s.flow.clone();
    let saving = tokio::spawn(async move { flow.save_urls().await });
    tokio::task::yield_now().await;
    s.flow.on_lock();
    dialog.send(Ok(Some("/home/me/urls.txt".into()))).unwrap();
    saving.await.unwrap();
    assert!(s.api.write.calls().is_empty());
    assert_eq!(toast(&s), None);
}
