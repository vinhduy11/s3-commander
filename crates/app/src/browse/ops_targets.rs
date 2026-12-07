//! Pure helpers: which items an operation acts on and where it goes. No state writes, no I/O. The
//! operations phase shares these with the context menu and the F-keys.

use s3_commander_core::presign::PresignTarget;
use s3_commander_core::transfer_plan::{Location, TopItem};

use super::browse_state::BrowseState;
use super::panel_state::PanelState;
use super::types::{PanelSource, Side};

#[derive(Debug, Clone, PartialEq)]
pub struct Operation {
    pub side: Side,
    pub dest_side: Side,
    pub source: Location,
    pub dest: Location,
    pub items: Vec<TopItem>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PresignSelection {
    pub bucket: String,
    pub items: Vec<PresignTarget>,
    pub has_folder: bool,
}

fn to_item(entry: &super::types::PanelEntry) -> TopItem {
    TopItem { name: entry.name.clone(), is_dir: entry.is_dir, dest_name: None }
}

/// The directory a panel shows, or `None` while it has no source (or no resolved local path yet).
pub fn panel_location(panel: &PanelState) -> Option<Location> {
    match panel.source.as_ref()? {
        PanelSource::Bucket(bucket) => Some(Location::Bucket { bucket: bucket.clone(), prefix: panel.path.clone() }),
        PanelSource::Local => (!panel.path.is_empty()).then(|| Location::Local { path: panel.path.clone() }),
    }
}

/// The row under the cursor as an item; `None` on the ".." row or in an empty listing.
pub fn cursor_target(panel: &PanelState) -> Option<TopItem> {
    panel.row_at(panel.cursor).filter(|row| !row.is_up).map(|row| to_item(&row.entry))
}

/// Marked entries (listing order) when there are any, otherwise the item under the cursor.
pub fn select_targets(panel: &PanelState) -> Vec<TopItem> {
    let marked: Vec<TopItem> = panel.entries.iter().filter(|entry| panel.marked.contains(&entry.name)).map(to_item).collect();
    if marked.is_empty() { cursor_target(panel).into_iter().collect() } else { marked }
}

/// Source = the panel `side`, destination = the other panel's current source and path.
pub fn resolve_operation(state: &BrowseState, side: Side) -> Result<Operation, String> {
    let dest_side = side.other();
    let items = select_targets(state.panel(side));
    if items.is_empty() {
        return Err("Nothing selected".into());
    }
    match (panel_location(state.panel(side)), panel_location(state.panel(dest_side))) {
        (Some(source), Some(dest)) => Ok(Operation { side, dest_side, source, dest, items }),
        _ => Err("Choose a source for the other panel first".into()),
    }
}

/// What F9 and "Copy presigned URL" act on: marked items, else the cursor item, of a server panel.
pub fn presign_selection(panel: &PanelState) -> Option<PresignSelection> {
    let Some(PanelSource::Bucket(bucket)) = &panel.source else { return None };
    let targets = select_targets(panel);
    if targets.is_empty() {
        return None;
    }
    let has_folder = targets.iter().any(|target| target.is_dir);
    let items = targets
        .into_iter()
        .map(|target| PresignTarget { key: format!("{}{}{}", panel.path, target.name, if target.is_dir { "/" } else { "" }), is_dir: target.is_dir })
        .collect();
    Some(PresignSelection { bucket: bucket.clone(), items, has_folder })
}

#[cfg(test)]
#[path = "ops_targets_tests.rs"]
mod tests;
