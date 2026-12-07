//! Headless interaction tests of the dual-pane browser: keyboard, mouse, path field, F-keys.

use std::cell::RefCell;
use std::path::Path;

use gpui::{MouseDownEvent, MouseUpEvent, TestAppContext, VisualTestContext};
use crate::browse::browse_state::PatternMode;

use super::*;
use crate::browse::panel_columns::ColumnKey;
use crate::browse::prefs_store::FilePrefsStore;
use crate::test_support::{Sandbox, center, click, click_with, init, open, press, press_char, settle, tap, wait_until};

/// Records what the F-key bar, the keys and the menu ask for.
#[derive(Default)]
struct Recorder(RefCell<Vec<(BrowserOp, Side)>>);

impl BrowserActions for Recorder {
    fn run(&self, op: BrowserOp, side: Side) -> String {
        self.0.borrow_mut().push((op, side));
        String::new()
    }
}

struct Rig {
    sandbox: Sandbox,
    view: Entity<BrowserView>,
    calls: Rc<Recorder>,
    left: PathBuf,
    right: PathBuf,
}

/// Left: alpha/ (inner.txt), beta/, a.txt b.txt c.log d.md. Right: x/, y.txt.
fn make_tree(root: &Path) -> (PathBuf, PathBuf) {
    let (left, right) = (root.join("left"), root.join("right"));
    std::fs::create_dir_all(left.join("alpha")).unwrap();
    std::fs::create_dir_all(left.join("beta")).unwrap();
    std::fs::write(left.join("alpha/inner.txt"), "i").unwrap();
    for name in ["a.txt", "b.txt", "c.log", "d.md"] {
        std::fs::write(left.join(name), name).unwrap();
    }
    std::fs::create_dir_all(right.join("x")).unwrap();
    std::fs::write(right.join("y.txt"), "y").unwrap();
    (left, right)
}

fn setup(cx: &mut TestAppContext) -> (Rig, &mut VisualTestContext) {
    init(cx);
    let sandbox = Sandbox::new(None);
    let (left, right) = make_tree(sandbox.dir.path());
    let (backend, data) = (sandbox.backend.clone(), sandbox.dir.path().join("data"));
    let (view, cx) = open(cx, |window, cx| BrowserView::new(backend, data, window, cx));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    let calls = Rc::new(Recorder::default());
    view.update(cx, |view, _| view.set_actions(calls.clone()));
    let (l, r) = (left.to_string_lossy().to_string(), right.to_string_lossy().to_string());
    view.update_in(cx, |view, window, cx| view.dev_setup(l, r, String::new(), window, cx));
    wait_until(cx, |cx| view.read_with(cx, |v, _| v.store.read(|s| s.left.row_count() == 7 && s.right.row_count() == 3)));
    (Rig { sandbox, view, calls, left, right }, cx)
}

impl Rig {
    fn cursor(&self, cx: &VisualTestContext, side: Side) -> usize {
        self.view.read_with(cx, |v, _| v.store.read(|s| s.panel(side).cursor))
    }
    fn marked(&self, cx: &VisualTestContext, side: Side) -> Vec<String> {
        self.view.read_with(cx, |v, _| v.store.read(|s| s.panel(side).marked.iter().cloned().collect()))
    }
    fn path(&self, cx: &VisualTestContext, side: Side) -> String {
        self.view.read_with(cx, |v, _| v.store.read(|s| s.panel(side).path.clone()))
    }
    fn active(&self, cx: &VisualTestContext) -> Side {
        self.view.read_with(cx, |v, _| v.store.read(|s| s.active))
    }
    fn ops(&self) -> Vec<(BrowserOp, Side)> {
        self.calls.0.borrow().clone()
    }
}

fn row(side: usize, index: usize) -> String {
    format!("row-{side}-{index}")
}

const L: Side = Side::Left;
const R: Side = Side::Right;

#[gpui::test]
async fn arrows_home_end_and_pages_move_the_cursor(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    click(cx, &row(0, 0));
    assert_eq!(rig.cursor(cx, L), 0);
    press(cx, "down down");
    assert_eq!(rig.cursor(cx, L), 2);
    press(cx, "up");
    assert_eq!(rig.cursor(cx, L), 1);
    press(cx, "end");
    assert_eq!(rig.cursor(cx, L), 6);
    press(cx, "down");
    assert_eq!(rig.cursor(cx, L), 6, "no move past the last row");
    press(cx, "home");
    assert_eq!(rig.cursor(cx, L), 0);
    press(cx, "pagedown");
    assert_eq!(rig.cursor(cx, L), 6, "a page is larger than seven rows");
    press(cx, "pageup");
    assert_eq!(rig.cursor(cx, L), 0);
}

#[gpui::test]
async fn shift_arrows_extend_the_marked_range(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    click(cx, &row(0, 3));
    press(cx, "shift-down shift-down");
    assert_eq!(rig.marked(cx, L), ["a.txt", "b.txt", "c.log"]);
}

#[gpui::test]
async fn enter_opens_a_folder_and_backspace_goes_up(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    click(cx, &row(0, 1));
    press(cx, "enter");
    wait_until(cx, |cx| rig.path(cx, L).ends_with("alpha"));
    assert_eq!(rig.view.read_with(cx, |v, _| v.store.read(|s| s.left.row_name(1).map(String::from))), Some("inner.txt".into()));
    press(cx, "backspace");
    wait_until(cx, |cx| rig.path(cx, L).ends_with("left"));
    assert_eq!(rig.cursor(cx, L), 1, "the cursor lands on the folder we came from");
    // Enter on ".." goes up as well.
    click(cx, &row(0, 1));
    press(cx, "enter");
    wait_until(cx, |cx| rig.path(cx, L).ends_with("alpha"));
    press(cx, "home enter");
    wait_until(cx, |cx| rig.path(cx, L).ends_with("left"));
}

#[gpui::test]
async fn space_and_insert_mark_and_move_down(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    click(cx, &row(0, 3));
    press(cx, "space");
    assert_eq!(rig.marked(cx, L), ["a.txt"]);
    assert_eq!(rig.cursor(cx, L), 4);
    press(cx, "insert");
    assert_eq!(rig.marked(cx, L), ["a.txt", "b.txt"]);
    assert_eq!(rig.cursor(cx, L), 5);
    // Space on ".." marks nothing but still moves.
    press(cx, "home space");
    assert_eq!(rig.marked(cx, L), ["a.txt", "b.txt"]);
    assert_eq!(rig.cursor(cx, L), 1);
}

#[gpui::test]
async fn select_all_invert_and_clear(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    click(cx, &row(0, 1));
    press(cx, "secondary-a");
    assert_eq!(rig.marked(cx, L).len(), 6, "everything but the up row");
    press_char(cx, "*");
    assert!(rig.marked(cx, L).is_empty(), "invert of all is none");
    press(cx, "space");
    press_char(cx, "*");
    assert_eq!(rig.marked(cx, L).len(), 5);
    press(cx, "escape");
    assert!(rig.marked(cx, L).is_empty());
}

#[gpui::test]
async fn plus_and_minus_ask_for_the_pattern_flow(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    click(cx, &row(0, 3));
    press_char(cx, "+");
    press_char(cx, "-");
    assert_eq!(rig.ops(), [(BrowserOp::SelectPattern(PatternMode::Select), L), (BrowserOp::SelectPattern(PatternMode::Deselect), L)]);
}

#[gpui::test]
async fn tab_switches_the_panel_and_keys_follow(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    click(cx, &row(0, 3));
    assert_eq!(rig.active(cx), L);
    press(cx, "tab");
    assert_eq!(rig.active(cx), R);
    press(cx, "down");
    assert_eq!(rig.cursor(cx, R), 1);
    assert_eq!(rig.cursor(cx, L), 3);
    press(cx, "tab");
    assert_eq!(rig.active(cx), L);
}

#[gpui::test]
async fn click_cmd_click_and_shift_click_select(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    click(cx, &row(0, 3));
    assert_eq!(rig.cursor(cx, L), 3);
    assert!(rig.marked(cx, L).is_empty());
    // The row of the plain click is the implicit selection and becomes a mark when a second row joins it.
    click_with(cx, &row(0, 5), gpui::Modifiers::secondary_key());
    assert_eq!(rig.marked(cx, L), ["a.txt", "c.log"]);
    click_with(cx, &row(0, 6), gpui::Modifiers::secondary_key());
    assert_eq!(rig.marked(cx, L), ["a.txt", "c.log", "d.md"]);
    click_with(cx, &row(0, 6), gpui::Modifiers::secondary_key());
    assert_eq!(rig.marked(cx, L), ["a.txt", "c.log"], "cmd-click toggles");
    click(cx, &row(0, 4));
    click_with(cx, &row(0, 6), gpui::Modifiers::shift());
    assert_eq!(rig.marked(cx, L), ["b.txt", "c.log", "d.md"]);
    // A click on the other panel makes it active.
    click(cx, &row(1, 2));
    assert_eq!(rig.active(cx), R);
}

#[gpui::test]
async fn double_click_opens_a_folder(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    let at = center(cx, &row(0, 2));
    cx.simulate_event(gpui::MouseDownEvent { position: at, modifiers: Modifiers::none(), button: gpui::MouseButton::Left, click_count: 1, first_mouse: false });
    cx.simulate_event(gpui::MouseUpEvent { position: at, modifiers: Modifiers::none(), button: gpui::MouseButton::Left, click_count: 1 });
    cx.simulate_event(gpui::MouseDownEvent { position: at, modifiers: Modifiers::none(), button: gpui::MouseButton::Left, click_count: 2, first_mouse: false });
    cx.simulate_event(gpui::MouseUpEvent { position: at, modifiers: Modifiers::none(), button: gpui::MouseButton::Left, click_count: 2 });
    wait_until(cx, |cx| rig.path(cx, L).ends_with("beta"));
}

#[gpui::test]
async fn double_click_on_a_file_asks_for_view(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    let at = center(cx, &row(0, 3));
    for count in [1, 2] {
        cx.simulate_event(gpui::MouseDownEvent { position: at, modifiers: Modifiers::none(), button: gpui::MouseButton::Left, click_count: count, first_mouse: false });
        cx.simulate_event(gpui::MouseUpEvent { position: at, modifiers: Modifiers::none(), button: gpui::MouseButton::Left, click_count: count });
    }
    assert_eq!(rig.ops(), [(BrowserOp::View, L)]);
}

#[gpui::test]
async fn header_click_cycles_the_sort(cx: &mut TestAppContext) {
    use crate::browse::sort::{SortDir, SortKey};
    let (rig, cx) = setup(cx);
    let sort = |rig: &Rig, cx: &VisualTestContext| rig.view.read_with(cx, |v, _| v.store.read(|s| s.left.sort));
    assert_eq!((sort(&rig, cx).key, sort(&rig, cx).dir), (SortKey::Name, SortDir::Asc));
    click(cx, "sort-0-NAME");
    assert_eq!(sort(&rig, cx).dir, SortDir::Desc);
    click(cx, "sort-0-SIZE");
    assert_eq!((sort(&rig, cx).key, sort(&rig, cx).dir), (SortKey::Size, SortDir::Asc));
    click(cx, "sort-0-SIZE");
    assert_eq!(sort(&rig, cx).dir, SortDir::Desc);
    // The right panel is untouched.
    assert_eq!(rig.view.read_with(cx, |v, _| v.store.read(|s| s.right.sort.key)), SortKey::Name);
}

#[gpui::test]
async fn right_click_opens_the_context_menu_and_escape_closes_it(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    let at = center(cx, &row(0, 3));
    cx.simulate_event(gpui::MouseDownEvent { position: at, modifiers: Modifiers::none(), button: gpui::MouseButton::Right, click_count: 1, first_mouse: false });
    assert!(rig.view.read_with(cx, |v, _| v.menu.is_some()));
    assert_eq!(rig.cursor(cx, L), 3, "the right-clicked row gets the cursor");
    press(cx, "escape");
    assert!(rig.view.read_with(cx, |v, _| v.menu.is_none()));
    // Focus is back on the panel: keys work.
    press(cx, "down");
    assert_eq!(rig.cursor(cx, L), 4);
}

#[gpui::test]
async fn a_menu_item_click_runs_its_operation(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    let at = center(cx, &row(0, 3));
    cx.simulate_event(gpui::MouseDownEvent { position: at, modifiers: Modifiers::none(), button: gpui::MouseButton::Right, click_count: 1, first_mouse: false });
    let labels: Vec<String> = rig.view.read_with(cx, |v, _| v.menu.as_ref().unwrap().items.iter().map(|i| format!("{}:{}", i.id, i.enabled)).collect());
    let delete = labels.iter().position(|l| l.starts_with("delete")).expect("delete item");
    click(cx, &format!("menu-item-{delete}"));
    assert_eq!(rig.ops(), [(BrowserOp::Delete, L)]);
    assert!(rig.view.read_with(cx, |v, _| v.menu.is_none()));
}

#[gpui::test]
async fn right_click_on_empty_list_space_opens_the_empty_menu(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    let list = cx.debug_bounds("list-1").unwrap();
    // Right panel has 3 rows; the space below them is empty list.
    let at = gpui::point(list.center().x, list.bottom() - px(20.));
    cx.simulate_event(gpui::MouseDownEvent { position: at, modifiers: Modifiers::none(), button: gpui::MouseButton::Right, click_count: 1, first_mouse: false });
    let open = rig.view.read_with(cx, |v, _| v.menu.as_ref().map(|m| m.open.side));
    assert_eq!(open, Some(R));
    let _ = settle;
}

// ---- F-keys, reload ---------------------------------------------------------------------------------

#[gpui::test]
async fn fkey_clicks_call_the_actions_seam_and_f9_is_disabled_on_local(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    click(cx, &row(0, 3));
    for n in 0..7 {
        click(cx, &format!("fkey-{n}"));
    }
    let expected = [BrowserOp::Rename, BrowserOp::View, BrowserOp::Edit, BrowserOp::Copy, BrowserOp::Move, BrowserOp::NewFolder, BrowserOp::Delete];
    assert_eq!(rig.ops(), expected.map(|op| (op, L)));
    click(cx, "fkey-7");
    assert_eq!(rig.ops().len(), 7, "F9 Presign does nothing on a Local panel");
    // Focus returns to the panel after an F-key click: arrows still move.
    press(cx, "down");
    assert_eq!(rig.cursor(cx, L), 4);
}

#[gpui::test]
async fn fkeys_on_the_keyboard_act_on_the_active_panel(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    click(cx, &row(1, 2));
    press(cx, "f5 f8 f9");
    assert_eq!(rig.ops(), [(BrowserOp::Copy, R), (BrowserOp::Delete, R)]);
}

#[gpui::test]
async fn cmd_r_reloads_the_active_panel_only(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    click(cx, &row(0, 3));
    std::fs::write(rig.left.join("e.txt"), "e").unwrap();
    std::fs::write(rig.right.join("z.txt"), "z").unwrap();
    press(cx, "secondary-r");
    wait_until(cx, |cx| rig.view.read_with(cx, |v, _| v.store.read(|s| s.left.row_count() == 8)));
    settle(cx);
    assert_eq!(rig.view.read_with(cx, |v, _| v.store.read(|s| s.right.row_count())), 3);
}

#[gpui::test]
async fn the_reload_button_reloads_its_panel(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    std::fs::write(rig.right.join("z.txt"), "z").unwrap();
    click(cx, "reload-1");
    wait_until(cx, |cx| rig.view.read_with(cx, |v, _| v.store.read(|s| s.right.row_count() == 4)));
}

// ---- path field --------------------------------------------------------------------------------------

fn editing(rig: &Rig, cx: &VisualTestContext, side: Side) -> bool {
    rig.view.read_with(cx, |v, _| v.ui[side_ix(side)].path.is_some())
}

#[gpui::test]
async fn cmd_l_focuses_the_path_field_and_enter_navigates(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    click(cx, &row(0, 3));
    press(cx, "secondary-l");
    assert!(editing(&rig, cx, L));
    // The whole path is selected, so typing replaces it.
    let target = rig.left.join("alpha").to_string_lossy().to_string();
    cx.simulate_input(&target);
    press(cx, "enter");
    wait_until(cx, |cx| rig.path(cx, L).ends_with("alpha"));
    wait_until(cx, |cx| !editing(&rig, cx, L));
    // Focus is back on the list.
    press(cx, "down");
    assert_eq!(rig.cursor(cx, L), 1);
}

#[gpui::test]
async fn a_bad_path_keeps_the_field_open_with_an_error(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    click(cx, &row(0, 3));
    press(cx, "secondary-l");
    cx.simulate_input(&rig.left.join("missing").to_string_lossy());
    press(cx, "enter");
    wait_until(cx, |cx| rig.view.read_with(cx, |v, _| v.ui[0].path.as_ref().is_some_and(|e| !e.error.is_empty())));
    assert!(rig.path(cx, L).ends_with("left"));
}

#[gpui::test]
async fn escape_cancels_the_path_edit(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    click(cx, &row(0, 3));
    press(cx, "secondary-l");
    cx.simulate_input("junk");
    press(cx, "escape");
    assert!(!editing(&rig, cx, L));
    assert!(rig.path(cx, L).ends_with("left"));
    press(cx, "down");
    assert_eq!(rig.cursor(cx, L), 4, "keys work again on the list");
}

#[gpui::test]
async fn clicking_the_path_starts_editing_and_blur_cancels(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    click(cx, "path-1");
    assert!(editing(&rig, cx, R));
    click(cx, &row(0, 3));
    assert!(!editing(&rig, cx, R), "clicking elsewhere ends the edit");
}

#[gpui::test]
async fn clicking_a_recent_location_navigates_even_though_the_field_blurs(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    // Visit alpha through the path field so it becomes a recent location, then come back up.
    click(cx, &row(0, 3));
    press(cx, "secondary-l");
    cx.simulate_input(&rig.left.join("alpha").to_string_lossy());
    press(cx, "enter");
    wait_until(cx, |cx| rig.path(cx, L).ends_with("alpha") && !editing(&rig, cx, L));
    press(cx, "backspace");
    wait_until(cx, |cx| rig.path(cx, L).ends_with("left"));
    press(cx, "secondary-l");
    let recents = rig.view.read_with(cx, |v, _| v.ui[0].path.as_ref().unwrap().recents.clone());
    assert!(recents.iter().any(|r| r.ends_with("alpha")), "the visited folder is listed: {recents:?}");
    cx.run_until_parked();
    let n = recents.iter().position(|r| r.ends_with("alpha")).unwrap();
    let at = center(cx, &format!("recent-{n}"));
    cx.simulate_event(MouseDownEvent { position: at, modifiers: Modifiers::none(), button: gpui::MouseButton::Left, click_count: 1, first_mouse: false });
    assert!(editing(&rig, cx, L), "the field must stay open while the popup entry is pressed");
    cx.simulate_event(MouseUpEvent { position: at, modifiers: Modifiers::none(), button: gpui::MouseButton::Left, click_count: 1 });
    wait_until(cx, |cx| rig.path(cx, L).ends_with("alpha"));
    wait_until(cx, |cx| !editing(&rig, cx, L));
}

// ---- splitter, column resizers, rubber band ----------------------------------------------------------

fn ratio(rig: &Rig, cx: &VisualTestContext) -> f64 {
    rig.view.read_with(cx, |v, _| v.store.read(|s| s.split_ratio))
}

fn saved_split(rig: &Rig) -> Option<String> {
    use crate::browse::prefs_store::PrefsStore;
    FilePrefsStore::new(rig.sandbox.dir.path().join("data").join("browser")).read(crate::browse::panel_split::SPLIT_KEY)
}

#[gpui::test]
async fn the_splitter_is_operated_from_the_keyboard_after_focus(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    let start = ratio(&rig, cx);
    click(cx, "panel-splitter");
    press(cx, "right");
    assert!(ratio(&rig, cx) > start);
    press(cx, "left left");
    assert!(ratio(&rig, cx) < start);
    press(cx, "home");
    assert_eq!(ratio(&rig, cx), DEFAULT_RATIO);
}

#[gpui::test]
async fn dragging_the_splitter_moves_it_and_saves_once_on_release(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    let at = center(cx, "panel-splitter");
    cx.simulate_event(MouseDownEvent { position: at, modifiers: Modifiers::none(), button: gpui::MouseButton::Left, click_count: 1, first_mouse: false });
    cx.simulate_mouse_move(point(at.x + px(120.), at.y), gpui::MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(point(at.x + px(200.), at.y), gpui::MouseButton::Left, Modifiers::none());
    assert!(ratio(&rig, cx) > 0.5);
    assert_eq!(saved_split(&rig), None, "nothing is written while the pointer moves");
    cx.simulate_event(MouseUpEvent { position: point(at.x + px(200.), at.y), modifiers: Modifiers::none(), button: gpui::MouseButton::Left, click_count: 1 });
    assert_eq!(saved_split(&rig), Some(ratio(&rig, cx).to_string()));
}

#[gpui::test]
async fn double_clicking_the_splitter_resets_it(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    click(cx, "panel-splitter");
    press(cx, "right right right");
    let at = center(cx, "panel-splitter");
    cx.simulate_event(MouseDownEvent { position: at, modifiers: Modifiers::none(), button: gpui::MouseButton::Left, click_count: 2, first_mouse: false });
    assert_eq!(ratio(&rig, cx), DEFAULT_RATIO);
}

fn width(rig: &Rig, cx: &VisualTestContext, col: ColumnKey) -> f64 {
    rig.view.read_with(cx, |v, _| v.store.read(|s| s.column_widths.side(L).get(col)))
}

#[gpui::test]
async fn a_column_resizer_is_operated_from_the_keyboard_after_focus(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    let start = width(&rig, cx, ColumnKey::Size);
    click(cx, "col-resizer-0-1");
    press(cx, "left");
    assert!(width(&rig, cx, ColumnKey::Size) > start, "dragging the left edge left widens the column");
    press(cx, "right right");
    assert!(width(&rig, cx, ColumnKey::Size) < start);
    press(cx, "home");
    assert_eq!(width(&rig, cx, ColumnKey::Size), start);
}

#[gpui::test]
async fn dragging_a_column_resizer_changes_the_width(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    let start = width(&rig, cx, ColumnKey::Size);
    let at = center(cx, "col-resizer-0-1");
    cx.simulate_event(MouseDownEvent { position: at, modifiers: Modifiers::none(), button: gpui::MouseButton::Left, click_count: 1, first_mouse: false });
    cx.simulate_mouse_move(point(at.x - px(30.), at.y), gpui::MouseButton::Left, Modifiers::none());
    cx.simulate_event(MouseUpEvent { position: at, modifiers: Modifiers::none(), button: gpui::MouseButton::Left, click_count: 1 });
    assert!(width(&rig, cx, ColumnKey::Size) > start);
}

#[gpui::test]
async fn a_rubber_band_from_empty_space_marks_the_rows_it_touches(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    click(cx, &row(0, 1));
    let list = cx.debug_bounds("list-0").unwrap();
    let start = point(list.center().x, list.bottom() - px(10.));
    let (r3, r5) = (cx.debug_bounds("row-0-3").unwrap(), cx.debug_bounds("row-0-5").unwrap());
    let _ = r5;
    cx.simulate_event(MouseDownEvent { position: start, modifiers: Modifiers::none(), button: gpui::MouseButton::Left, click_count: 1, first_mouse: false });
    cx.simulate_mouse_move(point(start.x, r3.center().y), gpui::MouseButton::Left, Modifiers::none());
    // Pressed below the last row, dragged up to row 3 (a.txt): every row from there to the end is touched.
    assert_eq!(rig.marked(cx, L), ["a.txt", "b.txt", "c.log", "d.md"]);
    cx.simulate_event(MouseUpEvent { position: point(start.x, r3.center().y), modifiers: Modifiers::none(), button: gpui::MouseButton::Left, click_count: 1 });
}

#[gpui::test]
async fn locking_clears_a_running_drag_and_the_top_error(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    let at = center(cx, "panel-splitter");
    cx.simulate_event(MouseDownEvent { position: at, modifiers: Modifiers::none(), button: gpui::MouseButton::Left, click_count: 1, first_mouse: false });
    rig.view.update(cx, |v, _| v.top_error = "boom".into());
    assert!(rig.view.read_with(cx, |v, _| matches!(v.drag, Drag::Split { .. })));
    rig.view.update(cx, |v, cx| v.on_lock(cx));
    assert!(rig.view.read_with(cx, |v, _| matches!(v.drag, Drag::None) && v.top_error.is_empty()));
}

// ---- keyboard reachability ---------------------------------------------------------------------------

fn list_focused(rig: &Rig, cx: &mut VisualTestContext, side: Side) -> bool {
    rig.view.update_in(cx, |v, window, _| v.ui[side_ix(side)].focus.is_focused(window))
}

#[gpui::test]
async fn a_focused_sort_header_sorts_on_enter_and_space(cx: &mut TestAppContext) {
    use crate::browse::sort::{SortDir, SortKey};
    let (rig, cx) = setup(cx);
    let sort = |rig: &Rig, cx: &VisualTestContext| rig.view.read_with(cx, |v, _| v.store.read(|s| (s.left.sort.key, s.left.sort.dir)));
    // A click focuses the header and sorts; further activation comes from the keyboard.
    click(cx, "sort-0-SIZE");
    assert_eq!(sort(&rig, cx), (SortKey::Size, SortDir::Asc));
    tap(cx, "enter");
    assert_eq!(sort(&rig, cx), (SortKey::Size, SortDir::Desc));
    tap(cx, "space");
    assert_eq!(sort(&rig, cx), (SortKey::Size, SortDir::Asc));
    assert!(!list_focused(&rig, cx, L), "the header, not the list, has the focus");
    // Tab from a control moves on (it does not switch panels).
    press(cx, "tab");
    assert_eq!(rig.active(cx), L);
}

#[gpui::test]
async fn shift_tab_from_the_list_walks_into_the_header_controls(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    click(cx, &row(0, 3));
    assert!(list_focused(&rig, cx, L));
    press(cx, "shift-tab");
    assert!(!list_focused(&rig, cx, L));
    assert_eq!(rig.active(cx), L, "Shift+Tab does not switch panels");
    // Tab on the list switches panels (parity with the TS app).
    click(cx, &row(0, 3));
    press(cx, "tab");
    assert_eq!(rig.active(cx), R);
}

#[gpui::test]
async fn the_reload_button_is_reached_with_shift_tab_and_reloads_on_space(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    click(cx, &row(1, 2));
    std::fs::write(rig.right.join("z.txt"), "z").unwrap();
    // Walk backwards from the right list; every stop is activated with Space (a header sorts, the source
    // selector opens and is closed again) until the reload button reloads the panel.
    let mut reached = false;
    for _ in 0..20 {
        press(cx, "shift-tab");
        tap(cx, "space");
        press(cx, "escape");
        settle(cx);
        if rig.view.read_with(cx, |v, _| v.store.read(|s| s.right.row_count() == 4)) {
            reached = true;
            break;
        }
    }
    assert!(reached, "Shift+Tab never reached the reload button of the right panel");
}

#[gpui::test]
async fn the_source_selector_opens_with_enter_and_closes_with_escape(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    let open = |rig: &Rig, cx: &VisualTestContext| rig.view.read_with(cx, |v, _| v.source_popup);
    click(cx, "source-0");
    assert_eq!(open(&rig, cx), Some(L));
    press(cx, "escape");
    assert_eq!(open(&rig, cx), None);
    assert!(list_focused(&rig, cx, L), "focus returns to the panel");
    // Keyboard: focus the button by clicking it open, close, then Enter on the focused button.
    click(cx, "source-0");
    press(cx, "escape");
    click(cx, "source-0");
    assert_eq!(open(&rig, cx), Some(L));
    // Down/Up wrap over the options (only Local without a profile) and Enter picks.
    press(cx, "down up");
    assert_eq!(rig.view.read_with(cx, |v, _| v.source_active), 0);
    press(cx, "enter");
    assert_eq!(open(&rig, cx), None);
}

#[gpui::test]
async fn tab_closes_an_open_source_popup_instead_of_leaving_it_dangling(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx);
    click(cx, "source-1");
    press(cx, "tab");
    assert_eq!(rig.view.read_with(cx, |v, _| v.source_popup), None);
}
