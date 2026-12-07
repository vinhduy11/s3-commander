use super::*;
use crate::browse::browse_state::BrowseState;
use crate::browse::drag_drop_logic::{HitMap, Rect};
use crate::browse::panel_state::PanelState;
use crate::browse::types::PanelSource;
use s3_commander_core::local::DroppedPath;

fn state() -> BrowseState {
    let mut state = BrowseState::new();
    state.left = PanelState { source: Some(PanelSource::Local), path: "/home/u".into(), ..PanelState::empty() };
    state.right = PanelState { source: Some(PanelSource::Bucket("alpha".into())), path: "in/".into(), ..PanelState::empty() };
    state.profile_id = Some("p1".into());
    state
}
fn body(side: Side) -> HitTarget {
    HitTarget::body(side)
}
fn bucket(prefix: &str) -> Location {
    Location::Bucket { bucket: "alpha".into(), prefix: prefix.into() }
}
fn dropped(parent: &str, name: &str, is_dir: bool) -> DroppedPath {
    DroppedPath { parent: parent.into(), name: name.into(), is_dir }
}
fn item(name: &str, is_dir: bool) -> TopItem {
    TopItem { name: name.into(), is_dir, dest_name: None }
}

// ---- physical position to panel

#[test]
fn divides_by_device_pixel_ratio() {
    assert_eq!(physical_to_css(Point { x: 200.0, y: 100.0 }, 2.0), Point { x: 100.0, y: 50.0 });
    assert_eq!(physical_to_css(Point { x: 150.0, y: 90.0 }, 1.5), Point { x: 100.0, y: 60.0 });
    assert_eq!(physical_to_css(Point { x: 10.0, y: 10.0 }, 0.0), Point { x: 10.0, y: 10.0 });
}

#[test]
fn hit_tests_at_the_css_position() {
    let mut map = HitMap::default();
    map.add(Rect { left: 0.0, top: 0.0, right: 400.0, bottom: 400.0 }, body(Side::Right));
    map.add(Rect { left: 290.0, top: 140.0, right: 310.0, bottom: 160.0 }, HitTarget::row(Side::Right, "docs", true));
    // physical (600, 300) at ratio 2 is css (300, 150)
    assert_eq!(locate_os_drop(&map, Point { x: 600.0, y: 300.0 }, 2.0), Some(HitTarget { side: Side::Right, name: Some("docs".into()), is_dir: true, is_up: false }));
    assert_eq!(locate_os_drop(&map, Point { x: 1000.0, y: 1000.0 }, 2.0), None);
}

// ---- resolveOsDropTarget

#[test]
fn uploads_to_the_server_panel_body_or_a_folder_row() {
    assert_eq!(resolve_os_drop_target(&state(), Some(&body(Side::Right))), OsTarget::Upload { dest_side: Side::Right, dest: bucket("in/") });
    assert_eq!(resolve_os_drop_target(&state(), Some(&HitTarget::row(Side::Right, "docs", true))), OsTarget::Upload { dest_side: Side::Right, dest: bucket("in/docs/") });
    assert_eq!(resolve_os_drop_target(&state(), Some(&HitTarget::row(Side::Right, "r.txt", false))), OsTarget::Upload { dest_side: Side::Right, dest: bucket("in/") });
}

#[test]
fn ignores_a_local_panel_an_empty_panel_the_up_row_and_the_outside_with_a_message_where_useful() {
    let OsTarget::Ignore(message) = resolve_os_drop_target(&state(), Some(&body(Side::Left))) else { panic!() };
    assert!(message.to_lowercase().contains("server"), "{message}");
    let mut empty = state();
    empty.right = PanelState::empty();
    let OsTarget::Ignore(message) = resolve_os_drop_target(&empty, Some(&body(Side::Right))) else { panic!() };
    assert!(message.to_lowercase().contains("source"), "{message}");
    assert!(matches!(resolve_os_drop_target(&state(), Some(&HitTarget::up(Side::Right))), OsTarget::Ignore(message) if !message.is_empty()));
    assert_eq!(resolve_os_drop_target(&state(), None), OsTarget::Ignore(String::new()));
}

#[test]
fn the_hover_cue_is_copy_over_a_target_that_takes_the_drop_and_refused_elsewhere() {
    assert_eq!(os_hover(&state(), Some(&HitTarget::row(Side::Right, "docs", true))), Some((Hover { side: Side::Right, name: Some("docs".into()) }, DropCue::Copy)));
    assert_eq!(os_hover(&state(), Some(&body(Side::Left))), Some((Hover { side: Side::Left, name: None }, DropCue::Refused)));
    assert_eq!(os_hover(&state(), Some(&HitTarget::up(Side::Right))), Some((Hover { side: Side::Right, name: None }, DropCue::Refused)));
    assert_eq!(os_hover(&state(), None), None);
}

// ---- groupByParent

#[test]
fn builds_items_relative_to_the_one_shared_parent() {
    assert_eq!(group_by_parent(&[dropped("/x", "a.txt", false), dropped("/x", "d", true)]), Ok(("/x".to_string(), vec![item("a.txt", false), item("d", true)])));
}

#[test]
fn refuses_items_from_different_folders_and_an_empty_drop() {
    assert!(group_by_parent(&[dropped("/x", "a", false), dropped("/y", "b", false)]).is_err());
    assert_eq!(group_by_parent(&[]), Err("Nothing to drop".to_string()));
}
