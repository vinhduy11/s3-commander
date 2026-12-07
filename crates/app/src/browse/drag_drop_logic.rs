//! Pure rules of in-app drag and drop: when a press becomes a drag, what is dragged, which element is
//! under the pointer, where a drop goes and when it is refused. No state writes,
//! no I/O. Rows are identified by entry name (never by index), so a re-sorted list keeps working.
//!
//! The TS version asked the DOM what lies under the pointer (`elementFromPoint` + `data-panel` /
//! `data-row-name`). Here the phase 4b views register the rectangles they drew in a `HitMap` (panel body
//! first, then each folder or file row, so a later rectangle is on top), or implement `HitTester` over
//! their own layout.

use s3_commander_core::transfer_plan::{Mode, TopItem};

use super::browse_state::BrowseState;
use super::drop_locations::{child_location, is_inside, same_location};
use super::ops_targets::{Operation, panel_location};
use super::panel_state::PanelState;
use super::types::Side;

pub const DRAG_THRESHOLD_PX: f64 = 4.0;
const AUTOSCROLL_EDGE_PX: f64 = 28.0;
const AUTOSCROLL_MAX_STEP_PX: f64 = 16.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

pub fn exceeds_threshold(from: Point, to: Point) -> bool {
    (to.x - from.x).hypot(to.y - from.y) >= DRAG_THRESHOLD_PX
}

/// The vertical edges of a list.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Edges {
    pub top: f64,
    pub bottom: f64,
}

/// Pixels to scroll a list per tick: negative near its top edge, positive near the bottom, 0 elsewhere.
pub fn auto_scroll_step(pointer_y: f64, rect: Edges) -> i32 {
    let step = |into: f64| ((into.min(AUTOSCROLL_EDGE_PX) / AUTOSCROLL_EDGE_PX) * AUTOSCROLL_MAX_STEP_PX).ceil() as i32;
    let into_top = rect.top + AUTOSCROLL_EDGE_PX - pointer_y;
    if into_top > 0.0 {
        return -step(into_top);
    }
    let into_bottom = pointer_y - (rect.bottom - AUTOSCROLL_EDGE_PX);
    if into_bottom > 0.0 { step(into_bottom) } else { 0 }
}

/// Names dragged: the marked rows (listing order) if the dragged row is marked, else just that row. Never "..".
pub fn drag_set(panel: &PanelState, dragged: &str) -> Vec<String> {
    if !panel.entries.iter().any(|entry| entry.name == dragged) {
        return Vec::new();
    }
    if !panel.marked.contains(dragged) {
        return vec![dragged.to_string()];
    }
    panel.entries.iter().filter(|entry| panel.marked.contains(&entry.name)).map(|entry| entry.name.clone()).collect()
}

/// What is under the pointer: a panel body (`name` none) or one of its rows.
#[derive(Debug, Clone, PartialEq)]
pub struct HitTarget {
    pub side: Side,
    pub name: Option<String>,
    pub is_dir: bool,
    pub is_up: bool,
}

impl HitTarget {
    pub fn body(side: Side) -> Self {
        Self { side, name: None, is_dir: false, is_up: false }
    }

    pub fn row(side: Side, name: &str, is_dir: bool) -> Self {
        Self { side, name: Some(name.to_string()), is_dir, is_up: false }
    }

    /// The ".." row.
    pub fn up(side: Side) -> Self {
        Self { side, name: Some("..".into()), is_dir: true, is_up: true }
    }

    /// The folder row this target is, if it is one (a file row or the body is not).
    pub fn folder(&self) -> Option<&str> {
        self.name.as_deref().filter(|_| self.is_dir)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

impl Rect {
    pub fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}

/// What the pointer is over at a window position (the `hitTest` of the TS version).
pub trait HitTester {
    fn hit(&self, x: f64, y: f64) -> Option<HitTarget>;
}

/// Rectangles in paint order; the last one that contains the point wins. The splitter is simply never
/// added, so it is never a drop target.
#[derive(Debug, Clone, Default)]
pub struct HitMap(Vec<(Rect, HitTarget)>);

impl HitMap {
    pub fn add(&mut self, rect: Rect, target: HitTarget) {
        self.0.push((rect, target));
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}

impl HitTester for HitMap {
    fn hit(&self, x: f64, y: f64) -> Option<HitTarget> {
        self.0.iter().rev().find(|(rect, _)| rect.contains(x, y)).map(|(_, target)| target.clone())
    }
}

pub struct DropRequest {
    pub from: Side,
    pub names: Vec<String>,
    pub to: HitTarget,
    pub shift: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Verdict {
    Drop { mode: Mode, operation: Operation },
    Refused(String),
}

fn refuse(reason: &str) -> Verdict {
    Verdict::Refused(reason.to_string())
}

/// Where a drop goes and whether it is allowed. Plain = copy, Shift = move; the same panel always moves.
pub fn resolve_drop(state: &BrowseState, request: &DropRequest) -> Verdict {
    let DropRequest { from, names, to, shift } = request;
    if names.is_empty() {
        return refuse("Nothing to drop");
    }
    if to.is_up {
        return refuse("Cannot drop onto \"..\"");
    }
    let into_folder = to.folder();
    let same_panel = *from == to.side;
    if same_panel && into_folder.is_none() {
        return refuse("Drop on a folder to move items into it");
    }
    let source_panel = state.panel(*from);
    let Some(source) = panel_location(source_panel) else { return refuse("Choose a source first") };
    let Some(panel_dest) = panel_location(state.panel(to.side)) else { return refuse("Choose a source for that panel first") };
    let items: Vec<TopItem> = names
        .iter()
        .map(|name| TopItem { name: name.clone(), is_dir: source_panel.entries.iter().find(|entry| entry.name == *name).is_some_and(|entry| entry.is_dir), dest_name: None })
        .collect();
    let dest = into_folder.map_or_else(|| panel_dest.clone(), |folder| child_location(&panel_dest, folder));
    if same_panel && into_folder.is_some_and(|folder| names.iter().any(|name| name == folder)) {
        return refuse("Cannot drop a folder onto itself");
    }
    if same_location(&source, &dest) {
        return refuse("Source and destination are the same folder");
    }
    if let Some(inside) = items.iter().find(|item| item.is_dir && is_inside(&source, &item.name, &dest)) {
        return Verdict::Refused(format!("Cannot drop \"{}\" into itself", inside.name));
    }
    let mode = if same_panel || *shift { Mode::Move } else { Mode::Copy };
    Verdict::Drop { mode, operation: Operation { side: *from, dest_side: to.side, source, dest, items } }
}

#[cfg(test)]
#[path = "drag_drop_logic_tests.rs"]
mod tests;
