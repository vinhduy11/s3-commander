use super::*;
use crate::browse::types::{PanelEntry, PanelSource};
use s3_commander_core::presign::PresignTarget;
use s3_commander_core::transfer_plan::{Location, TopItem};

fn file(name: &str) -> PanelEntry {
    PanelEntry::file(name, 1, Some(1))
}
fn dir(name: &str) -> PanelEntry {
    PanelEntry::dir(name)
}
fn local_panel(entries: Vec<PanelEntry>, path: &str, cursor: usize) -> PanelState {
    PanelState { source: Some(PanelSource::Local), path: path.into(), entries, cursor, ..PanelState::empty() }
}
fn bucket_panel(entries: Vec<PanelEntry>, path: &str, cursor: usize) -> PanelState {
    PanelState { source: Some(PanelSource::Bucket("alpha".into())), path: path.into(), entries, cursor, ..PanelState::empty() }
}
fn item(name: &str, is_dir: bool) -> TopItem {
    TopItem { name: name.into(), is_dir, dest_name: None }
}
fn marked(panel: PanelState, names: &[&str]) -> PanelState {
    PanelState { marked: names.iter().map(|name| name.to_string()).collect(), ..panel }
}

#[test]
fn maps_a_local_panel_to_its_directory_and_a_bucket_panel_to_bucket_plus_prefix() {
    assert_eq!(panel_location(&local_panel(vec![], "/home/me", 0)), Some(Location::Local { path: "/home/me".into() }));
    assert_eq!(panel_location(&bucket_panel(vec![], "a/b/", 0)), Some(Location::Bucket { bucket: "alpha".into(), prefix: "a/b/".into() }));
}

#[test]
fn location_is_none_while_the_panel_has_no_source_or_no_loaded_local_path() {
    assert_eq!(panel_location(&PanelState::empty()), None);
    assert_eq!(panel_location(&local_panel(vec![], "", 0)), None);
}

#[test]
fn uses_the_marked_entries_when_there_are_any_in_listing_order() {
    let panel = marked(local_panel(vec![file("a"), dir("d"), file("z")], "/home/me", 0), &["z", "d"]);
    assert_eq!(select_targets(&panel), vec![item("d", true), item("z", false)]);
}

#[test]
fn falls_back_to_the_item_under_the_cursor_accounting_for_the_dotdot_row() {
    let panel = local_panel(vec![file("a"), file("b")], "/home/me", 2);
    assert_eq!(select_targets(&panel), vec![item("b", false)]);
    assert_eq!(cursor_target(&panel), Some(item("b", false)));
}

#[test]
fn selects_nothing_on_the_dotdot_row_or_in_an_empty_listing() {
    assert!(select_targets(&local_panel(vec![file("a")], "/home/me", 0)).is_empty());
    assert_eq!(cursor_target(&local_panel(vec![], "/", 0)), None);
}

#[test]
fn ignores_marks_for_rename_the_cursor_item_is_the_target() {
    let panel = marked(local_panel(vec![file("a"), file("b")], "/", 0), &["a"]);
    assert_eq!(cursor_target(&panel), Some(item("a", false)));
}

#[test]
fn takes_the_other_panel_as_the_destination_with_its_current_source_and_path() {
    let mut state = BrowseState::new();
    state.left = local_panel(vec![file("a")], "/", 0);
    state.right = bucket_panel(vec![], "in/", 0);
    state.profile_id = Some("p1".into());
    let operation = resolve_operation(&state, Side::Left).unwrap();
    assert_eq!(operation.side, Side::Left);
    assert_eq!(operation.dest_side, Side::Right);
    assert_eq!(operation.source, Location::Local { path: "/".into() });
    assert_eq!(operation.dest, Location::Bucket { bucket: "alpha".into(), prefix: "in/".into() });
    assert_eq!(operation.items, vec![item("a", false)]);
}

#[test]
fn reports_a_readable_error_when_nothing_is_selected_or_the_other_panel_has_no_source() {
    let mut state = BrowseState::new();
    state.left = local_panel(vec![], "/", 0);
    state.right = bucket_panel(vec![], "", 0);
    assert_eq!(resolve_operation(&state, Side::Left).unwrap_err(), "Nothing selected");
    state.left = local_panel(vec![file("a")], "/", 0);
    state.right = PanelState::empty();
    assert_eq!(resolve_operation(&state, Side::Left).unwrap_err(), "Choose a source for the other panel first");
}

#[test]
fn presign_is_none_for_a_local_panel_a_panel_without_a_source_and_nothing_selected() {
    assert!(presign_selection(&local_panel(vec![file("a")], "/home/me", 1)).is_none());
    assert!(presign_selection(&PanelState::empty()).is_none());
    assert!(presign_selection(&bucket_panel(vec![], "in/", 0)).is_none());
}

#[test]
fn presign_never_targets_the_dotdot_row() {
    assert!(presign_selection(&bucket_panel(vec![file("a")], "in/", 0)).is_none());
}

#[test]
fn presign_uses_the_cursor_item_when_nothing_is_marked_with_the_full_key() {
    let selection = presign_selection(&bucket_panel(vec![file("a.txt"), file("b.txt")], "in/", 2)).unwrap();
    assert_eq!(selection.bucket, "alpha");
    assert_eq!(selection.items, vec![PresignTarget { key: "in/b.txt".into(), is_dir: false }]);
    assert!(!selection.has_folder);
    assert_eq!(presign_selection(&bucket_panel(vec![file("a.txt")], "", 0)).unwrap().items, vec![PresignTarget { key: "a.txt".into(), is_dir: false }]);
}

#[test]
fn presign_uses_the_marked_items_over_the_cursor_folders_get_a_trailing_slash_and_set_has_folder() {
    let panel = marked(bucket_panel(vec![file("a.txt"), dir("d"), file("z.txt")], "in/", 1), &["a.txt", "d"]);
    let selection = presign_selection(&panel).unwrap();
    assert_eq!(
        selection.items,
        vec![PresignTarget { key: "in/a.txt".into(), is_dir: false }, PresignTarget { key: "in/d/".into(), is_dir: true }]
    );
    assert!(selection.has_folder);
}
