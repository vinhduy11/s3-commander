use super::*;
use crate::browse::sort::{SortDir, SortKey, SortState};
use crate::browse::types::PanelEntry;

fn file(name: &str) -> PanelEntry {
    PanelEntry::file(name, 1, Some(1))
}
// rows of each panel: 0 "..", 1 sub, 2 a.txt, 3 b.txt
fn entries() -> Vec<PanelEntry> {
    vec![PanelEntry::dir("sub"), file("a.txt"), file("b.txt")]
}
const L: Side = Side::Left;
const R: Side = Side::Right;

fn make(kind: Option<&str>) -> PanelState {
    match kind {
        Some("local") => PanelState { source: Some(PanelSource::Local), path: "/home/me".into(), entries: entries(), ..PanelState::empty() },
        Some(_) => PanelState { source: Some(PanelSource::Bucket("alpha".into())), path: "in/".into(), entries: entries(), ..PanelState::empty() },
        None => PanelState::empty(),
    }
}
fn setup_with(left: Option<&str>, right: Option<&str>) -> BrowseState {
    let mut state = BrowseState::new();
    state.profile_id = Some("p1".into());
    state.active = R;
    state.left = make(left);
    state.right = make(right);
    state
}
fn setup() -> BrowseState {
    setup_with(Some("local"), Some("bucket"))
}
fn ids(items: &[MenuItem]) -> Vec<&str> {
    items.iter().map(|item| item.id.as_str()).collect()
}
fn item(state: &BrowseState, side: Side, kind: MenuKind, id: &str) -> Option<MenuItem> {
    build_menu_items(state, side, kind).into_iter().find(|item| item.id == id)
}
fn row_item(state: &BrowseState, side: Side, id: &str) -> MenuItem {
    item(state, side, MenuKind::Row, id).unwrap_or_else(|| panic!("no {id}"))
}

#[test]
fn an_unmarked_row_becomes_the_only_selection_cursor_moves_marks_clear_panel_becomes_active() {
    let mut state = setup();
    let mut menu = ContextMenuState::default();
    state.toggle_mark(L, "b.txt");
    menu.open_row_menu(&mut state, false, L, 2, 10.0, 20.0);
    assert_eq!(state.left.cursor, 2);
    assert!(state.left.marked.is_empty());
    assert_eq!(state.active, L);
    assert_eq!(menu.menu, Some(OpenMenu { side: L, kind: MenuKind::Row, x: 10.0, y: 20.0 }));
}

#[test]
fn a_marked_row_keeps_all_marks_and_only_moves_the_cursor() {
    let mut state = setup();
    let mut menu = ContextMenuState::default();
    state.toggle_mark(L, "a.txt");
    state.toggle_mark(L, "b.txt");
    menu.open_row_menu(&mut state, false, L, 3, 0.0, 0.0);
    assert_eq!(state.left.marked.len(), 2);
    assert_eq!(state.left.cursor, 3);
}

#[test]
fn empty_space_keeps_cursor_and_marks_activates_the_panel_and_offers_selection_sort_and_new_folder() {
    let mut state = setup();
    let mut menu = ContextMenuState::default();
    state.toggle_mark(L, "a.txt");
    menu.open_empty_menu(&mut state, false, L, 5.0, 6.0);
    assert_eq!(state.left.marked.len(), 1);
    assert_eq!(state.active, L);
    assert_eq!(
        ids(&build_menu_items(&state, L, MenuKind::Empty)),
        ["select-all", "invert-selection", "select-pattern", "clear-selection", "sort-name", "sort-ext", "sort-size", "sort-date", "sort-reverse", "new-folder", "refresh"]
    );
}

#[test]
fn opening_is_ignored_while_a_dialog_is_open() {
    let mut state = setup();
    let mut menu = ContextMenuState::default();
    menu.open_row_menu(&mut state, true, L, 2, 1.0, 1.0);
    menu.open_empty_menu(&mut state, true, L, 1.0, 1.0);
    menu.open_menu_at_cursor(&mut state, true, L, 1.0, 1.0);
    assert_eq!(menu.menu, None);
    assert_eq!(state.active, R);
}

#[test]
fn a_row_index_past_the_end_opens_nothing() {
    let mut state = setup();
    let mut menu = ContextMenuState::default();
    menu.open_row_menu(&mut state, false, L, 99, 1.0, 1.0);
    assert_eq!(menu.menu, None);
}

#[test]
fn shift_f10_style_open_uses_the_cursor_row() {
    let mut state = setup();
    let mut menu = ContextMenuState::default();
    state.set_cursor(L, 2);
    menu.open_menu_at_cursor(&mut state, false, L, 7.0, 8.0);
    assert_eq!(menu.menu, Some(OpenMenu { side: L, kind: MenuKind::Row, x: 7.0, y: 8.0 }));
    assert_eq!(state.active, L);
    assert_eq!(state.left.cursor, 2);
}

#[test]
fn closing_clears_the_menu() {
    let mut state = setup();
    let mut menu = ContextMenuState::default();
    menu.open_empty_menu(&mut state, false, L, 1.0, 1.0);
    menu.close();
    assert_eq!(menu.menu, None);
}

#[test]
fn file_row_no_open_all_actions_enabled_shortcut_hints_new_folder_last() {
    let mut state = setup();
    state.set_cursor(L, 2);
    let items = build_menu_items(&state, L, MenuKind::Row);
    assert_eq!(ids(&items), ["view", "edit", "copy", "move", "rename", "delete", "new-folder", "refresh"]);
    let hints: Vec<_> = items.iter().take(7).map(|item| item.shortcut.as_deref().unwrap()).collect();
    assert_eq!(hints, ["F3", "F4", "F5", "F6", "F2", "F8", "F7"]);
    assert!(items.iter().all(|item| item.enabled));
}

#[test]
fn directory_row_open_first_with_enter() {
    let mut state = setup();
    state.set_cursor(L, 1);
    let items = build_menu_items(&state, L, MenuKind::Row);
    assert_eq!(items[0].id, "open");
    assert_eq!(items[0].shortcut.as_deref(), Some("Enter"));
    assert!(items[0].enabled);
}

#[test]
fn dotdot_row_open_enabled_copy_move_rename_delete_disabled_new_folder_enabled() {
    let mut state = setup();
    state.set_cursor(L, 0);
    assert!(row_item(&state, L, "open").enabled);
    for id in ["copy", "move", "rename", "delete"] {
        assert!(!row_item(&state, L, id).enabled, "{id}");
    }
    assert!(row_item(&state, L, "new-folder").enabled);
}

#[test]
fn several_marked_rename_disabled_open_hidden_copy_move_delete_enabled() {
    let mut state = setup();
    state.toggle_mark(L, "a.txt");
    state.toggle_mark(L, "b.txt");
    state.set_cursor(L, 2);
    assert!(item(&state, L, MenuKind::Row, "open").is_none());
    assert!(!row_item(&state, L, "rename").enabled);
    for id in ["copy", "move", "delete"] {
        assert!(row_item(&state, L, id).enabled, "{id}");
    }
}

#[test]
fn one_marked_row_rename_stays_enabled() {
    let mut state = setup();
    state.toggle_mark(L, "a.txt");
    state.set_cursor(L, 2);
    assert!(row_item(&state, L, "rename").enabled);
}

#[test]
fn direction_label_upload_download_copy() {
    let mut state = setup();
    state.set_cursor(L, 2);
    assert_eq!(row_item(&state, L, "copy").label, "Upload to other panel");
    state.set_cursor(R, 2);
    assert_eq!(row_item(&state, R, "copy").label, "Download to other panel");
    let mut state = setup_with(Some("local"), Some("local"));
    state.set_cursor(L, 2);
    assert_eq!(row_item(&state, L, "copy").label, "Copy to other panel");
    let mut state = setup_with(Some("bucket"), Some("bucket"));
    state.set_cursor(L, 2);
    assert_eq!(row_item(&state, L, "copy").label, "Copy to other panel");
    assert_eq!(row_item(&state, L, "move").label, "Move to other panel");
}

#[test]
fn transfers_are_disabled_while_the_other_panel_has_no_source_the_rest_still_work() {
    let mut state = setup_with(Some("local"), None);
    state.set_cursor(L, 2);
    assert!(!row_item(&state, L, "copy").enabled);
    assert!(!row_item(&state, L, "move").enabled);
    assert_eq!(row_item(&state, L, "copy").label, "Copy to other panel");
    assert!(row_item(&state, L, "delete").enabled);
}

#[test]
fn new_folder_is_disabled_on_a_panel_without_a_source() {
    let state = setup_with(Some("local"), None);
    assert!(!item(&state, R, MenuKind::Empty, "new-folder").unwrap().enabled);
}

#[test]
fn items_carry_the_flows_the_f_keys_use_with_the_right_clicked_side() {
    let mut state = setup();
    state.set_cursor(L, 1);
    let get = |id: &str| row_item(&state, L, id);
    assert_eq!((get("copy").side, get("copy").action), (L, MenuAction::Copy));
    assert_eq!(get("move").action, MenuAction::Move);
    assert_eq!(get("rename").action, MenuAction::Rename);
    assert_eq!(get("delete").action, MenuAction::Delete);
    assert_eq!(get("new-folder").action, MenuAction::NewFolder);
    assert_eq!(get("open").action, MenuAction::Open { index: 1 });
    assert_eq!(get("view").action, MenuAction::View);
    assert_eq!(get("edit").action, MenuAction::Edit);
}

#[test]
fn clamp_keeps_a_position_that_fits() {
    let size = MenuSize { width: 200.0, height: 150.0 };
    let win = MenuSize { width: 800.0, height: 600.0 };
    assert_eq!(clamp_menu_position(100.0, 100.0, size, win), (100.0, 100.0));
}

#[test]
fn clamp_flips_back_inside_at_the_right_and_bottom_edges() {
    let size = MenuSize { width: 200.0, height: 150.0 };
    let win = MenuSize { width: 800.0, height: 600.0 };
    assert_eq!(clamp_menu_position(790.0, 590.0, size, win), (800.0 - 200.0 - 4.0, 600.0 - 150.0 - 4.0));
}

#[test]
fn clamp_never_goes_negative_when_the_menu_is_larger_than_the_window() {
    let win = MenuSize { width: 800.0, height: 600.0 };
    assert_eq!(clamp_menu_position(5.0, 5.0, MenuSize { width: 900.0, height: 700.0 }, win), (4.0, 4.0));
}

#[test]
fn sort_entries_mark_the_current_sort_and_use_the_same_store_actions_as_the_header() {
    let mut state = setup();
    let empty = |state: &BrowseState, id: &str| item(state, L, MenuKind::Empty, id).unwrap();
    assert_eq!(empty(&state, "sort-name").checked, Some(true));
    assert_eq!(empty(&state, "sort-size").checked, Some(false));
    assert_eq!(empty(&state, "sort-reverse").checked, None);
    let run = |state: &mut BrowseState, id: &str| {
        let action = empty(state, id).action;
        assert!(run_selection_action(state, L, &action));
    };
    run(&mut state, "sort-size");
    assert_eq!(state.left.sort, SortState { key: SortKey::Size, dir: SortDir::Asc });
    assert_eq!(empty(&state, "sort-size").checked, Some(true));
    run(&mut state, "sort-reverse");
    assert_eq!(state.left.sort, SortState { key: SortKey::Size, dir: SortDir::Desc });
    assert_eq!(state.right.sort.key, SortKey::Name);
}

#[test]
fn the_active_sort_key_shows_its_direction() {
    let mut state = setup();
    assert_eq!(item(&state, L, MenuKind::Empty, "sort-name").unwrap().shortcut.as_deref(), Some("\u{25b2}"));
    state.reverse_sort(L);
    assert_eq!(item(&state, L, MenuKind::Empty, "sort-name").unwrap().shortcut.as_deref(), Some("\u{25bc}"));
    assert_eq!(item(&state, L, MenuKind::Empty, "sort-size").unwrap().shortcut, None);
}

#[test]
fn row_menus_do_not_carry_sort_entries() {
    let state = setup();
    assert!(!ids(&build_menu_items(&state, L, MenuKind::Row)).iter().any(|id| id.starts_with("sort-")));
}

#[test]
fn selection_entries_run_the_same_store_actions_the_keyboard_calls() {
    let mut state = setup();
    let get = |state: &BrowseState, id: &str| item(state, L, MenuKind::Empty, id).unwrap();
    assert!(!get(&state, "clear-selection").enabled);
    let select_all = get(&state, "select-all").action;
    assert!(run_selection_action(&mut state, L, &select_all));
    assert_eq!(state.left.marked.len(), 3);
    assert!(get(&state, "clear-selection").enabled);
    let invert = get(&state, "invert-selection").action;
    assert!(run_selection_action(&mut state, L, &invert));
    assert!(state.left.marked.is_empty());
    let clear = get(&state, "clear-selection").action;
    assert!(run_selection_action(&mut state, L, &clear));
    assert!(!run_selection_action(&mut state, L, &MenuAction::Copy), "flows are the view's job");
    assert_eq!(get(&state, "select-pattern").action, MenuAction::SelectPattern);
}

#[test]
fn selection_entries_are_disabled_for_an_empty_listing() {
    let state = setup_with(Some("local"), None);
    let empty = |id: &str| item(&state, R, MenuKind::Empty, id).unwrap();
    for id in ["select-all", "invert-selection", "select-pattern"] {
        assert!(!empty(id).enabled, "{id}");
    }
}

fn presign(state: &BrowseState, side: Side, kind: MenuKind) -> Option<MenuItem> {
    item(state, side, kind, "presign")
}

#[test]
fn presign_is_shown_for_server_panels_only_never_on_a_local_panel() {
    let mut state = setup();
    state.set_cursor(L, 2);
    assert!(presign(&state, L, MenuKind::Row).is_none());
    assert!(presign(&state, L, MenuKind::Empty).is_none());
}

#[test]
fn presign_in_the_empty_space_menu_of_a_server_panel_is_disabled_until_rows_are_marked() {
    let mut state = setup();
    let entry = presign(&state, R, MenuKind::Empty).unwrap();
    assert_eq!((entry.label.as_str(), entry.shortcut.as_deref(), entry.enabled), ("Copy presigned URL", Some("F9"), false));
    state.toggle_mark(R, "a.txt");
    assert!(presign(&state, R, MenuKind::Empty).unwrap().enabled);
}

#[test]
fn presign_from_the_empty_space_menu_presigns_the_marked_rows_not_the_cursor_row() {
    let mut state = setup();
    state.toggle_mark(R, "a.txt");
    state.toggle_mark(R, "b.txt");
    state.set_cursor(R, 1);
    let entry = presign(&state, R, MenuKind::Empty).unwrap();
    assert!(entry.enabled);
    assert_eq!((entry.side, entry.action), (R, MenuAction::Presign));
    assert_eq!(state.right.marked.len(), 2);
}

#[test]
fn the_cursor_row_alone_does_not_enable_presign_in_the_empty_space_menu() {
    let mut state = setup();
    state.set_cursor(R, 2);
    assert!(!presign(&state, R, MenuKind::Empty).unwrap().enabled);
}

#[test]
fn presign_on_a_server_row_is_labelled_enabled_and_starts_the_presign_flow_of_that_panel() {
    let mut state = setup();
    let mut menu = ContextMenuState::default();
    menu.open_row_menu(&mut state, false, R, 2, 0.0, 0.0);
    let entry = presign(&state, R, MenuKind::Row).unwrap();
    assert_eq!((entry.label.as_str(), entry.shortcut.as_deref(), entry.enabled), ("Copy presigned URL", Some("F9"), true));
    assert_eq!((entry.side, entry.action), (R, MenuAction::Presign));
}

#[test]
fn presign_is_disabled_on_the_dotdot_row_and_enabled_for_marked_items() {
    let mut state = setup();
    let mut menu = ContextMenuState::default();
    menu.open_row_menu(&mut state, false, R, 0, 0.0, 0.0);
    assert!(!presign(&state, R, MenuKind::Row).unwrap().enabled);
    state.toggle_mark(R, "a.txt");
    state.toggle_mark(R, "b.txt");
    menu.open_row_menu(&mut state, false, R, 2, 0.0, 0.0);
    assert!(presign(&state, R, MenuKind::Row).unwrap().enabled);
}

#[test]
fn refresh_is_listed_with_the_shortcut_hint_and_runs_a_reload_of_that_side_in_both_menus() {
    let state = setup();
    for kind in [MenuKind::Row, MenuKind::Empty] {
        let entry = item(&state, L, kind, "refresh").unwrap();
        assert_eq!(entry.label, "Refresh");
        assert!(matches!(entry.shortcut.as_deref(), Some("\u{2318}R") | Some("Ctrl+R")));
        assert!(entry.enabled);
        assert_eq!((entry.side, entry.action), (L, MenuAction::Refresh));
    }
}

#[test]
fn refresh_is_disabled_when_the_panel_has_no_source() {
    let state = setup_with(Some("local"), None);
    for kind in [MenuKind::Row, MenuKind::Empty] {
        assert!(!item(&state, R, kind, "refresh").unwrap().enabled);
    }
}
