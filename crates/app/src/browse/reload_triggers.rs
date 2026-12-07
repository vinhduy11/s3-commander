//! When a panel reloads on its own: Cmd/Ctrl+R (the active panel) and the window regaining focus
//! (Local panels, silently). Only the decisions live here; the view feeds the key and focus events and
//! calls `BrowseStore::reload_panel` for what these functions return.

use super::browse_state::BrowseState;
use super::types::{PanelSource, Side};

pub const FOCUS_RELOAD_DELAY_MS: u64 = 1000;

/// What is open or active in the window, supplied by the view.
#[derive(Debug, Clone, Copy, Default)]
pub struct Gate {
    /// A dialog or the viewer is open.
    pub overlay_open: bool,
    pub menu_open: bool,
    /// The key came from a text input.
    pub typing: bool,
    pub dragging: bool,
    /// A rubber band rectangle is being drawn.
    pub banding: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct KeyInput<'a> {
    pub key: &'a str,
    pub cmd_or_ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyAction {
    /// Not the reload key.
    Ignore,
    /// The reload key while something blocks it: eat the key (a webview must never reload) but do nothing.
    Swallow,
    Reload(Side),
}

pub fn reload_key_action(input: KeyInput, gate: &Gate, state: &BrowseState) -> KeyAction {
    if !input.cmd_or_ctrl || input.shift || input.alt || !input.key.eq_ignore_ascii_case("r") {
        return KeyAction::Ignore;
    }
    if gate.overlay_open || gate.menu_open || gate.typing { KeyAction::Swallow } else { KeyAction::Reload(state.active) }
}

/// Local panels that are not loading, unless something is open or being dragged. Server panels never.
pub fn sides_to_reload_on_focus(state: &BrowseState, gate: &Gate) -> Vec<Side> {
    if gate.overlay_open || gate.dragging || gate.banding {
        return Vec::new();
    }
    Side::BOTH.into_iter().filter(|&side| state.panel(side).source == Some(PanelSource::Local) && !state.panel(side).loading).collect()
}

/// The user usually changes files in Finder and comes back: wait for focus to settle, then reload once.
#[derive(Debug, Default)]
pub struct FocusDebounce {
    due_at: Option<u64>,
}

impl FocusDebounce {
    pub fn on_focus(&mut self, now_ms: u64) {
        self.due_at = Some(now_ms + FOCUS_RELOAD_DELAY_MS);
    }

    pub fn cancel(&mut self) {
        self.due_at = None;
    }

    /// True once, when the delay since the last focus has passed.
    pub fn poll(&mut self, now_ms: u64) -> bool {
        let due = self.due_at.is_some_and(|due| now_ms >= due);
        if due {
            self.due_at = None;
        }
        due
    }
}

#[cfg(test)]
#[path = "reload_triggers_tests.rs"]
mod tests;
