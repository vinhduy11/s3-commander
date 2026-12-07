//! Keyboard to command mapping of a panel (port of `onKeyDown` in file_panel.tsx), free of GPUI types.
//! The view feeds the key name, the typed character and the modifiers and runs the returned command.

use crate::browse::browse_state::PatternMode;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mods {
    /// Cmd on macOS, Ctrl elsewhere.
    pub cmd_or_ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveTo {
    Next,
    Prev,
    PageDown,
    PageUp,
    First,
    Last,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelCmd {
    /// `extend`: Shift keeps the marked range from the anchor.
    Move { to: MoveTo, extend: bool },
    Open,
    Up,
    /// Space and Insert: toggle the mark of the cursor row, then step down.
    MarkAndNext,
    InvertSelection,
    Pattern(PatternMode),
    MarkAll,
    ClearMarks,
    SwitchPanel,
    EditPath,
    ContextMenu,
}

/// `key` is GPUI's key name ("down", "enter", "f10", ...), `key_char` the typed character (for + - *).
pub fn panel_cmd(key: &str, key_char: Option<&str>, mods: Mods) -> Option<PanelCmd> {
    if mods.alt {
        return None;
    }
    if mods.cmd_or_ctrl {
        return match key {
            "l" if !mods.shift => Some(PanelCmd::EditPath),
            "a" if !mods.shift => Some(PanelCmd::MarkAll),
            _ => None,
        };
    }
    let step = |to| Some(PanelCmd::Move { to, extend: mods.shift });
    match key {
        "down" => step(MoveTo::Next),
        "up" => step(MoveTo::Prev),
        "pagedown" => step(MoveTo::PageDown),
        "pageup" => step(MoveTo::PageUp),
        "home" => step(MoveTo::First),
        "end" => step(MoveTo::Last),
        "enter" => Some(PanelCmd::Open),
        "backspace" => Some(PanelCmd::Up),
        "space" | "insert" => Some(PanelCmd::MarkAndNext),
        "tab" => Some(PanelCmd::SwitchPanel),
        "escape" => Some(PanelCmd::ClearMarks),
        "menu" => Some(PanelCmd::ContextMenu),
        "f10" if mods.shift => Some(PanelCmd::ContextMenu),
        _ => match key_char {
            Some("*") => Some(PanelCmd::InvertSelection),
            Some("+") => Some(PanelCmd::Pattern(PatternMode::Select)),
            Some("-") => Some(PanelCmd::Pattern(PatternMode::Deselect)),
            _ => None,
        },
    }
}

/// Row index a move lands on (the store clamps again, this keeps the number sane).
pub fn move_target(to: MoveTo, cursor: usize, row_count: usize, page: usize) -> usize {
    let last = row_count.saturating_sub(1);
    match to {
        MoveTo::Next => (cursor + 1).min(last),
        MoveTo::Prev => cursor.saturating_sub(1),
        MoveTo::PageDown => (cursor + page).min(last),
        MoveTo::PageUp => cursor.saturating_sub(page),
        MoveTo::First => 0,
        MoveTo::Last => last,
    }
}

/// Rows a PageUp/PageDown moves: the viewport minus one row, at least one.
pub fn page_rows(viewport_px: f64, row_px: f64) -> usize {
    ((viewport_px / row_px).floor() as usize).saturating_sub(1).max(1)
}

#[cfg(test)]
#[path = "keymap_tests.rs"]
mod tests;
