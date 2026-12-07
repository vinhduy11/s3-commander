use super::*;
use crate::browse::types::{PanelEntry, PanelSource};

fn file(name: &str) -> PanelEntry {
    PanelEntry::file(name, 1, Some(1))
}
fn names(items: &[&str]) -> Vec<PanelEntry> {
    items.iter().map(|name| file(name)).collect()
}
fn marks(items: &[&str]) -> Marks {
    items.iter().map(|name| name.to_string()).collect()
}
// rows: 0 "..", 1 a, 2 b, 3 c
fn before() -> PanelState {
    PanelState {
        source: Some(PanelSource::Local),
        path: "/home/me".into(),
        entries: names(&["a", "b", "c"]),
        cursor: 2,
        marked: marks(&["a", "c"]),
        anchor: Some("c".into()),
        ..PanelState::empty()
    }
}

#[test]
fn cursor_follows_the_same_name_when_rows_move() {
    let kept = keep_after_reload(&before(), &names(&["0new", "a", "b", "c"]));
    assert_eq!(kept.cursor, 3); // "..", new, a, b
}

#[test]
fn falls_back_to_the_nearest_index_when_the_entry_is_gone() {
    assert_eq!(keep_after_reload(&before(), &names(&["a", "c"])).cursor, 2);
    assert_eq!(keep_after_reload(&before(), &names(&["a"])).cursor, 1); // clamped to the last row
    assert_eq!(keep_after_reload(&before(), &[]).cursor, 0);
}

#[test]
fn keeps_marks_only_for_names_that_still_exist() {
    assert_eq!(keep_after_reload(&before(), &names(&["a", "b"])).marked, marks(&["a"]));
}

#[test]
fn keeps_the_anchor_when_its_name_exists_otherwise_drops_it() {
    assert_eq!(keep_after_reload(&before(), &names(&["c"])).anchor.as_deref(), Some("c"));
    assert_eq!(keep_after_reload(&before(), &names(&["a"])).anchor, None);
}

#[test]
fn works_at_the_root_where_there_is_no_dotdot_row() {
    let root = PanelState { path: "/".into(), cursor: 1, ..before() };
    assert_eq!(keep_after_reload(&root, &names(&["z", "a", "b"])).cursor, 2);
}
