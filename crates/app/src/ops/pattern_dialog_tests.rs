//! The "select by pattern" modal of `multi_select_panel.test.tsx`, as flow logic (the view only draws it).

use crate::browse::browse_state::PatternMode;
use crate::browse::types::PanelEntry;
use crate::ops::ops_store::Dialog;
use crate::ops::ops_test_support::*;

// Rows: 0 "..", 1 docs, 2 a.csv, 3 b.csv, 4 report-01.txt, 5 report-02.txt, 6 Notes.TXT
fn setup_six() -> Setup {
    let s = setup();
    s.rig.store.update(|state| {
        state.left.entries = vec![PanelEntry::dir("docs"), file("a.csv"), file("b.csv"), file("report-01.txt"), file("report-02.txt"), file("Notes.TXT")];
        state.left.cursor = 0;
    });
    s
}
fn marks(s: &Setup) -> Vec<String> {
    s.rig.store.read(|state| state.left.marked.iter().cloned().collect())
}
fn preview(s: &Setup, pattern: &str) -> String {
    s.flow.pattern_preview(pattern).unwrap().text()
}

#[test]
fn plus_opens_select_by_pattern_previews_the_match_count_and_apply_marks_the_matches_folders_included_case_insensitive() {
    let s = setup_six();
    s.flow.start_pattern(L, PatternMode::Select);
    assert_eq!(s.store.dialog(), Some(Dialog::SelectPattern { side: L, mode: PatternMode::Select }));
    assert_eq!(super::pattern_title(PatternMode::Select), "Select by pattern");
    assert_eq!(preview(&s, "*.txt"), "3 of 6 match");
    assert!(marks(&s).is_empty());
    assert!(s.flow.apply_pattern("*.txt"));
    assert_eq!(marks(&s), ["Notes.TXT", "report-01.txt", "report-02.txt"]);
    assert!(s.store.dialog().is_none());
}

#[test]
fn matches_folders_too_and_an_empty_pattern_matches_none_and_does_nothing() {
    let s = setup_six();
    s.flow.start_pattern(L, PatternMode::Select);
    assert_eq!(preview(&s, ""), "0 of 6 match");
    assert!(!s.flow.apply_pattern(""));
    assert!(marks(&s).is_empty());
    assert!(s.store.dialog().is_some(), "an apply with no match leaves the dialog open");
    assert_eq!(preview(&s, "d*"), "1 of 6 match");
}

#[test]
fn minus_opens_deselect_by_pattern_and_removes_matches_from_the_marks() {
    let s = setup_six();
    s.rig.store.update(|state| state.mark_all(L));
    s.flow.start_pattern(L, PatternMode::Deselect);
    assert_eq!(super::pattern_title(PatternMode::Deselect), "Deselect by pattern");
    assert!(s.flow.apply_pattern("*.csv"));
    assert_eq!(marks(&s), ["Notes.TXT", "docs", "report-01.txt", "report-02.txt"]);
}

#[test]
fn escape_cancels_without_changing_the_marks() {
    let s = setup_six();
    s.flow.start_pattern(L, PatternMode::Select);
    s.flow.cancel_dialog();
    assert!(marks(&s).is_empty());
    assert!(s.store.dialog().is_none());
}

#[test]
fn the_pattern_dialog_is_not_opened_over_another_dialog() {
    let s = setup_six();
    s.store.set_dialog(Some(Dialog::Busy { label: "x".into() }));
    s.flow.start_pattern(L, PatternMode::Select);
    assert!(matches!(s.store.dialog(), Some(Dialog::Busy { .. })));
}

#[test]
fn the_preview_needs_an_open_pattern_dialog() {
    let s = setup_six();
    assert!(s.flow.pattern_preview("*").is_none());
}
