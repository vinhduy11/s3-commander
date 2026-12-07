//! Pure rule for what a reload keeps: the cursor follows its entry by name, the marks and the anchor
//! survive only for names that still exist. Scroll, sort and column widths are not touched here.

use super::panel_state::PanelState;
use super::types::{Marks, PanelEntry};

#[derive(Debug, Clone, PartialEq)]
pub struct Kept {
    pub cursor: usize,
    pub marked: Marks,
    pub anchor: Option<String>,
}

/// `entries` are the fresh, already sorted entries of the same path.
pub fn keep_after_reload(before: &PanelState, entries: &[PanelEntry]) -> Kept {
    let after = PanelState { entries: entries.to_vec(), ..before.clone() };
    let found = before.row_name(before.cursor).and_then(|name| after.row_index_of(name));
    let cursor = found.unwrap_or_else(|| before.cursor.min(after.row_count().saturating_sub(1)));
    let marked = before.marked.iter().filter(|name| entries.iter().any(|entry| &entry.name == *name)).cloned().collect();
    let anchor = before.anchor.clone().filter(|anchor| after.row_index_of(anchor).is_some());
    Kept { cursor, marked, anchor }
}

#[cfg(test)]
#[path = "reload_state_tests.rs"]
mod tests;
