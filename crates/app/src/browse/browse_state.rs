//! The state of both panels and the actions that change it (the zustand store of the old UI, minus
//! persistence and loading). Pure: tested without I/O. `BrowseStore` wraps it with the loader.

use super::panel_columns::{ColumnKey, PanelColumns, clamp_width, default_widths, load_columns, reset_width};
use super::panel_split::{DEFAULT_RATIO, clamp_ratio, load_split};
use super::panel_state::PanelState;
use super::prefs_store::PrefsStore;
use super::reload_state::keep_after_reload;
use super::selection::{all_names, invert_marks, marks_of, match_names, range_names, selection_text, toggle_name};
use super::sort::{SortKey, SortState, next_sort, sort_entries};
use super::types::{Marks, PanelEntry, PanelSource, Side};

/// A page (or the whole listing) of a directory.
#[derive(Debug, Clone, PartialEq)]
pub struct Listing {
    pub path: String,
    pub entries: Vec<PanelEntry>,
    pub next_token: Option<String>,
}

/// `append`: the next page of the same listing. `keep`: a reload of the same path; cursor, marks,
/// anchor and scroll are kept (see `reload_state`).
#[derive(Debug, Clone, Default)]
pub struct ListingOptions {
    pub append: bool,
    pub focus_name: Option<String>,
    pub keep: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatternMode {
    Select,
    Deselect,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BrowseState {
    pub left: PanelState,
    pub right: PanelState,
    pub active: Side,
    pub profile_id: Option<String>,
    pub buckets: Vec<String>,
    /// Layout: the left panel's share of the free width.
    pub split_ratio: f64,
    /// Layout: Ext/Size/Date widths per panel (the user's values; a panel fits them to its width).
    pub column_widths: PanelColumns,
}

fn with_marks(mut panel: PanelState, marked: Marks, note: bool) -> PanelState {
    if note {
        panel.selection_note = selection_text(marked.len());
    }
    panel.marked = marked;
    panel
}

fn clamp_index(index: usize, count: usize) -> usize {
    index.min(count.saturating_sub(1))
}

/// Index of the item the cursor was on in `before`, found by name in `after` (rows change when the order or the entries do).
fn cursor_after(before: &PanelState, after: &PanelState) -> usize {
    before.row_name(before.cursor).and_then(|name| after.row_index_of(name)).unwrap_or(before.cursor)
}

fn resort(panel: PanelState, sort: SortState) -> PanelState {
    let mut next = PanelState { sort, entries: sort_entries(&panel.entries, sort), ..panel.clone() };
    next.cursor = cursor_after(&panel, &next);
    next
}

impl Default for BrowseState {
    fn default() -> Self {
        Self::new()
    }
}

impl BrowseState {
    pub fn new() -> Self {
        Self {
            left: PanelState::empty(),
            right: PanelState::empty(),
            active: Side::Left,
            profile_id: None,
            buckets: Vec::new(),
            split_ratio: DEFAULT_RATIO,
            column_widths: PanelColumns { left: default_widths(), right: default_widths() },
        }
    }

    /// Fresh state with the persisted layout.
    pub fn initial(prefs: &dyn PrefsStore) -> Self {
        Self { split_ratio: load_split(prefs), column_widths: load_columns(prefs), ..Self::new() }
    }

    pub fn panel(&self, side: Side) -> &PanelState {
        if side == Side::Left { &self.left } else { &self.right }
    }

    pub fn panel_mut(&mut self, side: Side) -> &mut PanelState {
        if side == Side::Left { &mut self.left } else { &mut self.right }
    }

    fn patch(&mut self, side: Side, change: impl FnOnce(PanelState) -> PanelState) {
        let slot = self.panel_mut(side);
        let panel = std::mem::replace(slot, PanelState::empty());
        *slot = change(panel);
    }

    pub fn set_source(&mut self, side: Side, source: Option<PanelSource>) {
        self.patch(side, |panel| PanelState { source, sort: panel.sort, ..PanelState::empty() });
    }

    pub fn set_listing(&mut self, side: Side, listing: Listing, options: ListingOptions) {
        self.patch(side, |panel| {
            let combined = if options.append { [panel.entries.as_slice(), listing.entries.as_slice()].concat() } else { listing.entries };
            let entries = sort_entries(&combined, panel.sort);
            let mut next = PanelState { entries, path: listing.path, next_token: listing.next_token, loading: false, error: String::new(), notice: String::new(), ..panel.clone() };
            if options.keep && !options.append && next.path == panel.path {
                let kept = keep_after_reload(&panel, &next.entries);
                return PanelState { cursor: kept.cursor, marked: kept.marked, anchor: kept.anchor, ..next };
            }
            if options.append {
                next.anchor = panel.anchor.clone().filter(|anchor| next.entries.iter().any(|entry| &entry.name == anchor));
                next.cursor = cursor_after(&panel, &next);
                return next;
            }
            let focused = options.focus_name.as_deref().and_then(|name| next.row_index_of(name));
            PanelState { cursor: focused.unwrap_or(0), marked: Marks::new(), anchor: None, selection_note: String::new(), scroll_top: 0.0, ..next }
        });
    }

    /// Header click and context menu: a new key sorts ascending, the active key reverses.
    pub fn sort_by(&mut self, side: Side, key: SortKey) {
        self.patch(side, |panel| {
            let sort = next_sort(panel.sort, key);
            resort(panel, sort)
        });
    }

    pub fn reverse_sort(&mut self, side: Side) {
        self.patch(side, |panel| {
            let sort = SortState { dir: if panel.sort.dir == super::sort::SortDir::Asc { super::sort::SortDir::Desc } else { super::sort::SortDir::Asc }, ..panel.sort };
            resort(panel, sort)
        });
    }

    /// `cursor` may be out of range (a key past the end, a negative step): it is clamped to the rows.
    pub fn set_cursor(&mut self, side: Side, cursor: i64) {
        self.patch(side, |mut panel| {
            panel.cursor = clamp_index(cursor.max(0) as usize, panel.row_count());
            panel
        });
    }

    pub fn toggle_mark(&mut self, side: Side, name: &str) {
        self.patch(side, |mut panel| {
            panel.marked = toggle_name(&panel.marked, name);
            panel
        });
    }

    pub fn clear_marks(&mut self, side: Side) {
        self.patch(side, |panel| if panel.marked.is_empty() { panel } else { with_marks(panel, Marks::new(), true) });
    }

    /// Plain click: just this row (the cursor row is the implicit selection), the marks clear.
    pub fn select_only(&mut self, side: Side, index: usize) {
        self.patch(side, |mut panel| {
            panel.cursor = clamp_index(index, panel.row_count());
            panel.marked = Marks::new();
            panel.anchor = panel.row_name(panel.cursor).map(str::to_string);
            panel.selection_note = String::new();
            panel
        });
    }

    /// Cmd/Ctrl+click: toggle the row, move the cursor and the anchor.
    pub fn toggle_at(&mut self, side: Side, index: usize) {
        self.patch(side, |mut panel| {
            let cursor = clamp_index(index, panel.row_count());
            let name = panel.row_name(cursor).map(str::to_string);
            // The row of a plain click is the implicit selection; it becomes a real mark when a second row joins it.
            let implicit = panel.marked.is_empty() && panel.anchor.is_some() && panel.anchor.as_deref() == panel.row_name(panel.cursor);
            let base = match (&panel.anchor, implicit) {
                (Some(anchor), true) => toggle_name(&panel.marked, anchor),
                _ => panel.marked.clone(),
            };
            panel.marked = name.as_deref().map_or(base.clone(), |name| toggle_name(&base, name));
            panel.cursor = cursor;
            panel.anchor = name;
            panel.selection_note = String::new();
            panel
        });
    }

    /// Shift+click and Shift+keys: the cursor moves to `index` and the marks become anchor..index.
    pub fn extend_selection(&mut self, side: Side, index: usize) {
        self.patch(side, |mut panel| {
            let rows = panel.rows();
            let cursor = clamp_index(index, rows.len());
            let anchor = panel.anchor.clone().filter(|anchor| rows.iter().any(|row| row.name() == anchor)).or_else(|| rows.get(panel.cursor).map(|row| row.name().to_string()));
            let Some(target) = rows.get(cursor).map(|row| row.name().to_string()) else { return panel };
            let marks = marks_of(range_names(&rows, anchor.as_deref(), &target));
            panel.cursor = cursor;
            panel.anchor = anchor;
            with_marks(panel, marks, true)
        });
    }

    pub fn mark_all(&mut self, side: Side) {
        self.patch(side, |panel| {
            let marks = marks_of(all_names(&panel.rows()));
            with_marks(panel, marks, true)
        });
    }

    pub fn invert_selection(&mut self, side: Side) {
        self.patch(side, |panel| {
            let marks = invert_marks(&panel.rows(), &panel.marked);
            with_marks(panel, marks, true)
        });
    }

    /// Rubber band: replace the marks (`announce` false while the band moves).
    pub fn set_marks(&mut self, side: Side, marks: Marks, announce: bool) {
        self.patch(side, |panel| with_marks(panel, marks, announce));
    }

    /// Select or deselect the entries matching a glob; returns how many matched.
    pub fn apply_pattern(&mut self, side: Side, pattern: &str, mode: PatternMode) -> usize {
        let panel = self.panel(side);
        let names: Vec<String> = panel.entries.iter().map(|entry| entry.name.clone()).collect();
        let matched = match_names(&names, pattern);
        let mut marked = panel.marked.clone();
        for name in &matched {
            match mode {
                PatternMode::Select => marked.insert(name.clone()),
                PatternMode::Deselect => marked.remove(name),
            };
        }
        self.patch(side, |panel| with_marks(panel, marked, true));
        matched.len()
    }

    pub fn set_scroll_top(&mut self, side: Side, scroll_top: f64) {
        self.panel_mut(side).scroll_top = scroll_top;
    }

    pub fn set_loading(&mut self, side: Side, loading: bool) {
        self.panel_mut(side).loading = loading;
    }

    pub fn set_error(&mut self, side: Side, error: &str) {
        let panel = self.panel_mut(side);
        panel.error = error.to_string();
        panel.loading = false;
    }

    pub fn set_notice(&mut self, side: Side, notice: &str) {
        self.panel_mut(side).notice = notice.to_string();
    }

    pub fn set_active(&mut self, side: Side) {
        self.active = side;
    }

    pub fn set_buckets(&mut self, buckets: Vec<String>) {
        self.buckets = buckets;
    }

    /// Drop everything that belongs to the S3 side; the Local panel keeps its state.
    fn without_bucket_panels(&mut self) {
        self.buckets = Vec::new();
        for side in Side::BOTH {
            if self.panel(side).source.as_ref().is_some_and(PanelSource::is_bucket) {
                *self.panel_mut(side) = PanelState::empty();
            }
        }
    }

    /// A different profile resets the S3 side; the same one changes nothing.
    pub fn set_profile(&mut self, profile_id: Option<&str>) {
        if self.profile_id.as_deref() == profile_id {
            return;
        }
        self.without_bucket_panels();
        self.profile_id = profile_id.map(str::to_string);
    }

    /// Lock: the S3 side and the profile go, Local stays.
    pub fn lock(&mut self) {
        self.without_bucket_panels();
        self.profile_id = None;
    }

    /// Clamps and returns the stored ratio (the caller persists it).
    pub fn set_split_ratio(&mut self, ratio: f64) -> f64 {
        self.split_ratio = clamp_ratio(ratio, 0.0);
        self.split_ratio
    }

    /// Clamps the width; the caller persists `column_widths`.
    pub fn set_column_width(&mut self, side: Side, col: ColumnKey, px: f64) {
        self.column_widths.side_mut(side).set(col, clamp_width(col, px));
    }

    pub fn reset_column_width(&mut self, side: Side, col: ColumnKey) {
        self.set_column_width(side, col, reset_width(col));
    }
}

#[cfg(test)]
#[path = "browse_state_tests.rs"]
mod tests;
