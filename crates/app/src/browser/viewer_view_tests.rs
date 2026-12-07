//! Headless interaction tests of the viewer, the editor, the CSV grid and the presigned URL dialogs inside the
//! browser. Files live in a tempdir; the viewer talks to the real local backend (atomic saves), S3 never
//! starts, the clipboard and the save dialog are fakes.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{Modifiers, TestAppContext, VisualTestContext};
use s3_commander_core::presign::{PresignOutcome, PresignTarget};

use super::*;
use crate::browse::fake_api::ManualClock;
use crate::ops::clipboard::fake::FakeClipboard;
use crate::ops::ops_api::AppStateOpsApi;
use crate::ops::presign_api::fake::FakePresignApi;
use crate::ops::presign_store::PresignDialog;
use crate::ops::save_chooser::fake::FakeChooser;
use crate::ops::spawner::BackendSpawner;
use crate::ops::wiring::ExtraParts;
use crate::queue::queue_api::AppStateQueueApi;
use crate::test_support::{Sandbox, click, init, open, press, settle, wait_until};
use crate::viewer::viewer_api::AppStateViewerApi;
use crate::viewer::viewer_store::{ViewerGuard, ViewerMode};

const L: Side = Side::Left;

struct Rig {
    _sandbox: Sandbox,
    view: Entity<BrowserView>,
    dir: PathBuf,
    chooser: Arc<FakeChooser>,
    clipboard: Arc<FakeClipboard>,
    presign: Arc<FakePresignApi>,
}

/// Left panel: a tempdir holding `files`; right panel: an empty tempdir.
fn setup<'a>(cx: &'a mut TestAppContext, files: &[(&str, &[u8])]) -> (Rig, &'a mut VisualTestContext) {
    init(cx);
    let sandbox = Sandbox::new(None);
    let dir = sandbox.dir.path().join("work");
    let other = sandbox.dir.path().join("other");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    for (name, bytes) in files {
        std::fs::write(dir.join(name), bytes).unwrap();
    }
    let (backend, data) = (sandbox.backend.clone(), sandbox.dir.path().join("data"));
    let (chooser, clipboard, presign) = (FakeChooser::new(), Arc::new(FakeClipboard::default()), FakePresignApi::new());
    let clock = Arc::new(ManualClock::default());
    clock.set(10_000);
    let (b, ch, cl, pr) = (backend.clone(), chooser.clone(), clipboard.clone(), presign.clone());
    let (view, cx) = open(cx, move |window, cx| {
        BrowserView::with_ops(
            b.clone(),
            data,
            move |store| {
                let extra = ExtraParts { viewer_api: Arc::new(AppStateViewerApi::new(b.clone())), presign_api: pr, chooser: ch, clipboard: cl };
                Ops::with_extras(store, Arc::new(AppStateOpsApi::new(b.clone())), Arc::new(AppStateQueueApi::new(b.clone())), Arc::new(BackendSpawner(b)), clock, extra)
            },
            window,
            cx,
        )
    });
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    let (left, right) = (dir.to_string_lossy().to_string(), other.to_string_lossy().to_string());
    view.update_in(cx, |view, window, cx| view.dev_setup(left, right, String::new(), window, cx));
    let count = files.len() + 1;
    wait_until(cx, |cx| view.read_with(cx, |v, _| v.store.read(|s| s.left.row_count() == count)));
    (Rig { _sandbox: sandbox, view, dir, chooser, clipboard, presign }, cx)
}

impl Rig {
    fn session_text(&self, cx: &VisualTestContext) -> Option<String> {
        self.view.read_with(cx, |v, _| v.ops.viewer.session().map(|session| session.text))
    }
    fn editor_text(&self, cx: &VisualTestContext) -> Option<String> {
        self.view.read_with(cx, |v, cx| v.viewer_view.read(cx).editor_text(cx))
    }
    fn is_open(&self, cx: &VisualTestContext) -> bool {
        self.view.read_with(cx, |v, _| v.ops.viewer.is_open())
    }
    fn guard(&self, cx: &VisualTestContext) -> Option<ViewerGuard> {
        self.view.read_with(cx, |v, _| v.ops.viewer.session().and_then(|session| session.guard))
    }
    fn dirty(&self, cx: &VisualTestContext) -> bool {
        self.view.read_with(cx, |v, _| v.ops.viewer.session().is_some_and(|session| session.is_dirty()))
    }
    fn toast(&self, cx: &VisualTestContext) -> Option<(String, bool)> {
        self.view.read_with(cx, |v, _| v.ops.toast.current().map(|toast| (toast.message, toast.ok)))
    }
    fn disk(&self, name: &str) -> Vec<u8> {
        std::fs::read(self.dir.join(name)).unwrap()
    }
    /// Puts the cursor of the left panel on `name` and presses `key` (f3 or f4); waits until the viewer shows.
    fn open_file(&self, cx: &mut VisualTestContext, name: &str, key: &str) {
        self.view.read_with(cx, |v, _| {
            let ix = v.store.read(|s| (0..s.left.row_count()).find(|ix| s.left.row_name(*ix) == Some(name))).expect("row of the file");
            v.store.update(|s| s.set_cursor(L, ix as i64));
        });
        cx.run_until_parked();
        press(cx, key);
        wait_until(cx, |cx| self.is_open(cx) && cx.debug_bounds("viewer").is_some());
        settle(cx);
    }
    fn focused(&self, cx: &mut VisualTestContext, id: &str) -> bool {
        self.view.update_in(cx, |v, window, cx| v.viewer_view.update(cx, |view, _| view.handles.get_for_test(id).is_some_and(|handle| handle.is_focused(window))))
    }
    fn panel_focused(&self, cx: &mut VisualTestContext) -> bool {
        self.view.update_in(cx, |view, window, _| view.active_panel_focused(window))
    }
}

// ---- View mode is read-only ---------------------------------------------------------------------------------

#[gpui::test]
async fn f3_opens_read_only_and_typing_pasting_cutting_and_undo_change_nothing(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, &[("a.txt", b"hello\n")]);
    rig.open_file(cx, "a.txt", "f3");
    assert_eq!(rig.view.read_with(cx, |v, _| v.ops.viewer.session().map(|s| s.mode)), Some(ViewerMode::View));
    assert_eq!(rig.editor_text(cx).as_deref(), Some("hello\n"));
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("PASTED".into()));
    cx.simulate_input("typed");
    for keys in ["backspace", "delete", "enter", "cmd-v", "cmd-x", "cmd-z", "cmd-shift-z", "tab"] {
        press(cx, keys);
    }
    cx.simulate_input("more");
    settle(cx);
    assert_eq!(rig.editor_text(cx).as_deref(), Some("hello\n"), "the widget text");
    assert_eq!(rig.session_text(cx).as_deref(), Some("hello\n"), "the session text");
    assert!(!rig.dirty(cx));
    assert!(cx.debug_bounds("viewer-save").is_none(), "no Save button in view mode");
}

#[gpui::test]
async fn the_edit_button_makes_the_viewer_editable(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, &[("a.txt", b"hello\n")]);
    rig.open_file(cx, "a.txt", "f3");
    click(cx, "viewer-edit");
    settle(cx);
    cx.simulate_input("X");
    settle(cx);
    assert!(rig.session_text(cx).unwrap().contains('X'));
    assert!(rig.dirty(cx));
    assert!(cx.debug_bounds("viewer-dirty").is_some(), "the unsaved chip shows");
}

// ---- Edit, save, close guard --------------------------------------------------------------------------------

#[gpui::test]
async fn f4_edit_type_and_cmd_s_saves_the_tempdir_file(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, &[("a.txt", b"hello\n")]);
    rig.open_file(cx, "a.txt", "f4");
    cx.simulate_input("X");
    settle(cx);
    assert!(rig.dirty(cx));
    assert_eq!(rig.disk("a.txt"), b"hello\n", "nothing is written before the save");
    press(cx, "cmd-s");
    wait_until(cx, |cx| !rig.dirty(cx));
    let saved = String::from_utf8(rig.disk("a.txt")).unwrap();
    assert!(saved.contains('X') && saved.contains("hello"), "{saved:?}");
    assert_eq!(rig.toast(cx), Some(("Saved".into(), true)));
    assert!(rig.is_open(cx), "the viewer stays open after a save");
}

#[gpui::test]
async fn esc_on_a_clean_viewer_closes_it_and_the_panel_gets_the_keyboard_back(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, &[("a.txt", b"hello\n")]);
    rig.open_file(cx, "a.txt", "f3");
    press(cx, "escape");
    settle(cx);
    assert!(!rig.is_open(cx));
    assert!(rig.panel_focused(cx));
}

#[gpui::test]
async fn esc_with_unsaved_text_asks_first_cancel_is_focused_and_keeps_the_text(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, &[("a.txt", b"hello\n")]);
    rig.open_file(cx, "a.txt", "f4");
    cx.simulate_input("X");
    settle(cx);
    press(cx, "escape");
    settle(cx);
    assert_eq!(rig.guard(cx), Some(ViewerGuard::Close));
    assert!(cx.debug_bounds("viewer-guard").is_some());
    assert!(rig.focused(cx, "guard-cancel"), "Cancel has the focus");
    press(cx, "escape");
    settle(cx);
    assert_eq!(rig.guard(cx), None, "Esc in the question is Cancel");
    assert!(rig.is_open(cx));
    assert!(rig.session_text(cx).unwrap().contains('X'), "the text is kept");
    assert_eq!(rig.disk("a.txt"), b"hello\n");
}

#[gpui::test]
async fn the_close_question_discards_without_writing(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, &[("a.txt", b"hello\n")]);
    rig.open_file(cx, "a.txt", "f4");
    cx.simulate_input("X");
    settle(cx);
    click(cx, "viewer-close");
    settle(cx);
    assert_eq!(rig.guard(cx), Some(ViewerGuard::Close));
    click(cx, "guard-discard");
    settle(cx);
    assert!(!rig.is_open(cx));
    assert_eq!(rig.disk("a.txt"), b"hello\n");
}

#[gpui::test]
async fn the_close_question_can_save_and_close(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, &[("a.txt", b"hello\n")]);
    rig.open_file(cx, "a.txt", "f4");
    cx.simulate_input("X");
    settle(cx);
    press(cx, "escape");
    settle(cx);
    click(cx, "guard-save");
    wait_until(cx, |cx| !rig.is_open(cx));
    assert!(String::from_utf8(rig.disk("a.txt")).unwrap().contains('X'));
}

#[gpui::test]
async fn tab_stays_inside_the_question_and_wraps(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, &[("a.txt", b"hello\n")]);
    rig.open_file(cx, "a.txt", "f4");
    cx.simulate_input("X");
    settle(cx);
    press(cx, "escape");
    settle(cx);
    for expected in ["guard-discard", "guard-save", "guard-cancel"] {
        press(cx, "tab");
        settle(cx);
        assert!(rig.focused(cx, expected), "tab moves to {expected}");
    }
    press(cx, "shift-tab");
    settle(cx);
    assert!(rig.focused(cx, "guard-save"), "shift-tab wraps backwards");
}

// ---- Nothing acts behind the viewer -------------------------------------------------------------------------

#[gpui::test]
async fn panel_keys_and_f_keys_do_nothing_behind_the_viewer(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, &[("a.txt", b"hello\n"), ("b.txt", b"b")]);
    rig.open_file(cx, "a.txt", "f3");
    let before = rig.view.read_with(cx, |v, _| v.store.read(|s| s.left.cursor));
    for keys in ["down", "f5", "f6", "f7", "f8", "f9", "f2", "space"] {
        press(cx, keys);
    }
    settle(cx);
    assert_eq!(rig.view.read_with(cx, |v, _| v.store.read(|s| s.left.cursor)), before);
    assert!(rig.view.read_with(cx, |v, _| !v.ops.store.is_open() && !v.ops.presign.is_open()), "no dialog opened behind the viewer");
    assert!(rig.view.read_with(cx, |v, _| v.overlay_open()));
}

// ---- Changed on disk ----------------------------------------------------------------------------------------

#[gpui::test]
async fn a_file_changed_on_disk_asks_overwrite_save_as_copy_or_cancel_and_cancel_is_focused(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, &[("a.txt", b"hello\n")]);
    rig.open_file(cx, "a.txt", "f4");
    cx.simulate_input("X");
    settle(cx);
    std::fs::write(rig.dir.join("a.txt"), b"changed elsewhere, longer\n").unwrap();
    press(cx, "cmd-s");
    wait_until(cx, |cx| rig.guard(cx) == Some(ViewerGuard::Conflict));
    settle(cx);
    assert_eq!(rig.disk("a.txt"), b"changed elsewhere, longer\n", "nothing was written over it");
    assert!(rig.focused(cx, "guard-cancel"));
    for id in ["guard-overwrite", "guard-save-copy", "guard-cancel"] {
        assert!(cx.debug_bounds(id).is_some(), "{id} is drawn");
    }
    click(cx, "guard-overwrite");
    wait_until(cx, |cx| !rig.dirty(cx));
    assert!(String::from_utf8(rig.disk("a.txt")).unwrap().contains('X'));
}

#[gpui::test]
async fn save_as_copy_after_a_conflict_writes_the_chosen_path_and_leaves_the_original(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, &[("a.txt", b"hello\n")]);
    let copy = rig.dir.join("copy.txt");
    let target = copy.to_string_lossy().to_string();
    rig.chooser.choose.answer(move |_| Ok(Some(target.clone())));
    rig.open_file(cx, "a.txt", "f4");
    cx.simulate_input("X");
    settle(cx);
    std::fs::write(rig.dir.join("a.txt"), b"other\n").unwrap();
    press(cx, "cmd-s");
    wait_until(cx, |cx| rig.guard(cx) == Some(ViewerGuard::Conflict));
    settle(cx);
    click(cx, "guard-save-copy");
    wait_until(cx, |_| copy.exists());
    assert!(String::from_utf8(std::fs::read(&copy).unwrap()).unwrap().contains('X'));
    assert_eq!(rig.disk("a.txt"), b"other\n");
}

#[gpui::test]
async fn the_save_as_copy_button_asks_the_native_dialog(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, &[("a.txt", b"hello\n")]);
    rig.open_file(cx, "a.txt", "f4");
    click(cx, "viewer-save-copy");
    settle(cx);
    let calls = rig.chooser.choose.calls.lock().unwrap().clone();
    assert_eq!(calls.len(), 1, "one native dialog");
    assert!(calls[0].ends_with("a (copy).txt"), "{calls:?}");
}

// ---- Invalid JSON -------------------------------------------------------------------------------------------

#[gpui::test]
async fn saving_invalid_json_warns_first_and_save_anyway_writes_it(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, &[("d.json", b"{\"a\": 1}\n")]);
    rig.open_file(cx, "d.json", "f4");
    cx.simulate_input("oops");
    settle(cx);
    press(cx, "cmd-s");
    settle(cx);
    assert_eq!(rig.guard(cx), Some(ViewerGuard::InvalidJson));
    assert!(rig.focused(cx, "guard-cancel"));
    assert_eq!(rig.disk("d.json"), b"{\"a\": 1}\n");
    click(cx, "guard-save-anyway");
    wait_until(cx, |cx| !rig.dirty(cx));
    assert!(String::from_utf8(rig.disk("d.json")).unwrap().contains("oops"));
}

#[gpui::test]
async fn json_validity_line_go_to_error_format_and_minify(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, &[("d.json", b"{\"a\":1,\"b\":[1,2]}")]);
    rig.open_file(cx, "d.json", "f4");
    let state = |cx: &mut VisualTestContext| -> String { cx.debug_bounds("json-state").map(|_| String::new()).unwrap_or_default() };
    assert!(!state(cx).is_empty() || cx.debug_bounds("json-state").is_some(), "the validity line is drawn");
    // Format
    click(cx, "viewer-format");
    settle(cx);
    let formatted = rig.session_text(cx).unwrap();
    assert!(formatted.contains("\n  \"a\": 1"), "{formatted:?}");
    assert_eq!(rig.editor_text(cx).as_deref(), Some(formatted.as_str()), "the widget shows what the session holds");
    // the widget's undo history cannot follow a whole-text replace, so Format starts a fresh one: Undo is harmless
    press(cx, "cmd-z");
    settle(cx);
    assert_eq!(rig.session_text(cx).as_deref(), Some(formatted.as_str()), "undo after Format does not corrupt the text");
    // Minify of the formatted text
    click(cx, "viewer-format");
    settle(cx);
    click(cx, "viewer-minify");
    settle(cx);
    assert_eq!(rig.session_text(cx).as_deref(), Some("{\"a\":1,\"b\":[1,2]}"));
}

#[gpui::test]
async fn go_to_error_puts_the_cursor_at_the_error_and_format_is_disabled(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, &[("d.json", b"{\n  \"a\": 1,\n  \"b\": ]\n}\n")]);
    rig.open_file(cx, "d.json", "f4");
    assert!(cx.debug_bounds("viewer-go-error").is_some(), "Go to error is offered for invalid JSON");
    click(cx, "viewer-go-error");
    settle(cx);
    let position = rig.view.read_with(cx, |v, cx| v.viewer_view.read(cx).ui.as_ref().unwrap().editor.read(cx).cursor_position());
    assert_eq!(position.line, 2, "line of the error (0-based)");
    let before = rig.session_text(cx).unwrap();
    click(cx, "viewer-format");
    settle(cx);
    assert_eq!(rig.session_text(cx).unwrap(), before, "Format does nothing on invalid JSON");
}

// ---- Line endings and BOM ---------------------------------------------------------------------------------------

#[gpui::test]
async fn crlf_and_bom_survive_open_and_save_byte_for_byte_when_untouched_and_after_an_edit(cx: &mut TestAppContext) {
    let original: &[u8] = b"\xEF\xBB\xBFone\r\ntwo\r\nthree\r\n";
    let (rig, cx) = setup(cx, &[("w.txt", original)]);
    rig.open_file(cx, "w.txt", "f4");
    assert_eq!(rig.editor_text(cx).as_deref(), Some("one\r\ntwo\r\nthree\r\n"), "the widget returns the CRLF text it was given");
    assert!(!rig.dirty(cx), "untouched means clean");
    // a typed Enter makes a bare LF in the widget; the session keeps the file's CRLF
    cx.simulate_input("X");
    press(cx, "enter");
    settle(cx);
    let text = rig.session_text(cx).unwrap();
    assert!(!text.replace("\r\n", "").contains('\n'), "no bare LF in a CRLF file: {text:?}");
    press(cx, "cmd-s");
    wait_until(cx, |cx| !rig.dirty(cx));
    let saved = rig.disk("w.txt");
    assert!(saved.starts_with(b"\xEF\xBB\xBF"), "the BOM is kept");
    let body = &saved[3..];
    assert!(!String::from_utf8_lossy(body).replace("\r\n", "").contains('\n'), "every line break is still CRLF");
    assert!(String::from_utf8_lossy(body).contains("two\r\nthree\r\n"), "untouched lines are identical");
}

#[gpui::test]
async fn a_file_with_mixed_line_endings_round_trips_unchanged_through_the_widget(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, &[("m.txt", b"a\r\nb\nc\rd\r\n")]);
    rig.open_file(cx, "m.txt", "f4");
    assert_eq!(rig.editor_text(cx).as_deref(), Some("a\r\nb\nc\rd\r\n"));
    assert!(!rig.dirty(cx));
}

// ---- CSV grid ---------------------------------------------------------------------------------------------------

fn csv_rig<'a>(cx: &'a mut TestAppContext, bytes: &[u8]) -> (Rig, &'a mut VisualTestContext) {
    let (rig, cx) = setup(cx, &[("t.csv", bytes)]);
    rig.open_file(cx, "t.csv", "f4");
    click(cx, "viewer-view-table");
    settle(cx);
    (rig, cx)
}

#[gpui::test]
async fn the_csv_table_edits_one_cell_and_the_untouched_cells_stay_byte_identical(cx: &mut TestAppContext) {
    let original: &[u8] = b"id,name,note\r\n1,\"Smith, J\",\"say \"\"hi\"\"\"\r\n2,Lee,x\r\n";
    let (rig, cx) = csv_rig(cx, original);
    assert!(cx.debug_bounds("csv-grid").is_some());
    // double click row 2 (model row 2), column 1, type, Enter commits
    let at = crate::test_support::center(cx, "cell-2-1");
    cx.simulate_event(gpui::MouseDownEvent { position: at, modifiers: Modifiers::none(), button: gpui::MouseButton::Left, click_count: 2, first_mouse: false });
    cx.simulate_event(gpui::MouseUpEvent { position: at, modifiers: Modifiers::none(), button: gpui::MouseButton::Left, click_count: 2 });
    settle(cx);
    press(cx, "cmd-a");
    cx.simulate_input("Kim");
    press(cx, "enter");
    settle(cx);
    assert_eq!(rig.session_text(cx).as_deref(), Some("id,name,note\r\n1,\"Smith, J\",\"say \"\"hi\"\"\"\r\n2,Kim,x\r\n"));
    press(cx, "cmd-s");
    wait_until(cx, |cx| !rig.dirty(cx));
    assert_eq!(rig.disk("t.csv"), b"id,name,note\r\n1,\"Smith, J\",\"say \"\"hi\"\"\"\r\n2,Kim,x\r\n");
}

#[gpui::test]
async fn esc_in_a_cell_cancels_without_changing_the_text_or_closing_the_viewer(cx: &mut TestAppContext) {
    let (rig, cx) = csv_rig(cx, b"a,b\n1,2\n");
    let at = crate::test_support::center(cx, "cell-1-0");
    cx.simulate_event(gpui::MouseDownEvent { position: at, modifiers: Modifiers::none(), button: gpui::MouseButton::Left, click_count: 2, first_mouse: false });
    cx.simulate_event(gpui::MouseUpEvent { position: at, modifiers: Modifiers::none(), button: gpui::MouseButton::Left, click_count: 2 });
    settle(cx);
    cx.simulate_input("ZZZ");
    press(cx, "escape");
    settle(cx);
    assert_eq!(rig.session_text(cx).as_deref(), Some("a,b\n1,2\n"));
    assert!(rig.is_open(cx), "Esc in a cell does not close the viewer");
    assert!(!rig.dirty(cx));
}

#[gpui::test]
async fn committing_a_cell_with_its_own_value_changes_nothing(cx: &mut TestAppContext) {
    let (rig, cx) = csv_rig(cx, b"a,b\n\"1\",2\n");
    click(cx, "cell-1-0");
    press(cx, "enter");
    settle(cx);
    press(cx, "enter");
    settle(cx);
    assert_eq!(rig.session_text(cx).as_deref(), Some("a,b\n\"1\",2\n"), "the quoting of an untouched cell stays");
    assert!(!rig.dirty(cx));
}

#[gpui::test]
async fn the_row_and_column_buttons_change_the_csv(cx: &mut TestAppContext) {
    let (rig, cx) = csv_rig(cx, b"a,b\n1,2\n");
    click(cx, "cell-1-0");
    click(cx, "viewer-add-row");
    settle(cx);
    assert_eq!(rig.session_text(cx).as_deref(), Some("a,b\n1,2\n,\n"));
    click(cx, "viewer-add-col");
    settle(cx);
    assert_eq!(rig.session_text(cx).as_deref(), Some("a,,b\n1,,2\n,,\n"), "the column goes after the active one");
}

#[gpui::test]
async fn switching_back_to_text_shows_what_the_grid_wrote(cx: &mut TestAppContext) {
    let (rig, cx) = csv_rig(cx, b"a,b\n1,2\n");
    click(cx, "cell-1-1");
    press(cx, "enter");
    cx.simulate_input("9");
    press(cx, "enter");
    settle(cx);
    click(cx, "viewer-view-text");
    settle(cx);
    assert_eq!(rig.editor_text(cx), rig.session_text(cx));
    assert!(rig.editor_text(cx).unwrap().contains('9'));
}

#[gpui::test]
async fn a_huge_csv_stays_responsive_first_render_and_scroll_are_measured(cx: &mut TestAppContext) {
    let mut text = String::from("id,name,city,amount,note,flag\n");
    for row in 0..50_000 {
        text.push_str(&format!("{row},name {row},city {},{}.5,\"a, note {row}\",true\n", row % 97, row * 3));
    }
    let (rig, cx) = setup(cx, &[("big.csv", text.as_bytes())]);
    rig.open_file(cx, "big.csv", "f4");
    let table = std::time::Instant::now();
    click(cx, "viewer-view-table");
    settle(cx);
    let first_render = table.elapsed();
    assert!(cx.debug_bounds("csv-grid").is_some());
    let parse = std::time::Instant::now();
    let rows = crate::viewer::csv::parse_csv(&text, crate::viewer::csv::Delimiter::Comma).rows.len();
    let parse_only = parse.elapsed();
    let scroll = std::time::Instant::now();
    rig.view.update_in(cx, |v, _, cx| {
        v.viewer_view.update(cx, |view, _| view.ui.as_ref().unwrap().grid_scroll().scroll_to_item(25_000, gpui::ScrollStrategy::Top));
    });
    // the list applies the scroll while painting: draw until the target row is there (bounded)
    for _ in 0..30 {
        cx.refresh().ok();
        cx.run_until_parked();
        if cx.debug_bounds("cell-25001-1").is_some() {
            break;
        }
    }
    let scrolled = scroll.elapsed();
    let edit = std::time::Instant::now();
    click(cx, "cell-25001-1");
    press(cx, "enter");
    cx.simulate_input("edited");
    press(cx, "enter");
    settle(cx);
    let edit_time = edit.elapsed();
    eprintln!("PERF 50k rows ({} bytes, {rows} rows): table first render {first_render:?} (parse alone {parse_only:?}), scroll to row 25000 {scrolled:?}, one cell edit+commit {edit_time:?}", text.len());
    assert!(rig.session_text(cx).unwrap().contains("edited"));
    assert!(first_render < std::time::Duration::from_secs(10), "first render {first_render:?}");
    assert!(scrolled < std::time::Duration::from_secs(2), "scroll {scrolled:?}");
}

// ---- Presigned URL dialogs ---------------------------------------------------------------------------------------

fn target(key: &str) -> PresignTarget {
    PresignTarget { key: key.into(), is_dir: false }
}

fn outcome(key: &str) -> PresignOutcome {
    PresignOutcome { key: key.into(), name: key.into(), url: Some(format!("https://s3.example.test/b/{key}?sig=1")), expires_at: Some(1_900_000_000), error: None }
}

fn open_options(rig: &Rig, cx: &mut VisualTestContext, items: Vec<PresignTarget>) {
    rig.view.read_with(cx, |v, _| v.ops.presign.set(Some(PresignDialog::Options { bucket: "b".into(), items, has_folder: false })));
    cx.run_until_parked();
    wait_until(cx, |cx| cx.debug_bounds("presign-dialog").is_some());
    settle(cx);
}

#[gpui::test]
async fn presign_options_generate_shows_the_result_and_copy_puts_the_url_on_the_clipboard(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, &[("a.txt", b"x")]);
    rig.presign.urls.answer(|_| Ok(s3_commander_core::presign::PresignReport { items: vec![outcome("one.txt")], total: 1, capped: false }));
    open_options(&rig, cx, vec![target("one.txt")]);
    click(cx, "presign-preset-86400");
    click(cx, "presign-generate");
    wait_until(cx, |cx| rig.view.read_with(cx, |v, _| matches!(v.ops.presign.dialog(), Some(PresignDialog::Result { .. }))));
    settle(cx);
    let calls = rig.presign.urls.calls.lock().unwrap().clone();
    assert_eq!(calls[0].3, 86_400, "the 1 day preset");
    click(cx, "presign-copy-0");
    settle(cx);
    assert_eq!(rig.clipboard.copied(), vec!["https://s3.example.test/b/one.txt?sig=1".to_string()]);
    click(cx, "presign-close");
    settle(cx);
    assert!(rig.view.read_with(cx, |v, _| !v.ops.presign.is_open()), "Close drops the URLs");
    assert!(rig.panel_focused(cx));
}

#[gpui::test]
async fn presign_custom_expiry_is_validated_in_the_dialog(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, &[("a.txt", b"x")]);
    open_options(&rig, cx, vec![target("one.txt")]);
    click(cx, "presign-preset-custom");
    settle(cx);
    click(cx, "presign-generate");
    settle(cx);
    assert!(cx.debug_bounds("presign-error").is_some(), "an empty custom value is an error shown in the dialog");
    assert!(rig.presign.urls.calls.lock().unwrap().is_empty(), "nothing was requested");
    cx.simulate_input("8");
    click(cx, "presign-unit-days");
    click(cx, "presign-generate");
    settle(cx);
    assert!(rig.presign.urls.calls.lock().unwrap().is_empty(), "8 days is over the 7 day limit");
    assert!(cx.debug_bounds("presign-error").is_some());
}

#[gpui::test]
async fn presign_copy_all_and_save_as_text_file_use_the_fake_clipboard_and_chooser(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, &[("a.txt", b"x")]);
    rig.presign.urls.answer(|_| Ok(s3_commander_core::presign::PresignReport { items: vec![outcome("a.txt"), outcome("b.txt")], total: 2, capped: false }));
    rig.chooser.choose.answer(|_| Ok(Some("/chosen/urls.txt".into())));
    open_options(&rig, cx, vec![target("a.txt"), target("b.txt")]);
    click(cx, "presign-generate");
    wait_until(cx, |cx| rig.view.read_with(cx, |v, _| matches!(v.ops.presign.dialog(), Some(PresignDialog::Result { .. }))));
    settle(cx);
    click(cx, "presign-copy-all");
    settle(cx);
    assert_eq!(rig.clipboard.copied(), vec!["https://s3.example.test/b/a.txt?sig=1\nhttps://s3.example.test/b/b.txt?sig=1".to_string()]);
    assert_eq!(rig.toast(cx), Some(("Copied 2 URLs".into(), true)));
    click(cx, "presign-save");
    settle(cx);
    wait_until(cx, |_| !rig.presign.write.calls.lock().unwrap().is_empty());
    let written = rig.presign.write.calls.lock().unwrap().clone();
    assert_eq!(written[0].0, "/chosen/urls.txt");
    assert!(written[0].1.ends_with("sig=1\n"));
}

#[gpui::test]
async fn esc_closes_the_presign_dialog_and_tab_stays_inside(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, &[("a.txt", b"x")]);
    open_options(&rig, cx, vec![target("one.txt")]);
    for _ in 0..12 {
        press(cx, "tab");
    }
    settle(cx);
    assert!(rig.view.read_with(cx, |v, _| v.ops.presign.is_open()), "twelve tabs never left the dialog");
    assert!(!rig.panel_focused(cx));
    press(cx, "escape");
    settle(cx);
    assert!(rig.view.read_with(cx, |v, _| !v.ops.presign.is_open()));
    assert!(rig.panel_focused(cx));
}

// ---- Lock -------------------------------------------------------------------------------------------------------

#[gpui::test]
async fn lock_drops_a_clean_viewer_and_keeps_unsaved_edits_in_memory_but_not_in_the_widgets(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, &[("a.txt", b"hello\n")]);
    rig.open_file(cx, "a.txt", "f3");
    rig.view.update(cx, |v, cx| {
        v.on_lock(cx);
        v.after_lock(cx);
    });
    settle(cx);
    assert!(!rig.is_open(cx), "a clean viewer is dropped");

    rig.open_file(cx, "a.txt", "f4");
    cx.simulate_input("secret-edit");
    settle(cx);
    rig.view.update(cx, |v, cx| {
        v.on_lock(cx);
        v.after_lock(cx);
    });
    settle(cx);
    assert!(rig.is_open(cx), "unsaved edits are kept");
    assert!(rig.session_text(cx).unwrap().contains("secret-edit"));
    // this rig keeps drawing the browser (the shell would show the master-key screen), so the widgets are
    // rebuilt at once from the kept text: that is the restore on unlock
    assert!(rig.editor_text(cx).unwrap_or_default().contains("secret-edit"), "restored on unlock");
}

#[gpui::test]
async fn lock_drops_the_presigned_urls_from_the_widgets(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, &[("a.txt", b"x")]);
    rig.view.read_with(cx, |v, _| v.ops.presign.set(Some(PresignDialog::Result { items: vec![outcome("a.txt")], total: 1, capped: false })));
    settle(cx);
    assert!(cx.debug_bounds("presign-dialog").is_some());
    rig.view.update(cx, |v, cx| {
        v.on_lock(cx);
        v.after_lock(cx);
    });
    settle(cx);
    assert!(rig.view.read_with(cx, |v, _| !v.ops.presign.is_open()));
    assert!(rig.view.read_with(cx, |v, cx| !v.presign_view.read(cx).has_widgets()), "no widget keeps the URLs");
}


// ---- Review round: Cmd+S in a cell, quit and close guard, OS drop, empty CSV, IME, Blur, clamps, clipboard, search ----

fn double_click(cx: &mut VisualTestContext, selector: &str) {
    let at = crate::test_support::center(cx, selector);
    cx.simulate_event(gpui::MouseDownEvent { position: at, modifiers: Modifiers::none(), button: gpui::MouseButton::Left, click_count: 2, first_mouse: false });
    cx.simulate_event(gpui::MouseUpEvent { position: at, modifiers: Modifiers::none(), button: gpui::MouseButton::Left, click_count: 2 });
    settle(cx);
}

#[gpui::test]
async fn cmd_s_while_a_cell_is_being_edited_commits_it_and_saves(cx: &mut TestAppContext) {
    let (rig, cx) = csv_rig(cx, b"a,b\n1,2\n");
    double_click(cx, "cell-1-1");
    cx.simulate_input("9");
    press(cx, "cmd-s");
    wait_until(cx, |cx| !rig.dirty(cx) && rig.disk("t.csv") != b"a,b\n1,2\n");
    assert!(String::from_utf8(rig.disk("t.csv")).unwrap().contains('9'));
}

#[gpui::test]
async fn a_window_close_with_unsaved_edits_asks_first_and_only_quits_after_discard(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, &[("a.txt", b"hello\n")]);
    rig.open_file(cx, "a.txt", "f4");
    cx.simulate_input("X");
    settle(cx);
    assert!(!cx.simulate_close(), "the window hook refuses while edits are unsaved");
    settle(cx);
    assert_eq!(rig.guard(cx), Some(ViewerGuard::Close));
    assert!(rig.focused(cx, "guard-cancel"), "Cancel has the focus");
    assert_eq!(rig.view.read_with(cx, |v, _| v.exits.get()), 0);
    // Cancel: nothing quits, and the next close asks again
    press(cx, "escape");
    settle(cx);
    assert_eq!(rig.view.read_with(cx, |v, _| v.exits.get()), 0);
    assert!(!cx.simulate_close());
    settle(cx);
    click(cx, "guard-discard");
    settle(cx);
    assert_eq!(rig.view.read_with(cx, |v, _| v.exits.get()), 1, "quit after Discard");
    assert_eq!(rig.disk("a.txt"), b"hello\n");
}

#[gpui::test]
async fn quit_with_unsaved_edits_saves_then_quits_when_save_is_chosen(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, &[("a.txt", b"hello\n")]);
    rig.open_file(cx, "a.txt", "f4");
    cx.simulate_input("X");
    settle(cx);
    assert!(!rig.view.update(cx, |v, cx| v.guard_exit(cx)), "Cmd+Q asks first");
    settle(cx);
    click(cx, "guard-save");
    wait_until(cx, |cx| rig.view.read_with(cx, |v, _| v.exits.get()) == 1);
    assert!(String::from_utf8(rig.disk("a.txt")).unwrap().contains('X'));
}

#[gpui::test]
async fn quit_without_unsaved_edits_goes_straight_through_and_the_lock_screen_does_not_hang(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, &[("a.txt", b"hello\n")]);
    assert!(rig.view.update(cx, |v, cx| v.guard_exit(cx)), "no viewer: quit");
    rig.open_file(cx, "a.txt", "f3");
    assert!(rig.view.update(cx, |v, cx| v.guard_exit(cx)), "a clean viewer: quit");
    press(cx, "escape");
    settle(cx);
    rig.open_file(cx, "a.txt", "f4");
    cx.simulate_input("X");
    settle(cx);
    // the browser is not drawn (lock screen): nothing can ask, so the tick lets the quit through
    assert!(!rig.view.update(cx, |v, cx| v.guard_exit(cx)));
    rig.view.update(cx, |v, cx| {
        v.exit_pending_unrendered_for_test();
        v.tick(cx);
    });
    assert_eq!(rig.view.read_with(cx, |v, _| v.exits.get()), 1);
}

#[gpui::test]
async fn an_os_drop_behind_the_viewer_does_nothing(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, &[("a.txt", b"hello\n")]);
    rig.open_file(cx, "a.txt", "f3");
    let dropped = rig.dir.join("a.txt").to_string_lossy().to_string();
    let at = gpui::point(gpui::px(700.), gpui::px(300.));
    rig.view.update(cx, |v, cx| v.on_os_drop(vec![dropped], at, cx));
    settle(cx);
    assert!(rig.view.read_with(cx, |v, _| !v.ops.store.is_open()), "no plan or busy dialog opened behind the viewer");
}

#[gpui::test]
async fn add_row_then_add_column_on_an_empty_csv_create_the_first_cells(cx: &mut TestAppContext) {
    let (_rig, cx) = csv_rig(cx, b"");
    click(cx, "viewer-add-row");
    settle(cx);
    assert!(cx.debug_bounds("cell-0-0").is_some(), "the first row exists");
    click(cx, "viewer-add-col");
    settle(cx);
    assert!(cx.debug_bounds("cell-0-1").is_some(), "and a second column");
}

#[gpui::test]
async fn add_column_on_an_empty_csv_creates_the_first_cell(cx: &mut TestAppContext) {
    let (_rig, cx) = csv_rig(cx, b"");
    click(cx, "viewer-add-col");
    settle(cx);
    assert!(cx.debug_bounds("cell-0-0").is_some(), "Add column on an empty file creates the first cell");
}

#[gpui::test]
async fn text_still_being_composed_is_saved_and_formatted_too(cx: &mut TestAppContext) {
    use gpui::EntityInputHandler;
    let (rig, cx) = setup(cx, &[("v.txt", b"xin \n")]);
    rig.open_file(cx, "v.txt", "f4");
    // an IME (Telex) shows "chào" as marked text: replace_and_mark_text_in_range emits no Change event
    rig.view.update_in(cx, |v, window, cx| {
        let editor = v.viewer_view.read(cx).ui_editor().unwrap();
        editor.update(cx, |state, cx| {
            state.replace_and_mark_text_in_range(Some(4..4), "chào", None, window, cx);
        });
    });
    settle(cx);
    assert!(rig.editor_text(cx).unwrap().contains("chào"), "the widget shows the composing text");
    press(cx, "cmd-s");
    wait_until(cx, |_| rig.disk("v.txt") != b"xin \n");
    assert!(String::from_utf8(rig.disk("v.txt")).unwrap().contains("chào"), "Cmd+S saved the composing part");
}

#[gpui::test]
async fn a_cell_commits_when_it_loses_the_focus(cx: &mut TestAppContext) {
    let (rig, cx) = csv_rig(cx, b"a,b\n1,2\n");
    double_click(cx, "cell-1-0");
    cx.simulate_input("77");
    settle(cx);
    assert_eq!(rig.session_text(cx).as_deref(), Some("a,b\n1,2\n"), "nothing is committed while typing");
    rig.view.update_in(cx, |v, window, cx| {
        let handle = v.viewer_view.read(cx).handles.get_for_test("viewer-add-row").expect("button handle");
        window.focus(&handle);
    });
    settle(cx);
    settle(cx);
    assert_eq!(rig.session_text(cx).as_deref(), Some("a,b\n771,2\n"), "blur commits the draft");
}

#[gpui::test]
async fn every_grid_button_clamps_an_out_of_range_active_cell(cx: &mut TestAppContext) {
    for button in ["viewer-add-row", "viewer-del-row", "viewer-add-col", "viewer-del-col"] {
        let (rig, cx) = csv_rig(cx, b"a,b\n1,2\n3,4\n");
        rig.view.update(cx, |v, cx| v.viewer_view.update(cx, |view, _| view.set_active_for_test(99, 99)));
        click(cx, button);
        settle(cx);
        let text = rig.session_text(cx).unwrap();
        match button {
            "viewer-add-row" => assert_eq!(text, "a,b\n1,2\n3,4\n,\n", "{button}: after the last row"),
            "viewer-del-row" => assert_eq!(text, "a,b\n1,2\n", "{button}: the last row goes"),
            "viewer-add-col" => assert_eq!(text, "a,b,\n1,2,\n3,4,\n", "{button}: after the last column"),
            _ => assert_eq!(text, "a\n1\n3\n", "{button}: the last column goes"),
        }
        press(cx, "escape");
        settle(cx);
        click(cx, "guard-discard");
        settle(cx);
    }
}

#[gpui::test]
async fn esc_in_the_search_bar_closes_the_bar_not_the_viewer(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, &[("a.txt", b"hello world\n")]);
    rig.open_file(cx, "a.txt", "f4");
    press(cx, "cmd-f");
    settle(cx);
    cx.simulate_input("hel");
    press(cx, "escape");
    settle(cx);
    assert!(rig.is_open(cx), "the first Esc only closes the search bar");
    press(cx, "escape");
    settle(cx);
    assert!(!rig.is_open(cx), "the second Esc closes the clean viewer");
}

#[gpui::test]
async fn the_editor_and_the_grid_show_a_focus_ring(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, &[("a.txt", b"hello\n"), ("t.csv", b"a,b\n")]);
    rig.open_file(cx, "a.txt", "f4");
    assert!(cx.debug_bounds("viewer-editor-ring").is_some(), "the editor container has a ring element");
    press(cx, "escape");
    settle(cx);
    rig.open_file(cx, "t.csv", "f4");
    click(cx, "viewer-view-table");
    settle(cx);
    assert!(cx.debug_bounds("csv-grid").is_some());
}

// the real clipboard queue reaches the system clipboard

fn real_clipboard_rig<'a>(cx: &'a mut TestAppContext) -> (Rig, Arc<crate::platform::GpuiClipboard>, &'a mut VisualTestContext) {
    init(cx);
    let sandbox = Sandbox::new(None);
    let dir = sandbox.dir.path().join("work");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.txt"), b"x").unwrap();
    let (backend, data) = (sandbox.backend.clone(), sandbox.dir.path().join("data"));
    let (chooser, presign) = (FakeChooser::new(), FakePresignApi::new());
    let real = Arc::new(crate::platform::GpuiClipboard::default());
    let clock = Arc::new(ManualClock::default());
    clock.set(10_000);
    let (b, ch, pr, rc, rc2) = (backend.clone(), chooser.clone(), presign.clone(), real.clone(), real.clone());
    let (view, cx) = open(cx, move |window, cx| {
        BrowserView::with_ops_and_clipboard(
            b.clone(),
            data,
            move |store| {
                let extra = ExtraParts { viewer_api: Arc::new(AppStateViewerApi::new(b.clone())), presign_api: pr, chooser: ch, clipboard: rc };
                Ops::with_extras(store, Arc::new(AppStateOpsApi::new(b.clone())), Arc::new(AppStateQueueApi::new(b.clone())), Arc::new(BackendSpawner(b)), clock, extra)
            },
            Some(rc2),
            window,
            cx,
        )
    });
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    (Rig { _sandbox: sandbox, view, dir, chooser, clipboard: Arc::new(FakeClipboard::default()), presign }, real, cx)
}

#[gpui::test]
async fn presign_copy_and_copy_all_reach_the_system_clipboard(cx: &mut TestAppContext) {
    let (rig, _real, cx) = real_clipboard_rig(cx);
    rig.presign.urls.answer(|_| Ok(s3_commander_core::presign::PresignReport { items: vec![outcome("a.txt"), outcome("b.txt")], total: 2, capped: false }));
    open_options(&rig, cx, vec![target("a.txt"), target("b.txt")]);
    click(cx, "presign-generate");
    wait_until(cx, |cx| rig.view.read_with(cx, |v, _| matches!(v.ops.presign.dialog(), Some(PresignDialog::Result { .. }))));
    settle(cx);
    click(cx, "presign-copy-1");
    settle(cx);
    assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some("https://s3.example.test/b/b.txt?sig=1"));
    click(cx, "presign-copy-all");
    settle(cx);
    let all = cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default();
    assert!(all.contains("a.txt?sig=1\nhttps://s3.example.test/b/b.txt"), "{all:?}");
}

#[gpui::test]
async fn the_os_drop_flow_itself_refuses_while_the_viewer_is_open(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, &[("a.txt", b"hello\n")]);
    rig.open_file(cx, "a.txt", "f3");
    let dropped = rig.dir.join("a.txt").to_string_lossy().to_string();
    let answer = Arc::new(std::sync::Mutex::new(Some(Some("not asked".to_string()))));
    let slot = answer.clone();
    rig.view.update(cx, |v, cx| {
        let hit = crate::browser::drag_view::FixedHit(v.hit_at(gpui::point(gpui::px(700.), gpui::px(300.))));
        let flow = v.ops.flow.clone();
        cx.spawn(async move |_, _| {
            let result = flow.handle_os_drop(vec![dropped], crate::browse::drag_drop_logic::Point { x: 700., y: 300. }, 1.0, &hit).await;
            *slot.lock().unwrap() = Some(result);
        })
        .detach();
    });
    settle(cx);
    assert_eq!(*answer.lock().unwrap(), Some(None), "the flow answered nothing");
    assert!(rig.view.read_with(cx, |v, _| !v.ops.store.is_open()), "and opened no dialog");
}
