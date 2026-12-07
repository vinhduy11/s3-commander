use super::*;
use crate::browse::browse_state::BrowseState;
use crate::browse::panel_state::PanelState;
use crate::browse::types::{PanelEntry, PanelSource};
use s3_commander_core::transfer_plan::{Location, Mode, TopItem};

fn dir(name: &str) -> PanelEntry {
    PanelEntry::dir(name)
}
fn file(name: &str) -> PanelEntry {
    PanelEntry::file(name, 1, Some(1))
}
fn local(path: &str, entries: Vec<PanelEntry>) -> PanelState {
    PanelState { source: Some(PanelSource::Local), path: path.into(), entries, ..PanelState::empty() }
}
fn bucket(prefix: &str, entries: Vec<PanelEntry>) -> PanelState {
    PanelState { source: Some(PanelSource::Bucket("alpha".into())), path: prefix.into(), entries, ..PanelState::empty() }
}
fn state() -> BrowseState {
    let mut state = BrowseState::new();
    state.left = local("/home/u", vec![dir("docs"), dir("docs2"), dir("pics"), file("a.txt"), file("b.txt")]);
    state.right = bucket("in/", vec![dir("docs"), file("r.txt")]);
    state.profile_id = Some("p1".into());
    state
}
fn body(side: Side) -> HitTarget {
    HitTarget::body(side)
}
fn folder(side: Side, name: &str) -> HitTarget {
    HitTarget::row(side, name, true)
}
fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|name| name.to_string()).collect()
}
fn drop_of(state: &BrowseState, from: Side, list: &[&str], to: HitTarget, shift: bool) -> Verdict {
    resolve_drop(state, &DropRequest { from, names: names(list), to, shift })
}
fn item(name: &str, is_dir: bool) -> TopItem {
    TopItem { name: name.into(), is_dir, dest_name: None }
}
fn dest_of(verdict: &Verdict) -> Location {
    match verdict {
        Verdict::Drop { operation, .. } => operation.dest.clone(),
        Verdict::Refused(reason) => panic!("refused: {reason}"),
    }
}
fn reason(verdict: &Verdict) -> String {
    match verdict {
        Verdict::Refused(reason) => reason.clone(),
        Verdict::Drop { .. } => String::new(),
    }
}

// ---- pointer threshold

#[test]
fn does_not_start_a_drag_below_4_px_and_starts_at_4_px() {
    assert!(!exceeds_threshold(Point { x: 10.0, y: 10.0 }, Point { x: 12.0, y: 11.0 }));
    assert!(!exceeds_threshold(Point { x: 10.0, y: 10.0 }, Point { x: 10.0, y: 10.0 }));
    assert!(exceeds_threshold(Point { x: 10.0, y: 10.0 }, Point { x: 14.0, y: 10.0 }));
    assert!(exceeds_threshold(Point { x: 10.0, y: 10.0 }, Point { x: 7.0, y: 13.0 }));
}

// ---- autoScrollStep

const RECT: Edges = Edges { top: 100.0, bottom: 400.0 };

#[test]
fn auto_scroll_is_zero_away_from_the_edges_negative_near_the_top_positive_near_the_bottom() {
    assert_eq!(auto_scroll_step(250.0, RECT), 0);
    assert!(auto_scroll_step(105.0, RECT) < 0);
    assert!(auto_scroll_step(395.0, RECT) > 0);
}

#[test]
fn auto_scroll_grows_towards_the_edge_and_is_capped() {
    assert!(auto_scroll_step(101.0, RECT).abs() > auto_scroll_step(120.0, RECT).abs());
    assert!(auto_scroll_step(0.0, RECT).abs() <= auto_scroll_step(100.0, RECT).abs());
}

// ---- dragSet

#[test]
fn drag_set_is_the_marked_rows_in_listing_order_when_the_dragged_row_is_marked() {
    let mut panel = state().left;
    panel.marked = ["b.txt", "a.txt"].iter().map(|name| name.to_string()).collect();
    assert_eq!(drag_set(&panel, "b.txt"), names(&["a.txt", "b.txt"]));
}

#[test]
fn drag_set_is_just_the_dragged_row_when_it_is_not_marked_even_with_other_marks() {
    let mut panel = state().left;
    panel.marked = ["a.txt"].iter().map(|name| name.to_string()).collect();
    assert_eq!(drag_set(&panel, "docs"), names(&["docs"]));
}

#[test]
fn drag_set_never_contains_the_up_row_or_an_unknown_name() {
    assert!(drag_set(&state().left, "..").is_empty());
    assert!(drag_set(&state().left, "ghost").is_empty());
}

// ---- hit testing (the TS suite asks the DOM; here the views register rectangles)

fn rect(left: f64, top: f64, right: f64, bottom: f64) -> Rect {
    Rect { left, top, right, bottom }
}
fn map() -> HitMap {
    let mut map = HitMap::default();
    map.add(rect(0.0, 0.0, 100.0, 100.0), HitTarget::body(Side::Left));
    map.add(rect(0.0, 0.0, 100.0, 20.0), HitTarget::row(Side::Left, "docs", true));
    map.add(rect(0.0, 20.0, 100.0, 40.0), HitTarget::up(Side::Left));
    map.add(rect(0.0, 40.0, 100.0, 60.0), HitTarget::row(Side::Left, "a.txt", false));
    map
}

#[test]
fn maps_a_row_to_its_panel_name_and_kind() {
    let map = map();
    assert_eq!(map.hit(10.0, 10.0), Some(HitTarget { side: Side::Left, name: Some("docs".into()), is_dir: true, is_up: false }));
    assert_eq!(map.hit(10.0, 30.0), Some(HitTarget { side: Side::Left, name: Some("..".into()), is_dir: true, is_up: true }));
    assert_eq!(map.hit(10.0, 50.0), Some(HitTarget { side: Side::Left, name: Some("a.txt".into()), is_dir: false, is_up: false }));
}

#[test]
fn maps_blank_panel_space_to_the_panel_body_and_outside_to_none() {
    let map = map();
    assert_eq!(map.hit(10.0, 80.0), Some(HitTarget { side: Side::Left, name: None, is_dir: false, is_up: false }));
    assert_eq!(map.hit(500.0, 500.0), None);
    assert_eq!(HitMap::default().hit(0.0, 0.0), None);
}

#[test]
fn a_hit_map_is_a_hit_tester() {
    let map = map();
    let tester: &dyn HitTester = &map;
    assert_eq!(tester.hit(10.0, 10.0).and_then(|hit| hit.name), Some("docs".into()));
}

// ---- resolveDrop mapping

#[test]
fn a_plain_drop_on_the_other_panel_body_copies_to_its_current_path() {
    let verdict = drop_of(&state(), Side::Left, &["a.txt"], body(Side::Right), false);
    assert_eq!(
        verdict,
        Verdict::Drop {
            mode: Mode::Copy,
            operation: Operation {
                side: Side::Left,
                dest_side: Side::Right,
                source: Location::Local { path: "/home/u".into() },
                dest: Location::Bucket { bucket: "alpha".into(), prefix: "in/".into() },
                items: vec![item("a.txt", false)],
            },
        }
    );
}

#[test]
fn shift_at_drop_moves() {
    let verdict = drop_of(&state(), Side::Left, &["a.txt", "docs"], body(Side::Right), true);
    let Verdict::Drop { mode, operation } = verdict else { panic!("refused") };
    assert_eq!(mode, Mode::Move);
    assert_eq!(operation.items, [item("a.txt", false), item("docs", true)]);
}

#[test]
fn dropping_on_a_folder_row_targets_that_folder_inside_the_panel_location() {
    let to_server = drop_of(&state(), Side::Left, &["a.txt"], folder(Side::Right, "docs"), false);
    assert_eq!(dest_of(&to_server), Location::Bucket { bucket: "alpha".into(), prefix: "in/docs/".into() });
    let to_local = drop_of(&state(), Side::Right, &["r.txt"], folder(Side::Left, "pics"), false);
    assert_eq!(dest_of(&to_local), Location::Local { path: "/home/u/pics".into() });
    let Verdict::Drop { operation, .. } = to_local else { panic!() };
    assert_eq!(operation.source, Location::Bucket { bucket: "alpha".into(), prefix: "in/".into() });
}

#[test]
fn dropping_on_a_file_row_of_the_other_panel_acts_as_the_panel_body() {
    let verdict = drop_of(&state(), Side::Left, &["a.txt"], HitTarget::row(Side::Right, "r.txt", false), false);
    assert_eq!(dest_of(&verdict), Location::Bucket { bucket: "alpha".into(), prefix: "in/".into() });
}

#[test]
fn within_the_same_panel_a_folder_row_means_move_into_it_with_or_without_shift() {
    for shift in [false, true] {
        let verdict = drop_of(&state(), Side::Left, &["a.txt"], folder(Side::Left, "pics"), shift);
        let Verdict::Drop { mode, operation } = &verdict else { panic!("refused") };
        assert_eq!(*mode, Mode::Move);
        assert_eq!(operation.dest, Location::Local { path: "/home/u/pics".into() });
        assert_eq!(operation.dest_side, Side::Left);
    }
}

// ---- resolveDrop refusals

#[test]
fn refuses_the_same_panel_body_and_a_same_panel_file_row() {
    assert!(!reason(&drop_of(&state(), Side::Left, &["a.txt"], body(Side::Left), false)).is_empty());
    assert!(!reason(&drop_of(&state(), Side::Left, &["a.txt"], HitTarget::row(Side::Left, "b.txt", false), false)).is_empty());
}

#[test]
fn refuses_a_folder_dropped_onto_itself() {
    assert!(reason(&drop_of(&state(), Side::Left, &["docs", "a.txt"], folder(Side::Left, "docs"), false)).contains("itself"));
}

#[test]
fn refuses_a_folder_dropped_into_its_own_child_other_panel_shows_the_same_place() {
    let mut both = state();
    both.right = local("/home/u/docs/deep", vec![]);
    let text = reason(&drop_of(&both, Side::Left, &["docs"], body(Side::Right), false));
    assert!(text.contains("itself") || text.contains("inside"), "{text}");
    let mut inside = state();
    inside.right = local("/home/u", vec![dir("docs")]);
    let text = reason(&drop_of(&inside, Side::Left, &["docs"], folder(Side::Right, "docs"), false));
    assert!(text.contains("itself") || text.contains("inside"), "{text}");
}

#[test]
fn does_not_mistake_a_sibling_with_the_same_name_prefix_for_a_child() {
    let mut sibling = state();
    sibling.right = local("/home/u/docs2", vec![]);
    assert!(matches!(drop_of(&sibling, Side::Left, &["docs"], body(Side::Right), false), Verdict::Drop { .. }));
}

#[test]
fn refuses_a_server_folder_into_its_own_child_prefix() {
    let mut nested = state();
    nested.left = bucket("a/", vec![dir("b")]);
    nested.right = bucket("a/b/c/", vec![]);
    assert!(matches!(drop_of(&nested, Side::Left, &["b"], body(Side::Right), false), Verdict::Refused(_)));
}

#[test]
fn refuses_both_panels_showing_the_same_folder() {
    let mut same = state();
    same.right = local("/home/u", vec![]);
    assert!(matches!(drop_of(&same, Side::Left, &["a.txt"], body(Side::Right), false), Verdict::Refused(_)));
}

#[test]
fn refuses_the_up_row() {
    let up = HitTarget::up(Side::Left);
    assert!(reason(&drop_of(&state(), Side::Right, &["r.txt"], up, false)).contains(".."));
}

#[test]
fn refuses_when_the_destination_panel_has_no_source() {
    let mut none = state();
    none.right = PanelState::empty();
    assert!(reason(&drop_of(&none, Side::Left, &["a.txt"], body(Side::Right), false)).to_lowercase().contains("source"));
}

#[test]
fn refuses_an_empty_set() {
    assert!(matches!(drop_of(&state(), Side::Left, &[], body(Side::Right), false), Verdict::Refused(_)));
}
