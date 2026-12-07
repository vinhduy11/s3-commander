use super::*;
use crate::browse::sort::{SortDir, SortKey, SortState};

fn file(name: &str, size: u64) -> PanelEntry {
    PanelEntry::file(name, size, Some(1))
}
fn dir(name: &str) -> PanelEntry {
    PanelEntry::dir(name)
}
fn names(entries: &[PanelEntry]) -> Vec<&str> {
    entries.iter().map(|entry| entry.name.as_str()).collect()
}
fn marks(items: &[&str]) -> Marks {
    items.iter().map(|name| name.to_string()).collect()
}
fn listing(path: &str, entries: Vec<PanelEntry>, next_token: Option<&str>) -> Listing {
    Listing { path: path.into(), entries, next_token: next_token.map(String::from) }
}
const L: Side = Side::Left;
const R: Side = Side::Right;
fn bucket(name: &str) -> PanelSource {
    PanelSource::Bucket(name.into())
}

#[test]
fn panel_slices_keep_independent_state_per_panel() {
    let mut state = BrowseState::new();
    state.set_source(L, Some(PanelSource::Local));
    state.set_source(R, Some(bucket("alpha")));
    state.set_listing(L, listing("/home", vec![file("a.txt", 1)], None), ListingOptions::default());
    state.set_listing(R, listing("logs/", vec![file("b.log", 1)], Some("t2")), ListingOptions::default());
    state.toggle_mark(L, "a.txt");
    state.set_cursor(R, 1);
    assert_eq!(state.left.marked, marks(&["a.txt"]));
    assert!(state.right.marked.is_empty());
    assert_eq!(state.left.path, "/home");
    assert_eq!(state.right.path, "logs/");
    assert_eq!(state.right.next_token.as_deref(), Some("t2"));
    assert_eq!(state.left.cursor, 0);
}

#[test]
fn a_change_in_one_panel_leaves_the_other_panel_equal() {
    let mut state = BrowseState::new();
    let right_before = state.right.clone();
    state.toggle_mark(L, "x");
    state.set_cursor(L, 0);
    assert_eq!(state.right, right_before);
}

#[test]
fn sorts_directories_first_then_by_name_ignoring_case() {
    let mut state = BrowseState::new();
    state.set_listing(L, listing("/", vec![file("b", 1), dir("Z"), file("A", 1), dir("a")], None), ListingOptions::default());
    assert_eq!(names(&state.left.entries), ["a", "Z", "A", "b"]);
}

#[test]
fn append_adds_the_next_page_and_keeps_the_cursor_and_marks() {
    let mut state = BrowseState::new();
    state.set_listing(R, listing("", vec![file("a", 1), file("b", 1)], Some("t")), ListingOptions::default());
    state.set_cursor(R, 1);
    state.toggle_mark(R, "a");
    state.set_listing(R, listing("", vec![file("c", 1)], None), ListingOptions { append: true, ..Default::default() });
    assert_eq!(names(&state.right.entries), ["a", "b", "c"]);
    assert_eq!(state.right.next_token, None);
    assert_eq!(state.right.cursor, 1);
    assert_eq!(state.right.marked, marks(&["a"]));
}

#[test]
fn a_new_listing_clears_marks_and_puts_the_cursor_on_the_requested_name() {
    let mut state = BrowseState::new();
    state.set_source(L, Some(PanelSource::Local));
    state.toggle_mark(L, "old");
    state.set_listing(L, listing("/a", vec![dir("x"), dir("y")], None), ListingOptions { focus_name: Some("y".into()), ..Default::default() });
    assert!(state.left.marked.is_empty());
    assert_eq!(state.left.cursor, 2); // row 0 is the ".." row
}

#[test]
fn clamps_the_cursor_to_the_rows() {
    let mut state = BrowseState::new();
    state.set_listing(L, listing("/", vec![file("a", 1)], None), ListingOptions::default());
    state.set_cursor(L, 99);
    assert_eq!(state.left.cursor, 0);
    state.set_cursor(L, -4);
    assert_eq!(state.left.cursor, 0);
}

fn fill_both(state: &mut BrowseState) {
    state.set_profile(Some("p1"));
    state.set_buckets(vec!["alpha".into()]);
    state.set_source(L, Some(PanelSource::Local));
    state.set_listing(L, listing("/home", vec![file("keep.txt", 1)], None), ListingOptions::default());
    state.toggle_mark(L, "keep.txt");
    state.set_source(R, Some(bucket("alpha")));
    state.set_listing(R, listing("x/", vec![file("k", 1)], Some("t")), ListingOptions::default());
}

#[test]
fn a_profile_change_resets_only_the_s3_panel() {
    let mut state = BrowseState::new();
    fill_both(&mut state);
    let local_before = state.left.clone();
    state.set_profile(Some("p2"));
    assert_eq!(state.left, local_before);
    assert_eq!(state.right.source, None);
    assert!(state.right.entries.is_empty());
    assert_eq!(state.right.next_token, None);
    assert!(state.buckets.is_empty());
    assert_eq!(state.profile_id.as_deref(), Some("p2"));
}

#[test]
fn selecting_the_same_profile_again_changes_nothing() {
    let mut state = BrowseState::new();
    fill_both(&mut state);
    let before = state.right.clone();
    state.set_profile(Some("p1"));
    assert_eq!(state.right, before);
    assert_eq!(state.buckets, ["alpha"]);
}

#[test]
fn lock_clears_the_s3_side_and_the_profile_but_keeps_local() {
    let mut state = BrowseState::new();
    fill_both(&mut state);
    state.lock();
    assert_eq!(state.profile_id, None);
    assert_eq!(state.right.source, None);
    assert_eq!(state.left.source, Some(PanelSource::Local));
    assert_eq!(state.left.path, "/home");
    assert_eq!(state.left.marked, marks(&["keep.txt"]));
}

#[test]
fn holds_no_secret_field() {
    let mut state = BrowseState::new();
    fill_both(&mut state);
    let text = format!("{state:?}").to_lowercase();
    assert!(!text.contains("secret") && !text.contains("password"));
}

fn rows_of(state: &BrowseState) -> Vec<&str> {
    names(&state.left.entries)
}

#[test]
fn each_panel_keeps_its_own_sort_and_defaults_to_name_ascending() {
    let mut state = BrowseState::new();
    assert_eq!(state.left.sort, SortState { key: SortKey::Name, dir: SortDir::Asc });
    state.sort_by(L, SortKey::Size);
    assert_eq!(state.left.sort, SortState { key: SortKey::Size, dir: SortDir::Asc });
    assert_eq!(state.right.sort, SortState { key: SortKey::Name, dir: SortDir::Asc });
}

#[test]
fn sort_by_resorts_a_second_call_reverses_and_reverse_sort_flips_the_direction() {
    let mut state = BrowseState::new();
    state.set_listing(L, listing("/", vec![file("a", 5), file("b", 1), file("c", 9)], None), ListingOptions::default());
    state.sort_by(L, SortKey::Size);
    assert_eq!(rows_of(&state), ["b", "a", "c"]);
    state.sort_by(L, SortKey::Size);
    assert_eq!(rows_of(&state), ["c", "a", "b"]);
    state.reverse_sort(L);
    assert_eq!(state.left.sort, SortState { key: SortKey::Size, dir: SortDir::Asc });
    assert_eq!(rows_of(&state), ["b", "a", "c"]);
}

#[test]
fn the_sort_survives_a_source_switch_and_a_new_listing() {
    let mut state = BrowseState::new();
    state.set_source(L, Some(PanelSource::Local));
    state.sort_by(L, SortKey::Date);
    state.set_source(L, Some(bucket("alpha")));
    assert_eq!(state.left.sort, SortState { key: SortKey::Date, dir: SortDir::Asc });
    state.set_listing(L, listing("", vec![file("b", 1), file("a", 2)], None), ListingOptions::default());
    assert_eq!(state.left.sort.key, SortKey::Date);
}

#[test]
fn the_cursor_stays_on_the_same_item_after_a_resort() {
    let mut state = BrowseState::new();
    state.set_source(L, Some(PanelSource::Local));
    state.set_listing(L, listing("/", vec![file("a", 5), file("b", 1), file("c", 9)], None), ListingOptions::default());
    state.set_cursor(L, 1); // b
    state.sort_by(L, SortKey::Size);
    assert_eq!(rows_of(&state), ["b", "a", "c"]);
    assert_eq!(state.left.cursor, 0);
    state.sort_by(L, SortKey::Size); // desc: c a b
    assert_eq!(state.left.cursor, 2);
}

#[test]
fn the_cursor_stays_on_the_same_item_after_a_page_load_that_inserts_rows_above_it() {
    let mut state = BrowseState::new();
    state.set_source(R, Some(bucket("alpha")));
    state.set_listing(R, listing("", vec![file("m", 1), file("z", 1)], Some("t")), ListingOptions::default());
    state.set_cursor(R, 1); // z
    state.set_listing(R, listing("", vec![file("a", 1), file("b", 1)], None), ListingOptions { append: true, ..Default::default() });
    assert_eq!(names(&state.right.entries), ["a", "b", "m", "z"]);
    assert_eq!(state.right.cursor, 3);
}

#[test]
fn the_cursor_on_the_dotdot_row_stays_there() {
    let mut state = BrowseState::new();
    state.set_source(L, Some(PanelSource::Local));
    state.set_listing(L, listing("/a", vec![file("a", 5), file("b", 1)], None), ListingOptions::default());
    state.sort_by(L, SortKey::Size);
    assert_eq!(state.left.cursor, 0);
}

// ---- store selection actions (selection.test.ts)

fn selection_state() -> BrowseState {
    let mut state = BrowseState::new();
    let entries = vec![dir("docs"), file("a.csv", 10), file("b.csv", 10), file("c.txt", 10)];
    state.left = PanelState { source: Some(PanelSource::Local), path: "/h".into(), entries, ..PanelState::empty() };
    state
}
fn entries4() -> Vec<PanelEntry> {
    vec![dir("docs"), file("a.csv", 10), file("b.csv", 10), file("c.txt", 10)]
}

#[test]
fn select_only_sets_cursor_and_anchor_and_clears_marks() {
    let mut state = selection_state();
    state.toggle_mark(L, "a.csv");
    state.select_only(L, 3);
    assert_eq!((state.left.cursor, state.left.anchor.as_deref()), (3, Some("b.csv")));
    assert!(state.left.marked.is_empty());
}

#[test]
fn toggle_at_toggles_the_row_moves_the_cursor_and_anchor_never_marks_dotdot() {
    let mut state = selection_state();
    state.toggle_at(L, 2);
    state.toggle_at(L, 4);
    assert_eq!(state.left.marked, marks(&["a.csv", "c.txt"]));
    assert_eq!((state.left.cursor, state.left.anchor.as_deref()), (4, Some("c.txt")));
    state.toggle_at(L, 0);
    assert_eq!(state.left.marked, marks(&["a.csv", "c.txt"]));
}

#[test]
fn extend_selection_replaces_marks_with_anchor_to_target_the_anchor_stays() {
    let mut state = selection_state();
    state.select_only(L, 2);
    state.extend_selection(L, 4);
    assert_eq!(state.left.marked, marks(&["a.csv", "b.csv", "c.txt"]));
    assert_eq!(state.left.anchor.as_deref(), Some("a.csv"));
    state.extend_selection(L, 1);
    assert_eq!(state.left.marked, marks(&["docs", "a.csv"]));
    assert_eq!(state.left.cursor, 1);
}

#[test]
fn extend_selection_without_an_anchor_starts_at_the_cursor_row() {
    let mut state = selection_state();
    state.set_cursor(L, 2);
    state.extend_selection(L, 3);
    assert_eq!(state.left.marked, marks(&["a.csv", "b.csv"]));
}

#[test]
fn the_anchor_resets_on_navigation_source_change_and_when_its_row_disappears() {
    let mut state = selection_state();
    state.select_only(L, 2);
    state.set_listing(L, listing("/h/docs", entries4(), None), ListingOptions::default());
    assert_eq!(state.left.anchor, None);
    state.select_only(L, 2);
    state.set_source(L, Some(PanelSource::Local));
    assert_eq!(state.left.anchor, None);
    state.set_listing(L, listing("/h", entries4(), None), ListingOptions::default());
    state.left.anchor = Some("gone.txt".into());
    state.set_listing(L, listing("/h", vec![], None), ListingOptions { append: true, ..Default::default() });
    assert_eq!(state.left.anchor, None);
}

#[test]
fn marks_and_the_anchor_survive_a_sort_change_and_an_appended_page() {
    let mut state = selection_state();
    state.select_only(L, 2);
    state.toggle_at(L, 3);
    state.sort_by(L, SortKey::Size);
    state.set_listing(L, listing("/h", vec![file("z.txt", 1)], None), ListingOptions { append: true, ..Default::default() });
    assert_eq!(state.left.marked, marks(&["a.csv", "b.csv"]));
    assert_eq!(state.left.anchor.as_deref(), Some("b.csv"));
}

#[test]
fn mark_all_invert_clear_and_apply_pattern() {
    let mut state = selection_state();
    state.mark_all(L);
    assert_eq!(state.left.marked.len(), 4);
    state.toggle_mark(L, "docs");
    state.invert_selection(L);
    assert_eq!(state.left.marked, marks(&["docs"]));
    assert_eq!(state.apply_pattern(L, "*.csv", PatternMode::Select), 2);
    assert_eq!(state.left.marked, marks(&["a.csv", "b.csv", "docs"]));
    assert_eq!(state.apply_pattern(L, "d*", PatternMode::Deselect), 1);
    assert_eq!(state.left.marked, marks(&["a.csv", "b.csv"]));
    state.clear_marks(L);
    assert!(state.left.marked.is_empty());
}

#[test]
fn bulk_actions_leave_a_polite_note_with_the_count() {
    let mut state = selection_state();
    state.mark_all(L);
    assert_eq!(state.left.selection_note, "4 selected");
    state.clear_marks(L);
    assert_eq!(state.left.selection_note, "Selection cleared");
}

#[test]
fn a_keep_listing_of_the_same_path_keeps_cursor_marks_anchor_and_scroll() {
    let mut state = selection_state();
    state.left.cursor = 3;
    state.left.marked = marks(&["a.csv", "c.txt"]);
    state.left.anchor = Some("c.txt".into());
    state.left.scroll_top = 120.0;
    let fresh = vec![dir("docs"), file("a.csv", 10), file("c.txt", 10), file("new", 1)];
    state.set_listing(L, listing("/h", fresh, None), ListingOptions { keep: true, ..Default::default() });
    assert_eq!(state.left.cursor, 3); // "..", docs, a.csv, c.txt -> the cursor was on b.csv (gone): clamped by index
    assert_eq!(state.left.marked, marks(&["a.csv", "c.txt"]));
    assert_eq!(state.left.anchor.as_deref(), Some("c.txt"));
    assert_eq!(state.left.scroll_top, 120.0);
}

#[test]
fn layout_setters_clamp() {
    let mut state = BrowseState::new();
    assert_eq!(state.set_split_ratio(0.99), 0.8);
    assert_eq!(state.split_ratio, 0.8);
    state.set_column_width(L, ColumnKey::Size, 5000.0);
    assert_eq!(state.column_widths.left.size, 200.0);
    state.reset_column_width(L, ColumnKey::Size);
    assert_eq!(state.column_widths.left.size, 84.0);
}
