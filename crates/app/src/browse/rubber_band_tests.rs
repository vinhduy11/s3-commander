use super::*;
use crate::browse::types::PanelEntry;

#[test]
fn rows_whose_band_intersects_the_rectangle_either_drag_direction_clamped_to_the_list() {
    assert_eq!(band_rows(30.0, 100.0, 22.0, 8), Some(BandRows { first: 1, last: 4 }));
    assert_eq!(band_rows(100.0, 30.0, 22.0, 8), Some(BandRows { first: 1, last: 4 }));
    assert_eq!(band_rows(-50.0, 10.0, 22.0, 8), Some(BandRows { first: 0, last: 0 }));
    assert_eq!(band_rows(150.0, 900.0, 22.0, 8), Some(BandRows { first: 6, last: 7 }));
}

#[test]
fn a_rectangle_entirely_below_the_last_row_touches_nothing() {
    assert_eq!(band_rows(300.0, 400.0, 22.0, 8), None);
    assert_eq!(band_rows(0.0, 10.0, 22.0, 0), None);
}

#[test]
fn client_y_converts_to_content_y_with_the_lists_top_and_scroll() {
    assert_eq!(to_content_y(150.0, 100.0, 60.0), 110.0);
}

#[test]
fn auto_scroll_step_is_negative_at_the_top_edge_positive_at_the_bottom_zero_between() {
    let rect = Edges { top: 100.0, bottom: 500.0 };
    assert!(auto_scroll_step(101.0, rect) < 0.0);
    assert!(auto_scroll_step(499.0, rect) > 0.0);
    assert_eq!(auto_scroll_step(300.0, rect), 0.0);
}

#[test]
fn a_press_becomes_a_drag_after_four_pixels() {
    assert!(!exceeds_threshold((0.0, 0.0), (2.0, 2.0)));
    assert!(exceeds_threshold((0.0, 0.0), (4.0, 0.0)));
}

fn rows() -> Vec<Row> {
    ["..", "a", "b", "c"].into_iter().map(|name| Row { entry: PanelEntry::file(name, 1, None), is_up: name == ".." }).collect()
}

#[test]
fn band_marks_merge_the_base_with_the_hit_rows_and_never_mark_dotdot() {
    let base: Marks = ["z".to_string()].into();
    let marks = band_marks(&rows(), &base, 0.0, 50.0, 22.0);
    assert_eq!(marks, ["a", "b", "z"].map(String::from).into_iter().collect::<Marks>());
    assert_eq!(band_marks(&rows(), &base, 500.0, 600.0, 22.0), base);
}

#[test]
fn releasing_without_a_drag_clears_unless_additive_a_drag_commits() {
    assert_eq!(release_action(true, false), BandRelease::Commit);
    assert_eq!(release_action(true, true), BandRelease::Commit);
    assert_eq!(release_action(false, false), BandRelease::ClearMarks);
    assert_eq!(release_action(false, true), BandRelease::Nothing);
}
