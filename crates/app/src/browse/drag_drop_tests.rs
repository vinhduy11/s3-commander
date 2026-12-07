use super::*;
use crate::browse::browse_state::BrowseState;
use crate::browse::drag_drop_logic::{HitMap, Rect};
use crate::browse::panel_state::PanelState;
use crate::browse::types::{PanelEntry, PanelSource};
use s3_commander_core::transfer_plan::{Location, Mode, TopItem};

fn state() -> BrowseState {
    let mut state = BrowseState::new();
    state.left = PanelState {
        source: Some(PanelSource::Local),
        path: "/home/u".into(),
        entries: vec![PanelEntry::dir("pics"), PanelEntry::file("a.txt", 1, Some(1)), PanelEntry::file("b.txt", 1, Some(1))],
        marked: ["a.txt", "b.txt"].iter().map(|name| name.to_string()).collect(),
        ..PanelState::empty()
    };
    state.right = PanelState { source: Some(PanelSource::Bucket("alpha".into())), path: "in/".into(), entries: vec![PanelEntry::dir("docs")], ..PanelState::empty() };
    state.profile_id = Some("p1".into());
    state
}

/// Left panel x 0..200, right panel x 200..400; the "docs" folder row of the right panel is its top 20 px.
fn hits() -> HitMap {
    let rect = |left, top, right, bottom| Rect { left, top, right, bottom };
    let mut map = HitMap::default();
    map.add(rect(0.0, 0.0, 200.0, 400.0), HitTarget::body(Side::Left));
    map.add(rect(200.0, 0.0, 400.0, 400.0), HitTarget::body(Side::Right));
    map.add(rect(200.0, 0.0, 400.0, 20.0), HitTarget::row(Side::Right, "docs", true));
    map
}

struct Rig {
    state: BrowseState,
    hits: HitMap,
    drag: DragController,
}

fn rig() -> Rig {
    Rig { state: state(), hits: hits(), drag: DragController::default() }
}

impl Rig {
    fn press(&mut self, side: Side, name: &str, x: f64, y: f64) -> bool {
        self.drag.press_row(side, name, x, y, 0, false)
    }
    fn moved(&mut self, x: f64, y: f64, shift: bool) {
        self.drag.pointer_move(x, y, shift, &self.state, &self.hits);
    }
    fn up(&mut self, x: f64, y: f64, shift: bool) -> Release {
        self.drag.pointer_up(x, y, shift, &self.state, &self.hits)
    }
}

fn item(name: &str) -> TopItem {
    TopItem { name: name.into(), is_dir: false, dest_name: None }
}

#[test]
fn a_press_that_never_moves_4_px_is_a_click_no_ghost_no_drop_and_the_click_is_not_swallowed() {
    let mut rig = rig();
    assert!(rig.press(Side::Left, "a.txt", 100.0, 100.0));
    rig.moved(102.0, 101.0, false);
    assert!(!rig.drag.view().active);
    assert_eq!(rig.up(102.0, 101.0, false), Release { swallow_click: false, action: DropAction::None });
    assert!(!rig.drag.is_pressed());
}

#[test]
fn crossing_the_threshold_shows_a_ghost_labelled_with_the_dragged_set() {
    let mut rig = rig();
    rig.press(Side::Left, "a.txt", 100.0, 100.0);
    rig.moved(130.0, 100.0, false);
    let view = rig.drag.view();
    assert_eq!((view.active, view.label.as_str(), view.x, view.y), (true, "2 items", 130.0, 100.0));
    rig.up(130.0, 100.0, false);
    rig.press(Side::Left, "pics", 0.0, 0.0);
    rig.moved(30.0, 0.0, false);
    assert_eq!(rig.drag.view().label, "pics");
}

#[test]
fn a_plain_drop_on_the_other_panel_copies_through_the_shared_flow_then_clears_the_drag() {
    let mut rig = rig();
    rig.press(Side::Left, "a.txt", 100.0, 100.0);
    rig.moved(300.0, 100.0, false);
    assert_eq!(rig.drag.view().verdict, Some(DropCue::Copy));
    assert_eq!(rig.drag.view().hover, Some(Hover { side: Side::Right, name: None }));
    let release = rig.up(300.0, 100.0, false);
    assert!(release.swallow_click);
    let DropAction::Start { operation, mode } = release.action else { panic!("{release:?}") };
    assert_eq!(mode, Mode::Copy);
    assert_eq!((operation.side, operation.dest_side), (Side::Left, Side::Right));
    assert_eq!(operation.dest, Location::Bucket { bucket: "alpha".into(), prefix: "in/".into() });
    assert_eq!(operation.items, [item("a.txt"), item("b.txt")]);
    assert!(!rig.drag.view().active);
}

#[test]
fn shift_held_at_the_drop_moves_into_the_folder_under_the_pointer() {
    let mut rig = rig();
    rig.press(Side::Left, "a.txt", 100.0, 100.0);
    rig.moved(300.0, 10.0, true);
    assert_eq!(rig.drag.view().verdict, Some(DropCue::Move));
    let DropAction::Start { operation, mode } = rig.up(300.0, 10.0, true).action else { panic!() };
    assert_eq!(mode, Mode::Move);
    assert_eq!(operation.dest, Location::Bucket { bucket: "alpha".into(), prefix: "in/docs/".into() });
}

#[test]
fn pressing_or_releasing_shift_during_the_drag_updates_the_cue() {
    let mut rig = rig();
    rig.press(Side::Left, "a.txt", 100.0, 100.0);
    rig.moved(300.0, 100.0, false);
    rig.drag.shift_changed(true, &rig.state, &rig.hits);
    assert_eq!(rig.drag.view().verdict, Some(DropCue::Move));
    rig.drag.shift_changed(false, &rig.state, &rig.hits);
    assert_eq!(rig.drag.view().verdict, Some(DropCue::Copy));
}

#[test]
fn a_refused_target_runs_nothing_and_gives_the_message() {
    let mut rig = rig();
    rig.press(Side::Left, "a.txt", 100.0, 100.0);
    rig.moved(50.0, 100.0, false);
    assert_eq!(rig.drag.view().verdict, Some(DropCue::Refused));
    assert!(!rig.drag.view().reason.is_empty());
    let DropAction::Refused(message) = rig.up(50.0, 100.0, false).action else { panic!() };
    assert!(!message.is_empty());
}

#[test]
fn a_drop_outside_both_panels_is_silent() {
    let mut rig = rig();
    rig.press(Side::Left, "a.txt", 100.0, 100.0);
    rig.moved(500.0, 500.0, false);
    assert_eq!(rig.drag.view().verdict, None);
    assert_eq!(rig.up(500.0, 500.0, false).action, DropAction::None);
}

#[test]
fn esc_cancels_the_drag_and_the_release_runs_nothing_but_swallows_the_click() {
    let mut rig = rig();
    rig.press(Side::Left, "a.txt", 100.0, 100.0);
    rig.moved(300.0, 100.0, false);
    assert!(rig.drag.escape());
    assert!(!rig.drag.view().active);
    rig.moved(310.0, 100.0, false);
    assert!(!rig.drag.view().active, "a cancelled drag stays cancelled");
    assert_eq!(rig.up(300.0, 100.0, false), Release { swallow_click: true, action: DropAction::None });
}

#[test]
fn escape_without_a_press_is_not_handled() {
    assert!(!DragController::default().escape());
}

#[test]
fn does_not_start_while_a_dialog_is_open_nor_from_the_up_row_and_only_the_primary_button_starts_a_drag() {
    let mut rig = rig();
    assert!(!rig.drag.press_row(Side::Left, "a.txt", 0.0, 0.0, 0, true));
    rig.moved(50.0, 0.0, false);
    assert!(!rig.drag.view().active);
    assert!(!rig.drag.press_row(Side::Left, "..", 0.0, 0.0, 0, false));
    assert!(!rig.drag.press_row(Side::Left, "a.txt", 0.0, 0.0, 2, false));
    assert!(!rig.drag.is_pressed());
}

#[test]
fn a_press_on_a_name_that_is_not_listed_never_becomes_a_drag() {
    let mut rig = rig();
    rig.press(Side::Left, "ghost", 0.0, 0.0);
    rig.moved(50.0, 0.0, false);
    assert!(!rig.drag.view().active);
    assert!(!rig.drag.is_pressed());
}

#[test]
fn abort_clears_everything_pointer_cancel_and_window_blur() {
    let mut rig = rig();
    rig.press(Side::Left, "a.txt", 100.0, 100.0);
    rig.moved(300.0, 100.0, false);
    rig.drag.abort();
    assert!(!rig.drag.view().active && !rig.drag.is_pressed());
}

#[test]
fn a_new_press_replaces_an_unfinished_one() {
    let mut rig = rig();
    rig.press(Side::Left, "a.txt", 100.0, 100.0);
    rig.moved(130.0, 100.0, false);
    rig.press(Side::Left, "pics", 0.0, 0.0);
    assert!(!rig.drag.view().active);
}

#[test]
fn the_highlight_marks_the_hovered_panel_body_or_folder_row_with_the_cue() {
    let mut rig = rig();
    rig.press(Side::Left, "a.txt", 100.0, 100.0);
    rig.moved(300.0, 100.0, false);
    assert_eq!(drop_highlight(rig.drag.view(), Side::Right), DropHighlight { panel_cue: Some(DropCue::Copy), row_name: None, row_cue: None });
    assert_eq!(drop_highlight(rig.drag.view(), Side::Left), DropHighlight::default());
    rig.moved(300.0, 10.0, false);
    assert_eq!(drop_highlight(rig.drag.view(), Side::Right), DropHighlight { panel_cue: None, row_name: Some("docs".into()), row_cue: Some(DropCue::Copy) });
}

#[test]
fn auto_scroll_asks_for_a_step_when_the_pointer_rests_near_the_edge_of_the_hovered_list() {
    let mut rig = rig();
    rig.press(Side::Left, "a.txt", 100.0, 100.0);
    rig.moved(300.0, 395.0, false);
    let lists = |_side: Side| Some(Edges { top: 0.0, bottom: 400.0 });
    let Some((side, step)) = rig.drag.scroll_request(&rig.hits, &lists) else { panic!() };
    assert_eq!(side, Side::Right);
    assert!(step > 0);
    rig.moved(300.0, 200.0, false);
    assert_eq!(rig.drag.scroll_request(&rig.hits, &lists), None);
}
