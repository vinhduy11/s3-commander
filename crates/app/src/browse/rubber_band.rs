//! Rubber-band selection as pure geometry: press on empty list space, drag, and the rows the
//! rectangle touches are marked. The pointer capture and the Esc restore belong to the view (3b).
//! Also holds the drag threshold and the list auto-scroll rule the drag-and-drop phase shares.

use super::selection::marks_of;
use super::types::{Marks, Row};

pub const DRAG_THRESHOLD_PX: f64 = 4.0;
const AUTOSCROLL_EDGE_PX: f64 = 28.0;
const AUTOSCROLL_MAX_STEP_PX: f64 = 16.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Edges {
    pub top: f64,
    pub bottom: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BandRows {
    pub first: usize,
    pub last: usize,
}

pub fn exceeds_threshold(from: (f64, f64), to: (f64, f64)) -> bool {
    (to.0 - from.0).hypot(to.1 - from.1) >= DRAG_THRESHOLD_PX
}

/// Pixels to scroll a list per tick: negative near its top edge, positive near the bottom, 0 elsewhere.
pub fn auto_scroll_step(pointer_y: f64, rect: Edges) -> f64 {
    let into_top = rect.top + AUTOSCROLL_EDGE_PX - pointer_y;
    if into_top > 0.0 {
        return -(into_top.min(AUTOSCROLL_EDGE_PX) / AUTOSCROLL_EDGE_PX * AUTOSCROLL_MAX_STEP_PX).ceil();
    }
    let into_bottom = pointer_y - (rect.bottom - AUTOSCROLL_EDGE_PX);
    if into_bottom > 0.0 {
        return (into_bottom.min(AUTOSCROLL_EDGE_PX) / AUTOSCROLL_EDGE_PX * AUTOSCROLL_MAX_STEP_PX).ceil();
    }
    0.0
}

/// Client y to y inside the scrolled list content.
pub fn to_content_y(client_y: f64, list_top: f64, scroll_top: f64) -> f64 {
    client_y - list_top + scroll_top
}

/// Rows whose band intersects the rectangle between two content y values; `None` when it touches no row.
pub fn band_rows(y1: f64, y2: f64, row_height: f64, row_count: usize) -> Option<BandRows> {
    let (top, bottom) = (y1.min(y2), y1.max(y2));
    if row_count == 0 || bottom < 0.0 || top >= row_count as f64 * row_height {
        return None;
    }
    Some(BandRows { first: (top / row_height).floor().max(0.0) as usize, last: ((bottom / row_height).floor() as usize).min(row_count - 1) })
}

/// The marks while the band moves: the marks held at the press (`base`, empty unless additive) plus the hit rows.
pub fn band_marks(rows: &[Row], base: &Marks, start_y: f64, y: f64, row_height: f64) -> Marks {
    let hit = band_rows(start_y, y, row_height, rows.len())
        .map(|hit| rows[hit.first..=hit.last].iter().filter(|row| !row.is_up).map(|row| row.name().to_string()).collect::<Vec<_>>())
        .unwrap_or_default();
    base.iter().cloned().chain(marks_of(hit)).collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BandRelease {
    /// A drag ended: keep the marks and announce them.
    Commit,
    /// A plain click on empty space: clear the marks.
    ClearMarks,
    Nothing,
}

pub fn release_action(moved: bool, additive: bool) -> BandRelease {
    match (moved, additive) {
        (true, _) => BandRelease::Commit,
        (false, false) => BandRelease::ClearMarks,
        (false, true) => BandRelease::Nothing,
    }
}

#[cfg(test)]
#[path = "rubber_band_tests.rs"]
mod tests;
