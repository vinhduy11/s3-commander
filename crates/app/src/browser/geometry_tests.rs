use super::*;

#[test]
fn splitter_keys_step_16_and_64_with_shift_and_home_resets() {
    assert_eq!(split_key("right", false), Some(Resize::By(16.)));
    assert_eq!(split_key("left", false), Some(Resize::By(-16.)));
    assert_eq!(split_key("right", true), Some(Resize::By(64.)));
    assert_eq!(split_key("home", false), Some(Resize::Reset));
    assert_eq!(split_key("up", false), None);
}

#[test]
fn column_keys_left_widens_right_narrows() {
    assert_eq!(column_key("left", false), Some(Resize::By(8.)));
    assert_eq!(column_key("right", false), Some(Resize::By(-8.)));
    assert_eq!(column_key("left", true), Some(Resize::By(32.)));
    assert_eq!(column_key("home", false), Some(Resize::Reset));
    assert_eq!(column_key("down", false), None);
}

#[test]
fn dragging_a_column_border_left_widens_it() {
    assert_eq!(dragged_column_width(84., 500., 480.), 104.);
    assert_eq!(dragged_column_width(84., 500., 520.), 64.);
}

#[test]
fn load_more_starts_near_the_end() {
    assert!(near_end(70, 100, 40)); // 30 rows left
    assert!(!near_end(10, 100, 40));
    assert!(near_end(0, 10, 40));
}

#[test]
fn menu_navigation_wraps_and_skips_disabled_items() {
    let enabled = [true, false, true, true];
    assert_eq!(menu_nav(None, &enabled, "down"), Some(0));
    assert_eq!(menu_nav(Some(0), &enabled, "down"), Some(2));
    assert_eq!(menu_nav(Some(3), &enabled, "down"), Some(0));
    assert_eq!(menu_nav(None, &enabled, "up"), Some(3));
    assert_eq!(menu_nav(Some(0), &enabled, "up"), Some(3));
    assert_eq!(menu_nav(Some(2), &enabled, "home"), Some(0));
    assert_eq!(menu_nav(Some(0), &enabled, "end"), Some(3));
    assert_eq!(menu_nav(Some(0), &[false, false], "down"), None);
    assert_eq!(menu_nav(Some(0), &enabled, "x"), None);
}

#[test]
fn recent_locations_highlight_stays_inside_the_list() {
    assert_eq!(recents_nav(None, 3, "down"), Some(Some(0)));
    assert_eq!(recents_nav(Some(2), 3, "down"), Some(Some(2)));
    assert_eq!(recents_nav(Some(0), 3, "up"), Some(None));
    assert_eq!(recents_nav(None, 3, "up"), Some(None));
    assert_eq!(recents_nav(None, 0, "down"), Some(None));
    assert_eq!(recents_nav(None, 3, "x"), None);
}

#[test]
fn the_menu_height_grows_with_its_items() {
    assert!(menu_height(8) > menu_height(2));
}

#[test]
fn load_more_boundary_is_strictly_fewer_than_the_distance() {
    // 40 rows left is not near (the rule is `<`), 39 is.
    assert!(!near_end(60, 100, 40));
    assert!(near_end(61, 100, 40));
    // The very last row, an empty list and a short list.
    assert!(near_end(99, 100, 40));
    assert!(near_end(0, 0, 40));
    assert!(near_end(0, 10, 40));
    // A zero distance is never near.
    assert!(!near_end(99, 100, 0));
}

#[test]
fn keyboard_moves_scroll_the_minimum() {
    // 220 px viewport = 10 rows of 22 px; scrolled down by 5 rows: rows 5..=14 are visible.
    let scrolled = 110.;
    assert_eq!(scroll_edge_for(5, scrolled, 220., 22.), None);
    assert_eq!(scroll_edge_for(14, scrolled, 220., 22.), None);
    assert_eq!(scroll_edge_for(4, scrolled, 220., 22.), Some(ScrollEdge::Top));
    assert_eq!(scroll_edge_for(15, scrolled, 220., 22.), Some(ScrollEdge::Bottom));
    // A half-hidden row at the top or bottom counts as not visible.
    assert_eq!(scroll_edge_for(4, 100., 220., 22.), Some(ScrollEdge::Top));
    assert_eq!(scroll_edge_for(14, 100., 220., 22.), Some(ScrollEdge::Bottom));
    // Unmeasured viewport: row 0 is fine, anything else wants the bottom.
    assert_eq!(scroll_edge_for(0, 0., 0., 22.), None);
}
