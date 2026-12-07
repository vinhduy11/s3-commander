use super::*;
use crate::browse::types::PanelEntry;

fn rows() -> Vec<Row> {
    [("..", true), ("docs", false), ("a.csv", false), ("b.csv", false), ("c.txt", false)]
        .into_iter()
        .map(|(name, up)| Row { entry: if name == "docs" || up { PanelEntry::dir(name) } else { PanelEntry::file(name, 1, Some(1)) }, is_up: up })
        .collect()
}
fn marks(names: &[&str]) -> Marks {
    marks_of(names.iter().map(|name| name.to_string()))
}
fn strings(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| name.to_string()).collect()
}

#[test]
fn range_names_is_the_contiguous_block_between_anchor_and_target_in_either_direction_never_dotdot() {
    let rows = rows();
    assert_eq!(range_names(&rows, Some("a.csv"), "c.txt"), strings(&["a.csv", "b.csv", "c.txt"]));
    assert_eq!(range_names(&rows, Some("c.txt"), "docs"), strings(&["docs", "a.csv", "b.csv", "c.txt"]));
    assert_eq!(range_names(&rows, Some(".."), "b.csv"), strings(&["docs", "a.csv", "b.csv"]));
    assert_eq!(range_names(&rows, Some("b.csv"), "b.csv"), strings(&["b.csv"]));
}

#[test]
fn range_names_without_a_usable_anchor_is_just_the_target() {
    let rows = rows();
    assert_eq!(range_names(&rows, None, "b.csv"), strings(&["b.csv"]));
    assert_eq!(range_names(&rows, Some("gone"), "b.csv"), strings(&["b.csv"]));
    assert_eq!(range_names(&rows, Some("a.csv"), ".."), strings(&["docs", "a.csv"]));
}

#[test]
fn toggle_name_adds_or_removes_one_name_without_mutating_and_ignores_dotdot() {
    let before = marks(&["a.csv"]);
    assert_eq!(toggle_name(&before, "b.csv"), marks(&["a.csv", "b.csv"]));
    assert_eq!(toggle_name(&before, "a.csv"), marks(&[]));
    assert_eq!(before, marks(&["a.csv"]));
    assert_eq!(toggle_name(&before, ".."), before);
}

#[test]
fn all_names_skips_dotdot_and_invert_marks_flips_the_rest() {
    let rows = rows();
    assert_eq!(all_names(&rows), strings(&["docs", "a.csv", "b.csv", "c.txt"]));
    assert_eq!(invert_marks(&rows, &marks(&["a.csv", "docs"])), marks(&["b.csv", "c.txt"]));
}

#[test]
fn selection_text_is_singular_agnostic() {
    assert_eq!(selection_text(0), "Selection cleared");
    assert_eq!(selection_text(3), "3 selected");
}

fn names() -> Vec<String> {
    strings(&["a.csv", "B.CSV", "report-01.txt", "report-1.txt", "report-ab.txt", "notes.csv.bak", "c+d (1).txt", "x.y", "docs"])
}

#[test]
fn glob_star_matches_any_run_anchored_to_the_whole_name_including_the_extension() {
    assert_eq!(match_names(&names(), "*.csv"), strings(&["a.csv", "B.CSV"]));
    assert_eq!(match_names(&names(), "docs"), strings(&["docs"]));
    assert_eq!(match_names(&names(), "*"), names());
}

#[test]
fn glob_question_mark_matches_exactly_one_character() {
    assert_eq!(match_names(&names(), "report-??.txt"), strings(&["report-01.txt", "report-ab.txt"]));
}

#[test]
fn glob_is_case_insensitive() {
    assert_eq!(match_names(&names(), "*.Csv"), strings(&["a.csv", "B.CSV"]));
}

#[test]
fn glob_regex_special_characters_in_the_pattern_are_literal() {
    assert_eq!(match_names(&names(), "c+d (1).txt"), strings(&["c+d (1).txt"]));
    assert_eq!(match_names(&names(), "x.y"), strings(&["x.y"]));
    assert_eq!(match_names(&strings(&["xzy", "x.y"]), "x.y"), strings(&["x.y"]));
    assert!(match_names(&strings(&["a", "aa"]), "a+").is_empty());
    assert_eq!(match_names(&strings(&["[a]", "a"]), "[a]"), strings(&["[a]"]));
}

#[test]
fn an_empty_pattern_matches_nothing() {
    assert!(glob_matcher("").is_none());
    assert!(glob_matcher("   ").is_none());
    assert!(match_names(&names(), "").is_empty());
}
