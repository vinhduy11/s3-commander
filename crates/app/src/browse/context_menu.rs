//! Right-click context menu: state, the item list and the selection rules, free of any view type.
//! Each item names an action (`MenuAction`) and its side; the view runs the same flow the F-key runs
//! (or `run_selection_action` for the ones that only change the store), so there is one
//! implementation of each operation. To add an action append one entry in `row_items`.

use s3_commander_core::transfer_plan::TopItem;

use super::browse_state::BrowseState;
use super::ops_targets::{cursor_target, panel_location, presign_selection, select_targets};
use super::panel_state::PanelState;
use super::sort::{SORT_KEYS, SortDir, SortKey};
use super::types::{PanelSource, Side};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuKind {
    Row,
    Empty,
}

/// What an item does. Flow actions are dispatched by the view; `run_selection_action` handles the rest.
#[derive(Debug, Clone, PartialEq)]
pub enum MenuAction {
    Open { index: usize },
    View,
    Edit,
    Copy,
    Move,
    Presign,
    Rename,
    Delete,
    NewFolder,
    Refresh,
    SelectAll,
    InvertSelection,
    SelectPattern,
    ClearSelection,
    SortBy(SortKey),
    ReverseSort,
}

/// `checked` (radio item) is set only on the sort entries: true for the active one.
#[derive(Debug, Clone, PartialEq)]
pub struct MenuItem {
    pub id: String,
    pub label: String,
    pub shortcut: Option<String>,
    pub enabled: bool,
    pub checked: Option<bool>,
    pub side: Side,
    pub action: MenuAction,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OpenMenu {
    pub side: Side,
    pub kind: MenuKind,
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MenuSize {
    pub width: f64,
    pub height: f64,
}

const MARGIN: f64 = 4.0;

/// Keep a menu of `size` inside the window, at least `MARGIN` from every edge.
pub fn clamp_menu_position(x: f64, y: f64, size: MenuSize, win: MenuSize) -> (f64, f64) {
    let fit = |pos: f64, extent: f64, limit: f64| pos.min(limit - extent - MARGIN).max(MARGIN);
    (fit(x, size.width, win.width), fit(y, size.height, win.height))
}

#[derive(Debug, Default)]
pub struct ContextMenuState {
    pub menu: Option<OpenMenu>,
}

impl ContextMenuState {
    pub fn close(&mut self) {
        self.menu = None;
    }

    /// Right-click on row `index`: an unmarked row becomes the only selection; a marked row keeps the marks.
    /// Ignored while a dialog is open (`dialog_open`) or past the last row.
    pub fn open_row_menu(&mut self, state: &mut BrowseState, dialog_open: bool, side: Side, index: usize, x: f64, y: f64) {
        if dialog_open {
            return;
        }
        let Some(row) = state.panel(side).row_at(index) else { return };
        if row.is_up || !state.panel(side).marked.contains(row.name()) {
            state.clear_marks(side);
        }
        state.set_cursor(side, index as i64);
        state.set_active(side);
        self.menu = Some(OpenMenu { side, kind: MenuKind::Row, x, y });
    }

    pub fn open_empty_menu(&mut self, state: &mut BrowseState, dialog_open: bool, side: Side, x: f64, y: f64) {
        if dialog_open {
            return;
        }
        state.set_active(side);
        self.menu = Some(OpenMenu { side, kind: MenuKind::Empty, x, y });
    }

    /// Keyboard (Shift+F10 / ContextMenu key): the menu of the cursor row.
    pub fn open_menu_at_cursor(&mut self, state: &mut BrowseState, dialog_open: bool, side: Side, x: f64, y: f64) {
        if dialog_open {
            return;
        }
        let panel = state.panel(side);
        if panel.cursor >= panel.row_count() {
            return self.open_empty_menu(state, dialog_open, side, x, y);
        }
        let cursor = panel.cursor;
        self.open_row_menu(state, dialog_open, side, cursor, x, y);
    }
}

fn item(id: &str, label: &str, shortcut: Option<&str>, enabled: bool, side: Side, action: MenuAction) -> MenuItem {
    MenuItem { id: id.into(), label: label.into(), shortcut: shortcut.map(String::from), enabled, checked: None, side, action }
}

/// Verb for the other panel: local to server uploads, server to local downloads, otherwise copies.
fn transfer_verb(state: &BrowseState, side: Side) -> &'static str {
    match (&state.panel(side).source, &state.panel(side.other()).source) {
        (Some(PanelSource::Local), Some(PanelSource::Bucket(_))) => "Upload",
        (Some(PanelSource::Bucket(_)), Some(PanelSource::Local)) => "Download",
        _ => "Copy",
    }
}

fn mod_a() -> &'static str {
    if cfg!(target_os = "macos") { "\u{2318}A" } else { "Ctrl+A" }
}

fn reload_shortcut() -> &'static str {
    if cfg!(target_os = "macos") { "\u{2318}R" } else { "Ctrl+R" }
}

fn row_items(state: &BrowseState, side: Side) -> Vec<MenuItem> {
    let panel = state.panel(side);
    let other = state.panel(side.other());
    let row = panel.row_at(panel.cursor);
    let targets: Vec<TopItem> = select_targets(panel);
    let can_transfer = !targets.is_empty() && panel_location(panel).is_some() && panel_location(other).is_some();
    let mut items = Vec::new();
    if row.as_ref().is_some_and(|row| row.entry.is_dir) && targets.len() <= 1 {
        items.push(item("open", "Open", Some("Enter"), true, side, MenuAction::Open { index: panel.cursor }));
    }
    let one_file = row.as_ref().is_some_and(|row| !row.entry.is_dir && !row.is_up) && targets.len() == 1;
    items.push(item("view", "View", Some("F3"), one_file, side, MenuAction::View));
    items.push(item("edit", "Edit", Some("F4"), one_file, side, MenuAction::Edit));
    items.push(item("copy", &format!("{} to other panel", transfer_verb(state, side)), Some("F5"), can_transfer, side, MenuAction::Copy));
    items.push(item("move", "Move to other panel", Some("F6"), can_transfer, side, MenuAction::Move));
    if panel.source.as_ref().is_some_and(PanelSource::is_bucket) {
        items.push(item("presign", "Copy presigned URL", Some("F9"), presign_selection(panel).is_some(), side, MenuAction::Presign));
    }
    items.push(item("rename", "Rename", Some("F2"), targets.len() == 1 && cursor_target(panel).is_some(), side, MenuAction::Rename));
    items.push(item("delete", "Delete", Some("F8"), !targets.is_empty(), side, MenuAction::Delete));
    items
}

fn sort_label(key: SortKey) -> &'static str {
    match key {
        SortKey::Name => "Name",
        SortKey::Ext => "Ext",
        SortKey::Size => "Size",
        SortKey::Date => "Date",
    }
}

fn sort_id(key: SortKey) -> String {
    format!("sort-{}", sort_label(key).to_lowercase())
}

/// Same store actions as the column headers; the active key shows its direction.
fn sort_items(state: &BrowseState, side: Side) -> Vec<MenuItem> {
    let sort = state.panel(side).sort;
    let mut items: Vec<MenuItem> = SORT_KEYS
        .iter()
        .map(|&key| {
            let active = sort.key == key;
            let arrow = if sort.dir == SortDir::Asc { "\u{25b2}" } else { "\u{25bc}" };
            MenuItem {
                checked: Some(active),
                ..item(&sort_id(key), &format!("Sort by {}", sort_label(key)), active.then_some(arrow), true, side, MenuAction::SortBy(key))
            }
        })
        .collect();
    items.push(item("sort-reverse", "Reverse order", None, true, side, MenuAction::ReverseSort));
    items
}

/// Empty-area entries; the same store actions the keyboard calls (Cmd/Ctrl+A, *, +, Esc).
fn selection_items(panel: &PanelState, side: Side) -> Vec<MenuItem> {
    let has_rows = !panel.entries.is_empty();
    vec![
        item("select-all", "Select all", Some(mod_a()), has_rows, side, MenuAction::SelectAll),
        item("invert-selection", "Invert selection", Some("*"), has_rows, side, MenuAction::InvertSelection),
        item("select-pattern", "Select by pattern...", Some("+"), has_rows, side, MenuAction::SelectPattern),
        item("clear-selection", "Clear selection", Some("Esc"), !panel.marked.is_empty(), side, MenuAction::ClearSelection),
    ]
}

/// Server panels only: after marking files, a right-click on empty space can presign the marked rows (never the cursor row alone).
fn empty_presign_items(panel: &PanelState, side: Side) -> Vec<MenuItem> {
    if !panel.source.as_ref().is_some_and(PanelSource::is_bucket) {
        return Vec::new();
    }
    let enabled = !panel.marked.is_empty() && presign_selection(panel).is_some();
    vec![item("presign", "Copy presigned URL", Some("F9"), enabled, side, MenuAction::Presign)]
}

pub fn build_menu_items(state: &BrowseState, side: Side, kind: MenuKind) -> Vec<MenuItem> {
    let panel = state.panel(side);
    let new_folder = item("new-folder", "New folder", Some("F7"), panel_location(panel).is_some(), side, MenuAction::NewFolder);
    let refresh = item("refresh", "Refresh", Some(reload_shortcut()), panel.source.is_some(), side, MenuAction::Refresh);
    let mut items = match kind {
        MenuKind::Empty => [selection_items(panel, side), empty_presign_items(panel, side), sort_items(state, side)].concat(),
        MenuKind::Row => row_items(state, side),
    };
    items.push(new_folder);
    items.push(refresh);
    items
}

/// Runs an action that only changes the store (selection and sort). Returns false for a flow action
/// (open, view, transfer, rename, delete, new folder, presign, pattern dialog, refresh): the view runs those.
pub fn run_selection_action(state: &mut BrowseState, side: Side, action: &MenuAction) -> bool {
    match action {
        MenuAction::SelectAll => state.mark_all(side),
        MenuAction::InvertSelection => state.invert_selection(side),
        MenuAction::ClearSelection => state.clear_marks(side),
        MenuAction::SortBy(key) => state.sort_by(side, *key),
        MenuAction::ReverseSort => state.reverse_sort(side),
        _ => return false,
    }
    true
}

#[cfg(test)]
#[path = "context_menu_tests.rs"]
mod tests;
