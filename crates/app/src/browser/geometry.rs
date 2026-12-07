//! Small pure rules of the browser views: resize keys and drags, when to load more,
//! and keyboard movement inside the context menu and the recent-locations list.

use crate::browse::context_menu::MenuSize;

pub const ROW_PX: f64 = 22.0;
/// Fetch the next page when fewer than this many rows are left below the cursor or the viewport.
pub const LOAD_MORE_DISTANCE_ROWS: usize = 40;
const SPLIT_STEP_PX: f64 = 16.0;
const SPLIT_BIG_STEP_PX: f64 = 64.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Resize {
    By(f64),
    Reset,
}

/// Splitter keys: Left/Right move it (Shift: bigger step), Home resets. The result is a pixel delta of the left panel.
pub fn split_key(key: &str, shift: bool) -> Option<Resize> {
    let step = if shift { SPLIT_BIG_STEP_PX } else { SPLIT_STEP_PX };
    match key {
        "right" => Some(Resize::By(step)),
        "left" => Some(Resize::By(-step)),
        "home" => Some(Resize::Reset),
        _ => None,
    }
}

/// Column resizer keys: Left widens (the border is the column's left edge), Right narrows, Home resets.
pub fn column_key(key: &str, shift: bool) -> Option<Resize> {
    use crate::browse::panel_columns::{BIG_STEP_PX, STEP_PX};
    let step = if shift { BIG_STEP_PX } else { STEP_PX };
    match key {
        "left" => Some(Resize::By(step)),
        "right" => Some(Resize::By(-step)),
        "home" => Some(Resize::Reset),
        _ => None,
    }
}

/// Dragging a column's left border to the left widens the column.
pub fn dragged_column_width(start_width: f64, start_x: f64, x: f64) -> f64 {
    start_width + (start_x - x)
}

/// True when `last_row` (the last visible or the cursor row) is within `distance` rows of the end.
pub fn near_end(last_row: usize, row_count: usize, distance: usize) -> bool {
    row_count.saturating_sub(last_row) < distance
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollEdge {
    Top,
    Bottom,
}

/// The least scrolling that shows `row` completely: `None` when it already is, else the edge it should
/// land on (above the viewport: top, below it: bottom). `scrolled_px` is how far the list is scrolled down.
pub fn scroll_edge_for(row: usize, scrolled_px: f64, viewport_px: f64, row_px: f64) -> Option<ScrollEdge> {
    let first_full = (scrolled_px / row_px).ceil() as usize;
    let end_full = ((scrolled_px + viewport_px) / row_px).floor() as usize; // one past the last fully visible row
    if row < first_full {
        Some(ScrollEdge::Top)
    } else if row >= end_full.max(first_full + 1) {
        Some(ScrollEdge::Bottom)
    } else {
        None
    }
}

/// The next enabled item for Down/Up/Home/End, wrapping; `None` when nothing applies.
pub fn menu_nav(current: Option<usize>, enabled: &[bool], key: &str) -> Option<usize> {
    let count = enabled.len();
    let pick = |mut range: &mut dyn Iterator<Item = usize>| Iterator::find(&mut range, |&index| enabled[index]);
    match key {
        "down" => {
            let from = current.map_or(0, |at| at + 1);
            pick(&mut (0..count).map(|offset| (from + offset) % count))
        }
        "up" => {
            let from = current.unwrap_or(0);
            pick(&mut (1..=count).map(|offset| (from + count - offset) % count))
        }
        "home" => pick(&mut (0..count)),
        "end" => pick(&mut (0..count).rev()),
        _ => None,
    }
}

/// Up/Down in the recent-locations list: `Some(new highlight)` (None = the input itself) or `None` for other keys.
pub fn recents_nav(highlight: Option<usize>, len: usize, key: &str) -> Option<Option<usize>> {
    match key {
        "down" => Some(if len == 0 { None } else { Some(highlight.map_or(0, |at| (at + 1).min(len - 1))) }),
        "up" => Some(highlight.and_then(|at| at.checked_sub(1))),
        _ => None,
    }
}

pub const MENU_WIDTH_PX: f64 = 240.0;
const MENU_ITEM_PX: f64 = 26.0;
const MENU_PAD_PX: f64 = 10.0;

/// Height of a context menu with `items` entries (used to clamp it inside the window before it is laid out).
pub fn menu_height(items: usize) -> f64 {
    items as f64 * (MENU_ITEM_PX + 1.0) + MENU_PAD_PX
}

pub fn menu_size(items: usize) -> MenuSize {
    MenuSize { width: MENU_WIDTH_PX, height: menu_height(items) }
}

#[cfg(test)]
#[path = "geometry_tests.rs"]
mod tests;
