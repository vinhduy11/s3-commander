//! `viewer_flow.test.ts` and `viewer_entry.test.tsx` (the parts that are logic: what the keys and the menu call
//! is in `ops::ops_actions_tests`), on a browse store with a fake listing api, a scripted viewer backend and a
//! scripted save dialog. Left: local `/home/me` with notes.txt (row 1), data.json (row 2), sub (row 3); right:
//! bucket `alpha`, `in/` with t.csv (row 1) and sub (row 2); profile `p1`.

use std::collections::HashMap;
use std::sync::Arc;

use s3_commander_core::text_doc::{LocalTextOpen, SaveOutcome};
use s3_commander_core::text_s3::{ObjectHeaders, S3TextOpen};

use crate::viewer::csv::Delimiter;
use crate::viewer::text_kind::{FileKind, LineEnding};
use crate::viewer::viewer_api::S3TextSaveArgs;
use crate::viewer::viewer_api::fake::FakeViewerApi;
use crate::viewer::viewer_flow::ViewerFlow;
use crate::viewer::viewer_store::{ViewerGuard, ViewerMode, ViewerSession, ViewerSource, ViewerStore, ViewerView};
use crate::browse::fake_api::{Rig, listing, page, rig};
use crate::browse::panel_state::PanelState;
use crate::browse::types::{PanelEntry, PanelSource, Side};
use crate::ops::ops_store::{Dialog, OpsStore};
use crate::ops::save_chooser::fake::FakeChooser;
use crate::ops::toast::ToastStore;

const L: Side = Side::Left;
const R: Side = Side::Right;

struct Setup {
    rig: Rig,
    api: Arc<FakeViewerApi>,
    chooser: Arc<FakeChooser>,
    ops: OpsStore,
    store: ViewerStore,
    toast: ToastStore,
    flow: ViewerFlow,
}

fn file(name: &str, size: u64) -> PanelEntry {
    PanelEntry::file(name, size, Some(1))
}

fn setup() -> Setup {
    let rig = rig();
    rig.store.update(|state| {
        state.profile_id = Some("p1".into());
        state.set_active(L);
        state.left = PanelState {
            source: Some(PanelSource::Local),
            path: "/home/me".into(),
            entries: vec![file("notes.txt", 10), file("data.json", 10), PanelEntry::dir("sub")],
            cursor: 1,
            ..PanelState::empty()
        };
        state.right = PanelState {
            source: Some(PanelSource::Bucket("alpha".into())),
            path: "in/".into(),
            entries: vec![file("t.csv", 10), PanelEntry::dir("sub")],
            cursor: 1,
            ..PanelState::empty()
        };
    });
    // a save refreshes the panels it touched: both listings answer with the same rows
    rig.api.local.answer(|_| Ok(listing("/home/me", vec![file("notes.txt", 10)])));
    rig.api.bucket.answer(|_| Ok(page(vec![file("t.csv", 10)], None)));
    let api = FakeViewerApi::new();
    let chooser = FakeChooser::new();
    let ops = OpsStore::default();
    let store = ViewerStore::default();
    let toast = ToastStore::new(rig.clock.clone());
    let flow = ViewerFlow::new(rig.store.clone(), ops.clone(), store.clone(), api.clone(), chooser.clone(), toast.clone());
    Setup { rig, api, chooser, ops, store, toast, flow }
}

fn local_open(text: &str, bom: bool) -> LocalTextOpen {
    LocalTextOpen { text: text.into(), bom, size: text.len() as u64, stamp: "10:1".into() }
}

fn s3_open(text: &str) -> S3TextOpen {
    S3TextOpen {
        text: text.into(),
        bom: true,
        size: text.len() as u64,
        etag: "\"e1\"".into(),
        content_type: Some("text/csv".into()),
        metadata: HashMap::from([("owner".to_string(), "team-a".to_string())]),
        headers: headers(),
    }
}

/// What the server sent besides Content-Type: it must come back on every save.
fn headers() -> ObjectHeaders {
    ObjectHeaders { cache_control: Some("max-age=60".into()), content_language: Some("en".into()), ..ObjectHeaders::default() }
}

fn saved(stamp: &str) -> SaveOutcome {
    SaveOutcome::Saved { stamp: stamp.into() }
}

fn session(s: &Setup) -> ViewerSession {
    s.store.session().expect("a viewer is open")
}

fn set_cursor(s: &Setup, side: Side, cursor: i64) {
    s.rig.store.update(|state| state.set_cursor(side, cursor));
}

fn result_lines(s: &Setup) -> Vec<String> {
    match s.ops.dialog() {
        Some(Dialog::Result { lines, .. }) => lines,
        other => panic!("expected a result dialog, got {other:?}"),
    }
}

/// Opens notes.txt (left, local) for editing with `text`.
async fn open_local_edit(s: &Setup, text: &str, bom: bool) {
    let text = text.to_string();
    s.api.local_open.answer(move |_| Ok(local_open(&text, bom)));
    s.flow.start(ViewerMode::Edit, L).await;
}

// ---- opening

#[tokio::test]
async fn f3_opens_the_cursor_file_read_only_the_local_path_is_panel_path_plus_name() {
    let s = setup();
    s.api.local_open.answer(|_| Ok(local_open("x", false)));
    s.flow.start(ViewerMode::View, L).await;
    assert_eq!(s.api.local_open.calls(), vec!["/home/me/notes.txt".to_string()]);
    let opened = session(&s);
    assert_eq!((opened.mode, opened.kind, opened.name.as_str(), opened.text.as_str(), opened.saved_text.as_str(), opened.side), (ViewerMode::View, FileKind::Text, "notes.txt", "x", "x", L));
    assert_eq!((opened.view, opened.header_row, opened.wrap, opened.saving, opened.guard, opened.error.as_str()), (ViewerView::Text, true, false, false, None, ""));
    assert!(s.ops.dialog().is_none(), "the Opening... dialog is gone");
}

#[tokio::test]
async fn f4_opens_it_editable_and_a_json_name_gets_the_json_flavour() {
    let s = setup();
    set_cursor(&s, L, 2);
    s.api.local_open.answer(|_| Ok(local_open("{}", false)));
    s.flow.start(ViewerMode::Edit, L).await;
    let opened = session(&s);
    assert_eq!((opened.mode, opened.kind, opened.name.as_str()), (ViewerMode::Edit, FileKind::Json, "data.json"));
}

#[tokio::test]
async fn opens_a_server_object_with_profile_bucket_and_key_and_remembers_etag_content_type_and_metadata() {
    let s = setup();
    s.api.s3_open.answer(|_| Ok(s3_open("a,b\r\n1,2\r\n")));
    s.flow.start(ViewerMode::Edit, R).await;
    assert_eq!(s.api.s3_open.calls(), vec![("p1".to_string(), "alpha".to_string(), "in/t.csv".to_string())]);
    let opened = session(&s);
    assert_eq!((opened.kind, opened.bom, opened.line_ending, opened.delimiter), (FileKind::Csv, true, LineEnding::CrLf, Delimiter::Comma));
    assert_eq!(
        opened.source,
        ViewerSource::Bucket {
            bucket: "alpha".into(),
            key: "in/t.csv".into(),
            etag: "\"e1\"".into(),
            content_type: Some("text/csv".into()),
            metadata: HashMap::from([("owner".to_string(), "team-a".to_string())]),
            headers: headers(),
        }
    );
}

#[tokio::test]
async fn detects_a_semicolon_delimiter_and_a_crlf_file() {
    let s = setup();
    s.api.s3_open.answer(|_| Ok(s3_open("a;b\r\n1;2\r\n")));
    s.flow.start(ViewerMode::View, R).await;
    let opened = session(&s);
    assert_eq!((opened.delimiter, opened.line_ending, opened.view), (Delimiter::Semicolon, LineEnding::CrLf, ViewerView::Text));
}

#[tokio::test]
async fn acts_on_the_cursor_row_even_when_others_are_marked() {
    let s = setup();
    s.rig.store.update(|state| state.toggle_mark(L, "data.json"));
    s.api.local_open.answer(|_| Ok(local_open("", false)));
    s.flow.start(ViewerMode::View, L).await;
    assert_eq!(s.api.local_open.calls(), vec!["/home/me/notes.txt".to_string()]);
}

#[tokio::test]
async fn refuses_a_folder_the_up_row_and_an_empty_panel_with_a_message_and_no_call() {
    let s = setup();
    set_cursor(&s, L, 3);
    s.flow.start(ViewerMode::View, L).await;
    assert_eq!(result_lines(&s), vec!["Select a file to open.".to_string()]);
    s.ops.set_dialog(None);
    set_cursor(&s, L, 0);
    s.flow.start(ViewerMode::Edit, L).await;
    assert!(matches!(s.ops.dialog(), Some(Dialog::Result { .. })));
    s.ops.set_dialog(None);
    s.rig.store.update(|state| state.left = PanelState { source: Some(PanelSource::Local), path: "/".into(), ..PanelState::empty() });
    s.flow.start(ViewerMode::View, L).await;
    assert!(matches!(s.ops.dialog(), Some(Dialog::Result { .. })));
    assert!(s.api.local_open.calls().is_empty());
    assert!(s.store.session().is_none());
}

#[tokio::test]
async fn refuses_a_file_above_5_mib_before_asking_the_backend_and_says_how_to_open_it_elsewhere() {
    let s = setup();
    s.rig.store.update(|state| state.left.entries[0] = file("notes.txt", 5 * 1024 * 1024 + 1));
    s.flow.start(ViewerMode::View, L).await;
    assert!(s.api.local_open.calls().is_empty());
    let Some(Dialog::Result { title, lines, .. }) = s.ops.dialog() else { panic!("a result dialog") };
    assert_eq!(title, "Cannot open");
    assert!(lines[0].contains("5 MiB") && lines[0].contains("5.0 MB"), "{}", lines[0]);
}

#[tokio::test]
async fn shows_the_backends_message_for_a_binary_or_non_utf8_file_and_opens_nothing() {
    let s = setup();
    s.api.local_open.answer(|_| Err("This is not a text file (it contains binary data).".into()));
    s.flow.start(ViewerMode::View, L).await;
    let Some(Dialog::Result { title, lines, .. }) = s.ops.dialog() else { panic!("a result dialog") };
    assert_eq!((title.as_str(), lines), ("Cannot open", vec!["This is not a text file (it contains binary data).".to_string()]));
    assert!(s.store.session().is_none());
}

#[tokio::test]
async fn does_nothing_while_another_dialog_is_open_or_a_viewer_is_already_open() {
    let s = setup();
    s.ops.set_dialog(Some(Dialog::Busy { label: "x".into() }));
    s.flow.start(ViewerMode::View, L).await;
    assert!(s.api.local_open.calls().is_empty());
    s.ops.set_dialog(None);
    s.api.local_open.answer(|_| Ok(local_open("", false)));
    s.flow.start(ViewerMode::View, L).await;
    s.flow.start(ViewerMode::View, L).await;
    assert_eq!(s.api.local_open.calls().len(), 1);
}

#[tokio::test]
async fn a_server_panel_without_a_profile_cannot_open() {
    let s = setup();
    s.rig.store.update(|state| state.profile_id = None);
    s.flow.start(ViewerMode::View, R).await;
    assert!(s.api.s3_open.calls().is_empty());
    assert!(matches!(s.ops.dialog(), Some(Dialog::Result { .. })));
}

#[tokio::test]
async fn a_panel_without_a_source_cannot_open() {
    let s = setup();
    s.rig.store.update(|state| state.left = PanelState::empty());
    s.flow.start(ViewerMode::View, L).await;
    assert!(matches!(s.ops.dialog(), Some(Dialog::Result { .. })));
    assert!(s.api.local_open.calls().is_empty());
}

#[tokio::test]
async fn shows_an_opening_dialog_while_the_backend_answers_and_a_second_press_does_nothing() {
    let s = setup();
    let answer = s.api.local_open.defer();
    let flow = s.flow.clone();
    let opening = tokio::spawn(async move { flow.start(ViewerMode::View, L).await });
    tokio::task::yield_now().await;
    assert_eq!(s.ops.dialog(), Some(Dialog::Busy { label: "Opening...".into() }));
    s.flow.start(ViewerMode::View, L).await; // F3 twice
    answer.send(Ok(local_open("x", false))).unwrap();
    opening.await.unwrap();
    assert_eq!(s.api.local_open.calls().len(), 1);
    assert!(s.store.is_open() && s.ops.dialog().is_none());
}

#[tokio::test]
async fn an_open_that_answers_after_the_lock_opens_nothing() {
    let s = setup();
    let answer = s.api.local_open.defer();
    let flow = s.flow.clone();
    let opening = tokio::spawn(async move { flow.start(ViewerMode::View, L).await });
    tokio::task::yield_now().await;
    s.flow.on_lock(); // only the viewer's own lock: no help from `Ops::reset`
    answer.send(Ok(local_open("secret", false))).unwrap();
    opening.await.unwrap();
    assert!(s.store.session().is_none(), "the file must not open behind the lock screen");
}

// ---- dirty state and the close guard

#[tokio::test]
async fn is_dirty_only_while_the_text_differs_from_the_saved_text() {
    let s = setup();
    open_local_edit(&s, "one", false).await;
    assert!(!session(&s).is_dirty());
    s.flow.set_text("two");
    assert!(session(&s).is_dirty());
    s.flow.set_text("one");
    assert!(!session(&s).is_dirty());
}

#[tokio::test]
async fn closes_at_once_when_clean() {
    let s = setup();
    open_local_edit(&s, "one", false).await;
    s.flow.request_close();
    assert!(s.store.session().is_none());
}

#[tokio::test]
async fn asks_first_when_dirty_cancel_keeps_the_text_discard_drops_it() {
    let s = setup();
    open_local_edit(&s, "one", false).await;
    s.flow.set_text("two");
    s.flow.request_close();
    let asked = session(&s);
    assert_eq!((asked.guard, asked.text.as_str()), (Some(ViewerGuard::Close), "two"));
    s.flow.dismiss_guard();
    let kept = session(&s);
    assert_eq!((kept.guard, kept.text.as_str()), (None, "two"));
    s.flow.request_close();
    s.flow.discard_and_close();
    assert!(s.store.session().is_none());
}

#[tokio::test]
async fn save_from_the_guard_saves_and_then_closes() {
    let s = setup();
    open_local_edit(&s, "one", false).await;
    s.api.local_save.answer(|_| Ok(saved("9:9")));
    s.flow.set_text("two");
    s.flow.request_close();
    s.flow.save().await;
    assert_eq!(s.api.local_save.calls(), vec![("/home/me/notes.txt".into(), "two".into(), false, Some("10:1".into()))]);
    assert!(s.store.session().is_none());
}

#[tokio::test]
async fn save_from_the_guard_keeps_the_viewer_open_when_the_save_fails() {
    let s = setup();
    open_local_edit(&s, "one", false).await;
    s.api.local_save.answer(|_| Err("permission denied".into()));
    s.flow.set_text("two");
    s.flow.request_close();
    s.flow.save().await;
    let kept = session(&s);
    assert_eq!((kept.error.as_str(), kept.text.as_str(), kept.guard, kept.close_after_save), ("permission denied", "two", None, false));
}

#[tokio::test]
async fn close_does_nothing_while_a_save_is_running() {
    let s = setup();
    open_local_edit(&s, "one", false).await;
    s.flow.set_text("two");
    s.store.patch(|session| session.saving = true);
    s.flow.request_close();
    assert!(s.store.is_open());
    assert_eq!(session(&s).guard, None);
}

// ---- saving a local file

async fn dirty_local(s: &Setup) {
    open_local_edit(s, "one", true).await;
    s.flow.set_text("two");
}

#[tokio::test]
async fn saving_sends_the_text_the_bom_flag_and_the_stamp_marks_it_saved_and_refreshes_the_panel() {
    let s = setup();
    dirty_local(&s).await;
    s.api.local_save.answer(|_| Ok(saved("3:5")));
    s.flow.save().await;
    assert_eq!(s.api.local_save.calls(), vec![("/home/me/notes.txt".into(), "two".into(), true, Some("10:1".into()))]);
    let after = session(&s);
    assert_eq!((after.saved_text.as_str(), after.stamp.as_str(), after.is_dirty()), ("two", "3:5", false));
    assert_eq!(s.rig.api.local.calls(), vec!["/home/me".to_string()], "the panel showing the folder reloads");
    assert_eq!(s.toast.current().map(|t| (t.message, t.ok)), Some(("Saved".into(), true)));
}

#[tokio::test]
async fn a_changed_on_disk_file_asks_overwrite_save_as_copy_or_cancel_and_writes_nothing() {
    let s = setup();
    dirty_local(&s).await;
    s.api.local_save.answer(|_| Ok(SaveOutcome::Changed));
    s.flow.save().await;
    let asked = session(&s);
    assert_eq!((asked.guard, asked.saved_text.as_str(), asked.is_dirty(), asked.saving), (Some(ViewerGuard::Conflict), "one", true, false));
    s.flow.dismiss_guard();
    let kept = session(&s);
    assert_eq!((kept.guard, kept.text.as_str()), (None, "two"));
}

#[tokio::test]
async fn overwrite_saves_again_without_a_stamp() {
    let s = setup();
    dirty_local(&s).await;
    let mut answers = vec![Ok(SaveOutcome::Changed), Ok(saved("4:4"))].into_iter();
    s.api.local_save.answer(move |_| answers.next().unwrap());
    s.flow.save().await;
    s.flow.overwrite_save().await;
    assert_eq!(s.api.local_save.calls().last().unwrap(), &("/home/me/notes.txt".to_string(), "two".to_string(), true, None));
    let after = session(&s);
    assert_eq!((after.guard, after.saved_text.as_str(), after.stamp.as_str()), (None, "two", "4:4"));
}

#[tokio::test]
async fn save_as_copy_asks_for_a_path_writes_there_without_a_stamp_and_continues_on_the_copy() {
    let s = setup();
    dirty_local(&s).await;
    s.api.local_save.answer(|_| Ok(SaveOutcome::Changed));
    s.api.local_copy.answer(|_| Ok(saved("5:5")));
    s.chooser.choose.answer(|_| Ok(Some("/home/me/notes (copy).txt".into())));
    s.flow.save().await;
    s.flow.start_save_as_copy().await;
    assert_eq!(s.chooser.choose.calls(), vec!["/home/me/notes (copy).txt".to_string()]);
    assert_eq!(s.api.local_copy.calls(), vec![("/home/me/notes (copy).txt".to_string(), "two".to_string(), true, false)], "an existing file would be refused: the scripted dialog does not ask");
    let after = session(&s);
    assert_eq!((after.guard, after.name.as_str(), after.stamp.as_str(), after.is_dirty()), (None, "notes (copy).txt", "5:5", false));
    assert_eq!(after.source, ViewerSource::Local { path: "/home/me/notes (copy).txt".into() });
    assert_eq!(s.toast.current().map(|t| t.message), Some("Saved a copy".into()));
}

#[tokio::test]
async fn cancelling_the_save_as_dialog_changes_nothing() {
    let s = setup();
    dirty_local(&s).await;
    s.api.local_save.answer(|_| Ok(SaveOutcome::Changed));
    s.flow.save().await;
    s.flow.start_save_as_copy().await; // the scripted dialog cancels
    assert_eq!(session(&s).guard, Some(ViewerGuard::Conflict));
    assert_eq!(s.api.local_save.calls().len(), 1);
}

#[tokio::test]
async fn a_failed_save_keeps_the_text_and_shows_the_message() {
    let s = setup();
    dirty_local(&s).await;
    s.api.local_save.answer(|_| Err("disk full".into()));
    s.flow.save().await;
    let after = session(&s);
    assert_eq!((after.error.as_str(), after.saving, after.text.as_str()), ("disk full", false, "two"));
}

#[tokio::test]
async fn save_does_nothing_when_nothing_changed_or_in_view_mode() {
    let s = setup();
    dirty_local(&s).await;
    s.flow.set_text("one");
    s.flow.save().await;
    assert!(s.api.local_save.calls().is_empty());
    s.flow.discard_and_close();
    s.api.local_open.answer(|_| Ok(local_open("one", false)));
    s.flow.start(ViewerMode::View, L).await;
    s.flow.set_text("changed anyway");
    s.flow.save().await;
    assert!(s.api.local_save.calls().is_empty());
}

#[tokio::test]
async fn a_double_save_press_writes_once() {
    let s = setup();
    dirty_local(&s).await;
    let answer = s.api.local_save.defer();
    let flow = s.flow.clone();
    let first = tokio::spawn(async move { flow.save().await });
    tokio::task::yield_now().await;
    assert!(session(&s).saving);
    s.flow.save().await;
    answer.send(Ok(saved("3:5"))).unwrap();
    first.await.unwrap();
    assert_eq!(s.api.local_save.calls().len(), 1);
}

#[tokio::test]
async fn edit_switches_a_read_only_viewer_to_editable() {
    let s = setup();
    s.api.local_open.answer(|_| Ok(local_open("one", false)));
    s.flow.start(ViewerMode::View, L).await;
    s.flow.switch_to_edit();
    assert_eq!(session(&s).mode, ViewerMode::Edit);
}

#[tokio::test]
async fn the_view_settings_are_kept_on_the_session() {
    let s = setup();
    open_local_edit(&s, "a,b\n", false).await;
    s.flow.set_view(ViewerView::Table);
    s.flow.set_delimiter(Delimiter::Pipe);
    s.flow.set_header_row(false);
    s.flow.set_wrap(true);
    let after = session(&s);
    assert_eq!((after.view, after.delimiter, after.header_row, after.wrap), (ViewerView::Table, Delimiter::Pipe, false, true));
}

#[tokio::test]
async fn typing_clears_an_old_error() {
    let s = setup();
    dirty_local(&s).await;
    s.api.local_save.answer(|_| Err("disk full".into()));
    s.flow.save().await;
    s.flow.set_text("three");
    assert_eq!(session(&s).error, "");
}

// ---- saving JSON

async fn open_json(s: &Setup) {
    set_cursor(s, L, 2);
    s.api.local_open.answer(|_| Ok(local_open("{\"a\":1}", false)));
    s.flow.start(ViewerMode::Edit, L).await;
}

#[tokio::test]
async fn invalid_json_is_allowed_after_a_warning_never_silently() {
    let s = setup();
    open_json(&s).await;
    s.api.local_save.answer(|_| Ok(saved("1:1")));
    s.flow.set_text("{\"a\":}");
    s.flow.save().await;
    assert_eq!(session(&s).guard, Some(ViewerGuard::InvalidJson));
    assert!(s.api.local_save.calls().is_empty());
    s.flow.confirm_invalid_json_save().await;
    assert_eq!(s.api.local_save.calls().len(), 1);
    let after = session(&s);
    assert_eq!((after.guard, after.saved_text.as_str()), (None, "{\"a\":}"));
}

#[tokio::test]
async fn valid_json_saves_without_a_warning() {
    let s = setup();
    open_json(&s).await;
    s.api.local_save.answer(|_| Ok(saved("1:1")));
    s.flow.set_text("{\"a\":2}");
    s.flow.save().await;
    assert_eq!(session(&s).guard, None);
    assert_eq!(s.api.local_save.calls().len(), 1);
}

#[tokio::test]
async fn invalid_json_from_the_close_question_saves_and_closes_after_the_warning() {
    let s = setup();
    open_json(&s).await;
    s.api.local_save.answer(|_| Ok(saved("1:1")));
    s.flow.set_text("{\"a\":}");
    s.flow.request_close();
    s.flow.save().await;
    assert_eq!(session(&s).guard, Some(ViewerGuard::InvalidJson));
    s.flow.confirm_invalid_json_save().await;
    assert!(s.store.session().is_none());
}

// ---- saving a server object

async fn dirty_remote(s: &Setup) {
    s.api.s3_open.answer(|_| Ok(s3_open("a,b\r\n1,2\r\n")));
    s.flow.start(ViewerMode::Edit, R).await;
    s.flow.set_text("a,b\r\n1,3\r\n");
}

fn expected_args(key: &str, expected_etag: Option<&str>, create_only: bool) -> S3TextSaveArgs {
    S3TextSaveArgs {
        profile_id: "p1".into(),
        bucket: "alpha".into(),
        key: key.into(),
        text: "a,b\r\n1,3\r\n".into(),
        bom: true,
        content_type: Some("text/csv".into()),
        metadata: HashMap::from([("owner".to_string(), "team-a".to_string())]),
        headers: headers(),
        expected_etag: expected_etag.map(String::from),
        create_only,
    }
}

#[tokio::test]
async fn puts_the_object_with_the_same_content_type_and_metadata_and_the_etag_then_refreshes_the_panel() {
    let s = setup();
    dirty_remote(&s).await;
    s.api.s3_save.answer(|_| Ok(saved("\"e2\"")));
    s.flow.save().await;
    assert_eq!(s.api.s3_save.calls(), vec![expected_args("in/t.csv", Some("\"e1\""), false)]);
    let after = session(&s);
    assert!(matches!(&after.source, ViewerSource::Bucket { etag, .. } if etag == "\"e2\""));
    assert_eq!((after.saved_text.as_str(), after.stamp.as_str()), ("a,b\r\n1,3\r\n", ""));
    assert_eq!(s.rig.api.bucket.calls().len(), 1);
    assert_eq!(s.rig.api.bucket.calls()[0].1, "alpha");
    assert_eq!(s.rig.api.bucket.calls()[0].2, "in/");
}

#[tokio::test]
async fn a_remotely_changed_object_asks_overwrite_save_as_copy_or_cancel() {
    let s = setup();
    dirty_remote(&s).await;
    let mut answers = vec![Ok(SaveOutcome::Changed), Ok(saved("\"e3\""))].into_iter();
    s.api.s3_save.answer(move |_| answers.next().unwrap());
    s.flow.save().await;
    assert_eq!(session(&s).guard, Some(ViewerGuard::Conflict));
    s.flow.overwrite_save().await;
    assert_eq!(s.api.s3_save.calls().last().unwrap(), &expected_args("in/t.csv", None, false));
    let after = session(&s);
    assert_eq!(after.guard, None);
    assert!(matches!(&after.source, ViewerSource::Bucket { etag, .. } if etag == "\"e3\""));
}

#[tokio::test]
async fn server_save_as_copy_asks_for_a_name_and_creates_a_new_object() {
    let s = setup();
    dirty_remote(&s).await;
    let mut answers = vec![Ok(SaveOutcome::Changed), Ok(saved("\"c1\""))].into_iter();
    s.api.s3_save.answer(move |_| answers.next().unwrap());
    s.flow.save().await;
    s.flow.start_save_as_copy().await;
    assert_eq!(session(&s).guard, Some(ViewerGuard::CopyName));
    assert!(s.chooser.choose.calls().is_empty(), "no native dialog for a server object");
    s.flow.submit_copy_name("t (copy).csv").await;
    assert_eq!(s.api.s3_save.calls().last().unwrap(), &expected_args("in/t (copy).csv", None, true));
    let after = session(&s);
    assert_eq!((after.guard, after.name.as_str()), (None, "t (copy).csv"));
    assert!(matches!(&after.source, ViewerSource::Bucket { key, etag, .. } if key == "in/t (copy).csv" && etag == "\"c1\""));
    assert_eq!(s.rig.api.bucket.calls().last().unwrap().2, "in/");
}

#[tokio::test]
async fn a_name_that_already_exists_keeps_the_name_dialog_open_with_the_error() {
    let s = setup();
    dirty_remote(&s).await;
    let mut answers = vec![Ok(SaveOutcome::Changed), Err("An object with that name already exists.".to_string())].into_iter();
    s.api.s3_save.answer(move |_| answers.next().unwrap());
    s.flow.save().await;
    s.flow.start_save_as_copy().await;
    s.flow.submit_copy_name("taken.csv").await;
    let after = session(&s);
    assert_eq!((after.guard, after.error.as_str()), (Some(ViewerGuard::CopyName), "An object with that name already exists."));
}

#[tokio::test]
async fn a_name_with_a_slash_or_an_empty_name_is_refused_without_a_call() {
    let s = setup();
    dirty_remote(&s).await;
    s.api.s3_save.answer(|_| Ok(SaveOutcome::Changed));
    s.flow.save().await;
    s.flow.start_save_as_copy().await;
    s.flow.submit_copy_name("a/b.csv").await;
    assert_eq!(session(&s).error, "Enter a name without '/'.");
    s.flow.submit_copy_name("  ").await;
    assert_eq!(s.api.s3_save.calls().len(), 1);
    assert_ne!(session(&s).error, "");
}

#[tokio::test]
async fn saving_a_copy_reloads_the_panels_of_the_folder_it_left_and_of_the_one_it_went_to() {
    let s = setup();
    // both panels show /home/me; the copy goes to /home/other, which no panel shows
    s.rig.store.update(|state| state.right = state.left.clone());
    dirty_local(&s).await;
    s.api.local_copy.answer(|_| Ok(saved("5:5")));
    s.chooser.choose.answer(|_| Ok(Some("/home/other/copy.txt".into())));
    s.flow.start_save_as_copy().await;
    assert_eq!(s.rig.api.local.calls().len(), 2, "left and right both showed the old folder");
    s.rig.api.local.calls.lock().unwrap().clear();
    s.api.local_save.answer(|_| Ok(saved("6:6")));
    s.flow.set_text("three");
    s.flow.save().await;
    assert_eq!(s.rig.api.local.calls().len(), 0, "the file now lives in a folder no panel shows");
}

// ---- lock

#[tokio::test]
async fn lock_keeps_unsaved_edits_and_drops_a_clean_viewer() {
    let s = setup();
    dirty_local(&s).await;
    s.flow.on_lock();
    assert_eq!(session(&s).text, "two");
    s.flow.set_text("one");
    s.flow.on_lock();
    assert!(s.store.session().is_none());
}

// ---- review fixes

#[tokio::test]
async fn a_profile_switch_while_the_open_is_pending_does_not_move_the_save_to_the_other_server() {
    let s = setup();
    let answer = s.api.s3_open.defer();
    let flow = s.flow.clone();
    let opening = tokio::spawn(async move { flow.start(ViewerMode::Edit, R).await });
    tokio::task::yield_now().await;
    s.rig.store.update(|state| state.profile_id = Some("OTHER".into()));
    answer.send(Ok(s3_open("a,b\r\n1,2\r\n"))).unwrap();
    opening.await.unwrap();
    assert_eq!(s.api.s3_open.calls()[0].0, "p1");
    assert_eq!(session(&s).profile_id.as_deref(), Some("p1"));
    s.flow.set_text("a,b\r\n1,3\r\n");
    s.api.s3_save.answer(|_| Ok(saved("\"e2\"")));
    s.flow.save().await;
    assert_eq!(s.api.s3_save.calls()[0].profile_id, "p1");
}

#[tokio::test]
async fn a_save_in_flight_when_the_lock_comes_blocks_a_second_save_and_its_answer_still_lands() {
    let s = setup();
    dirty_local(&s).await;
    let answer = s.api.local_save.defer();
    let flow = s.flow.clone();
    let first = tokio::spawn(async move { flow.save().await });
    tokio::task::yield_now().await;
    s.flow.on_lock();
    assert!(session(&s).saving, "the write is still running");
    s.flow.save().await;
    s.flow.overwrite_save().await;
    assert_eq!(s.api.local_save.calls().len(), 1, "no second write next to the first");
    answer.send(Ok(saved("7:7"))).unwrap();
    first.await.unwrap();
    let after = session(&s);
    assert_eq!((after.saving, after.saved_text.as_str(), after.stamp.as_str()), (false, "two", "7:7"));
}

#[tokio::test]
async fn a_late_save_answer_never_touches_a_different_session() {
    let s = setup();
    dirty_local(&s).await;
    let answer = s.api.local_save.defer();
    let flow = s.flow.clone();
    let first = tokio::spawn(async move { flow.save().await });
    tokio::task::yield_now().await;
    s.flow.on_lock();
    s.flow.discard_and_close();
    s.api.local_open.answer(|_| Ok(local_open("other", false)));
    s.flow.start(ViewerMode::Edit, L).await;
    let before = session(&s);
    answer.send(Ok(saved("9:9"))).unwrap();
    first.await.unwrap();
    assert_eq!(session(&s), before, "stamp, text and flags of the new session are untouched");
    assert!(s.toast.current().is_none() && s.rig.api.local.calls().is_empty());
}

#[tokio::test]
async fn save_as_copy_onto_the_file_being_edited_is_refused_and_writes_nothing() {
    let s = setup();
    dirty_local(&s).await;
    s.chooser.choose.answer(|_| Ok(Some("/home/me/notes.txt".into())));
    s.flow.start_save_as_copy().await;
    assert!(s.api.local_copy.calls().is_empty() && s.api.local_save.calls().is_empty());
    assert!(session(&s).error.contains("choose another name"));
}

#[tokio::test]
async fn save_as_copy_may_replace_a_file_only_when_the_dialog_asked_the_user() {
    let s = setup();
    dirty_local(&s).await;
    s.chooser.confirms.store(true, std::sync::atomic::Ordering::SeqCst);
    s.chooser.choose.answer(|_| Ok(Some("/home/me/other.txt".into())));
    s.api.local_copy.answer(|_| Ok(saved("1:1")));
    s.flow.start_save_as_copy().await;
    assert_eq!(s.api.local_copy.calls()[0].3, true);
}

#[tokio::test]
async fn a_failed_copy_because_the_file_exists_shows_the_message_and_keeps_the_text() {
    let s = setup();
    dirty_local(&s).await;
    s.chooser.choose.answer(|_| Ok(Some("/home/me/other.txt".into())));
    s.api.local_copy.answer(|_| Err("A file with that name already exists.".into()));
    s.flow.start_save_as_copy().await;
    let after = session(&s);
    assert_eq!((after.error.as_str(), after.text.as_str(), after.saving), ("A file with that name already exists.", "two", false));
}

#[tokio::test]
async fn a_copy_chosen_after_the_lock_in_the_closed_session_is_not_written() {
    let s = setup();
    dirty_local(&s).await;
    let dialog = s.chooser.choose.defer();
    let flow = s.flow.clone();
    let copying = tokio::spawn(async move { flow.start_save_as_copy().await });
    tokio::task::yield_now().await;
    s.flow.discard_and_close();
    dialog.send(Ok(Some("/home/me/other.txt".into()))).unwrap();
    copying.await.unwrap();
    assert!(s.api.local_copy.calls().is_empty());
}

#[tokio::test]
async fn a_file_of_exactly_5_mib_opens_and_one_byte_more_is_refused_before_the_backend_is_asked() {
    let s = setup();
    let limit = 5 * 1024 * 1024;
    s.rig.store.update(|state| state.left.entries[0] = file("notes.txt", limit));
    s.api.local_open.answer(|_| Ok(local_open("x", false)));
    s.flow.start(ViewerMode::View, L).await;
    assert!(s.store.is_open(), "exactly 5 MiB is allowed");
    s.flow.close();
    s.rig.store.update(|state| state.left.entries[0] = file("notes.txt", limit + 1));
    s.flow.start(ViewerMode::View, L).await;
    assert!(!s.store.is_open());
    assert_eq!(s.api.local_open.calls().len(), 1);
    assert!(matches!(s.ops.dialog(), Some(Dialog::Result { title, .. }) if title == "Cannot open"));
}
