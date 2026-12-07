//! One panel's state: what it lists, where the cursor and the marks are, and the flags the footer
//! shows. Pure data plus read helpers; the actions that change it live in `browse_state`.

use super::navigation::{build_rows, has_up_row};
use super::sort::{DEFAULT_SORT, SortState};
use super::types::{Marks, PanelEntry, PanelSource, Row};

#[derive(Debug, Clone, PartialEq)]
pub struct PanelState {
    pub source: Option<PanelSource>,
    /// Local: absolute dir. Bucket: key prefix ("" or "a/b/").
    pub path: String,
    pub entries: Vec<PanelEntry>,
    /// Continuation token for the next page of a bucket listing.
    pub next_token: Option<String>,
    /// Index into the rows (the ".." row counts when present).
    pub cursor: usize,
    pub marked: Marks,
    /// Name of the row of the last plain or Cmd/Ctrl click (or where a Shift extension started); the fixed end of a range.
    pub anchor: Option<String>,
    /// Polite text for the screen-reader live region, set by bulk selection actions.
    pub selection_note: String,
    pub scroll_top: f64,
    pub loading: bool,
    pub error: String,
    /// Short non-error text for the footer (a reload fell back to a parent folder); cleared by the next listing.
    pub notice: String,
    /// Per panel; survives source switches, not an app restart.
    pub sort: SortState,
}

impl PanelState {
    pub fn empty() -> Self {
        Self {
            source: None,
            path: String::new(),
            entries: Vec::new(),
            next_token: None,
            cursor: 0,
            marked: Marks::new(),
            anchor: None,
            selection_note: String::new(),
            scroll_top: 0.0,
            loading: false,
            error: String::new(),
            notice: String::new(),
            sort: DEFAULT_SORT,
        }
    }

    /// All rows (a ".." row first below the root). Clones every entry: for a view, prefer `row_at`.
    pub fn rows(&self) -> Vec<Row> {
        build_rows(self.source.as_ref(), &self.path, &self.entries)
    }

    pub fn has_up_row(&self) -> bool {
        has_up_row(self.source.as_ref(), &self.path)
    }

    pub fn row_count(&self) -> usize {
        self.entries.len() + usize::from(self.has_up_row())
    }

    pub fn row_at(&self, index: usize) -> Option<Row> {
        if self.has_up_row() {
            if index == 0 {
                return Some(Row { entry: PanelEntry::dir(".."), is_up: true });
            }
            return self.entries.get(index - 1).map(|entry| Row { entry: entry.clone(), is_up: false });
        }
        self.entries.get(index).map(|entry| Row { entry: entry.clone(), is_up: false })
    }

    pub fn row_name(&self, index: usize) -> Option<&str> {
        if self.has_up_row() {
            return if index == 0 { Some("..") } else { self.entries.get(index - 1).map(|entry| entry.name.as_str()) };
        }
        self.entries.get(index).map(|entry| entry.name.as_str())
    }

    pub fn row_index_of(&self, name: &str) -> Option<usize> {
        (0..self.row_count()).find(|&index| self.row_name(index) == Some(name))
    }
}
