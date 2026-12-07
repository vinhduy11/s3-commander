//! In-app drag and drop between and within the panels as a pointer-driven state machine
//!, with no GPUI types and no event wiring: the phase 4b views feed it the pointer
//! (`press_row` on a mouse-down over a row, `pointer_move`, `pointer_up`, `escape`, `shift_changed`,
//! `abort` for a cancelled pointer or a lost window focus), and draw `view()` (the ghost label, the cue
//! on the hovered panel or folder row, see `drop_highlight`). A press becomes a drag after
//! `DRAG_THRESHOLD_PX` of movement; a press that never moves stays an ordinary click.
//!
//! The controller never starts an operation itself: `pointer_up` returns what to do (`DropAction`),
//! and the caller passes `Start` to `OpsFlow::start_transfer_of`, the same flow as F5 and F6, and shows a
//! `Refused` message as a toast. Auto-scroll is asked for with `scroll_request` on a timer while the
//! pointer rests near a list edge. What is under the pointer comes from a `HitTester` the views feed.

use s3_commander_core::transfer_plan::Mode;

use super::browse_state::BrowseState;
use super::drag_drop_logic::{DropRequest, Edges, HitTarget, HitTester, Point, Verdict, auto_scroll_step, drag_set, exceeds_threshold, resolve_drop};
use super::ops_targets::Operation;
use super::types::Side;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropCue {
    Copy,
    Move,
    Refused,
}

impl DropCue {
    /// The short text beside the ghost when there is no refusal reason.
    pub fn label(self) -> &'static str {
        match self {
            DropCue::Copy => "Copy",
            DropCue::Move => "Move",
            DropCue::Refused => "Not allowed",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Hover {
    pub side: Side,
    /// The folder row under the pointer, or none for the panel body.
    pub name: Option<String>,
}

/// What the ghost and the highlights draw.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DragView {
    /// A drag is in progress: the ghost is shown.
    pub active: bool,
    pub x: f64,
    pub y: f64,
    pub label: String,
    pub hover: Option<Hover>,
    pub verdict: Option<DropCue>,
    pub reason: String,
}

impl DragView {
    /// The text beside the ghost: the refusal reason, else Copy or Move.
    pub fn cue_text(&self) -> Option<&str> {
        let cue = self.verdict?;
        Some(if cue == DropCue::Refused && !self.reason.is_empty() { &self.reason } else { cue.label() })
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct DropHighlight {
    pub panel_cue: Option<DropCue>,
    pub row_name: Option<String>,
    pub row_cue: Option<DropCue>,
}

/// Row-level hover for a panel's folder rows and body: what the panel should highlight.
pub fn drop_highlight(view: &DragView, side: Side) -> DropHighlight {
    match (&view.hover, view.verdict) {
        (Some(hover), Some(cue)) if hover.side == side => match &hover.name {
            None => DropHighlight { panel_cue: Some(cue), ..Default::default() },
            Some(name) => DropHighlight { row_name: Some(name.clone()), row_cue: Some(cue), ..Default::default() },
        },
        _ => DropHighlight::default(),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum DropAction {
    /// Nothing to do (a click, a cancelled drag, a drop outside both panels).
    None,
    /// Start this transfer through `OpsFlow::start_transfer_of`.
    Start { operation: Operation, mode: Mode },
    /// Show this message; nothing runs.
    Refused(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    /// A drag ended (dropped or cancelled): the click the browser sends after the release must be ignored.
    pub swallow_click: bool,
    pub action: DropAction,
}

struct Press {
    side: Side,
    name: String,
    at: Point,
}

struct Session {
    side: Side,
    names: Vec<String>,
}

#[derive(Default)]
struct Last {
    at: Option<Point>,
    shift: bool,
}

#[derive(Default)]
pub struct DragController {
    press: Option<Press>,
    session: Option<Session>,
    cancelled: bool,
    last: Last,
    view: DragView,
}

impl DragController {
    pub fn view(&self) -> &DragView {
        &self.view
    }

    /// A button is down on a row (it may still become a click).
    pub fn is_pressed(&self) -> bool {
        self.press.is_some()
    }

    /// Start tracking a press on a row. False when it cannot start a drag (not the primary button, "..", a dialog open).
    pub fn press_row(&mut self, side: Side, name: &str, x: f64, y: f64, button: u8, dialog_open: bool) -> bool {
        if button != 0 || name == ".." || dialog_open {
            return false;
        }
        if self.press.is_some() {
            self.end_all();
        }
        let at = Point { x, y };
        self.press = Some(Press { side, name: name.to_string(), at });
        self.last = Last { at: Some(at), shift: false };
        true
    }

    fn end_all(&mut self) {
        *self = Self::default();
    }

    /// The pointer moved (also call it for a window-level move so a drag leaving the panel keeps going).
    pub fn pointer_move(&mut self, x: f64, y: f64, shift: bool, state: &BrowseState, hit: &dyn HitTester) {
        self.last = Last { at: Some(Point { x, y }), shift };
        if self.cancelled {
            return;
        }
        if self.session.is_none() {
            let Some(press) = &self.press else { return };
            if !exceeds_threshold(press.at, Point { x, y }) {
                return;
            }
            let names = drag_set(state.panel(press.side), &press.name);
            if names.is_empty() {
                return self.end_all();
            }
            self.session = Some(Session { side: press.side, names });
        }
        self.refresh_view(state, hit);
    }

    /// Shift pressed or released while dragging: the cue (copy or move) follows.
    pub fn shift_changed(&mut self, shift: bool, state: &BrowseState, hit: &dyn HitTester) {
        if self.session.is_some() {
            self.last.shift = shift;
            self.refresh_view(state, hit);
        }
    }

    /// Esc cancels the drag; true when a press was being tracked (the key is consumed).
    pub fn escape(&mut self) -> bool {
        if self.press.is_none() {
            return false;
        }
        self.cancelled = true;
        self.session = None;
        self.view = DragView::default();
        true
    }

    /// Pointer cancel or window blur: forget everything.
    pub fn abort(&mut self) {
        self.end_all();
    }

    /// The button went up: what to do, and whether to swallow the click that follows.
    pub fn pointer_up(&mut self, x: f64, y: f64, shift: bool, state: &BrowseState, hit: &dyn HitTester) -> Release {
        let dragging = self.session.is_some();
        let mut release = Release { swallow_click: dragging || self.cancelled, action: DropAction::None };
        if dragging && !self.cancelled {
            release.action = match self.evaluate(hit.hit(x, y), shift, state) {
                Some(Verdict::Drop { operation, mode }) => DropAction::Start { operation, mode },
                Some(Verdict::Refused(reason)) => DropAction::Refused(reason),
                None => DropAction::None,
            };
        }
        self.end_all();
        release
    }

    fn evaluate(&self, hit: Option<HitTarget>, shift: bool, state: &BrowseState) -> Option<Verdict> {
        let (hit, session) = (hit?, self.session.as_ref()?);
        Some(resolve_drop(state, &DropRequest { from: session.side, names: session.names.clone(), to: hit, shift }))
    }

    fn refresh_view(&mut self, state: &BrowseState, hit: &dyn HitTester) {
        let (Some(session), Some(at)) = (&self.session, self.last.at) else { return };
        let target = hit.hit(at.x, at.y);
        let verdict = self.evaluate(target.clone(), self.last.shift, state);
        let label = if session.names.len() == 1 { session.names[0].clone() } else { format!("{} items", session.names.len()) };
        self.view = DragView {
            active: true,
            x: at.x,
            y: at.y,
            label,
            hover: target.map(|hit| Hover { side: hit.side, name: hit.folder().map(str::to_string) }),
            verdict: verdict.as_ref().map(|verdict| match verdict {
                Verdict::Drop { mode: Mode::Copy, .. } => DropCue::Copy,
                Verdict::Drop { mode: Mode::Move, .. } => DropCue::Move,
                Verdict::Refused(_) => DropCue::Refused,
            }),
            reason: match verdict {
                Some(Verdict::Refused(reason)) => reason,
                _ => String::new(),
            },
        };
    }

    /// While the pointer rests near the top or bottom edge of the hovered list: which list to scroll and by
    /// how many pixels (negative = up). Ask again on a timer (about every frame) and apply the step.
    pub fn scroll_request(&self, hit: &dyn HitTester, lists: &dyn Fn(Side) -> Option<Edges>) -> Option<(Side, i32)> {
        self.session.as_ref()?;
        let at = self.last.at?;
        let side = hit.hit(at.x, at.y)?.side;
        let rect = lists(side).filter(|rect| rect.bottom > rect.top)?;
        Some((side, auto_scroll_step(at.y, rect))).filter(|(_, step)| *step != 0)
    }
}

#[cfg(test)]
#[path = "drag_drop_tests.rs"]
mod tests;
