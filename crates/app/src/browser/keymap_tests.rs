use super::*;
use crate::browse::browse_state::PatternMode;

const NONE: Mods = Mods { cmd_or_ctrl: false, shift: false, alt: false };
const SHIFT: Mods = Mods { shift: true, ..NONE };
const MOD: Mods = Mods { cmd_or_ctrl: true, ..NONE };

#[test]
fn arrows_move_and_shift_extends() {
    assert_eq!(panel_cmd("down", None, NONE), Some(PanelCmd::Move { to: MoveTo::Next, extend: false }));
    assert_eq!(panel_cmd("up", None, SHIFT), Some(PanelCmd::Move { to: MoveTo::Prev, extend: true }));
    assert_eq!(panel_cmd("pagedown", None, NONE), Some(PanelCmd::Move { to: MoveTo::PageDown, extend: false }));
    assert_eq!(panel_cmd("pageup", None, NONE), Some(PanelCmd::Move { to: MoveTo::PageUp, extend: false }));
    assert_eq!(panel_cmd("home", None, SHIFT), Some(PanelCmd::Move { to: MoveTo::First, extend: true }));
    assert_eq!(panel_cmd("end", None, NONE), Some(PanelCmd::Move { to: MoveTo::Last, extend: false }));
}

#[test]
fn open_up_mark_and_tab() {
    assert_eq!(panel_cmd("enter", None, NONE), Some(PanelCmd::Open));
    assert_eq!(panel_cmd("backspace", None, NONE), Some(PanelCmd::Up));
    assert_eq!(panel_cmd("space", Some(" "), NONE), Some(PanelCmd::MarkAndNext));
    assert_eq!(panel_cmd("insert", None, NONE), Some(PanelCmd::MarkAndNext));
    assert_eq!(panel_cmd("tab", None, NONE), Some(PanelCmd::SwitchPanel));
    assert_eq!(panel_cmd("tab", None, SHIFT), Some(PanelCmd::SwitchPanel));
    assert_eq!(panel_cmd("escape", None, NONE), Some(PanelCmd::ClearMarks));
}

#[test]
fn pattern_keys_use_the_typed_character() {
    // "+" is shift+"=" on a US keyboard: the character decides, not the key name.
    assert_eq!(panel_cmd("=", Some("+"), SHIFT), Some(PanelCmd::Pattern(PatternMode::Select)));
    assert_eq!(panel_cmd("-", Some("-"), NONE), Some(PanelCmd::Pattern(PatternMode::Deselect)));
    assert_eq!(panel_cmd("8", Some("*"), SHIFT), Some(PanelCmd::InvertSelection));
    assert_eq!(panel_cmd("a", Some("a"), NONE), None);
}

#[test]
fn modifier_shortcuts() {
    assert_eq!(panel_cmd("a", Some("a"), MOD), Some(PanelCmd::MarkAll));
    assert_eq!(panel_cmd("l", Some("l"), MOD), Some(PanelCmd::EditPath));
    assert_eq!(panel_cmd("down", None, MOD), None);
    assert_eq!(panel_cmd("r", Some("r"), MOD), None); // reload has its own gate
    assert_eq!(panel_cmd("-", Some("-"), MOD), None);
}

#[test]
fn context_menu_keys() {
    assert_eq!(panel_cmd("menu", None, NONE), Some(PanelCmd::ContextMenu));
    assert_eq!(panel_cmd("f10", None, SHIFT), Some(PanelCmd::ContextMenu));
    assert_eq!(panel_cmd("f10", None, NONE), None);
}

#[test]
fn alt_disables_every_command() {
    assert_eq!(panel_cmd("down", None, Mods { alt: true, ..NONE }), None);
}

#[test]
fn move_target_clamps_to_the_rows() {
    assert_eq!(move_target(MoveTo::Next, 2, 3, 10), 2);
    assert_eq!(move_target(MoveTo::Next, 0, 3, 10), 1);
    assert_eq!(move_target(MoveTo::Prev, 0, 3, 10), 0);
    assert_eq!(move_target(MoveTo::PageDown, 1, 100, 9), 10);
    assert_eq!(move_target(MoveTo::PageUp, 4, 100, 9), 0);
    assert_eq!(move_target(MoveTo::First, 7, 100, 9), 0);
    assert_eq!(move_target(MoveTo::Last, 7, 100, 9), 99);
    assert_eq!(move_target(MoveTo::Last, 0, 0, 9), 0);
}

#[test]
fn a_page_is_the_viewport_minus_one_row_and_at_least_one() {
    assert_eq!(page_rows(440., 22.), 19);
    assert_eq!(page_rows(10., 22.), 1);
    assert_eq!(page_rows(0., 22.), 1);
}
