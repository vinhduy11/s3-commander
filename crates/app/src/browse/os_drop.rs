//! Mapping of a drop from the OS file manager (Finder, Files) onto a server panel: the
//! window position the OS reports becomes a panel and a folder row, then an upload destination. The OS
//! drop events themselves are wired in phase 4b; `OpsFlow::handle_os_drop` runs the result through the
//! F5 flow (plan, conflicts, job). OS drops always copy.

use s3_commander_core::local::DroppedPath;
use s3_commander_core::transfer_plan::{Location, TopItem};

use super::browse_state::BrowseState;
use super::drag_drop::{DropCue, Hover};
use super::drag_drop_logic::{HitTarget, HitTester, Point};
use super::drop_locations::child_location;
use super::ops_targets::panel_location;
use super::types::{PanelSource, Side};

/// The OS reports physical pixels; the views lay out in logical ones. A ratio of 0 counts as 1.
pub fn physical_to_css(position: Point, ratio: f64) -> Point {
    let scale = if ratio > 0.0 { ratio } else { 1.0 };
    Point { x: position.x / scale, y: position.y / scale }
}

pub fn locate_os_drop(hit: &dyn HitTester, position: Point, ratio: f64) -> Option<HitTarget> {
    let point = physical_to_css(position, ratio);
    hit.hit(point.x, point.y)
}

#[derive(Debug, Clone, PartialEq)]
pub enum OsTarget {
    Upload { dest_side: Side, dest: Location },
    /// Not a target. An empty message means "ignore silently".
    Ignore(String),
}

fn ignore(message: &str) -> OsTarget {
    OsTarget::Ignore(message.to_string())
}

/// Where an OS drop on `target` would upload to.
pub fn resolve_os_drop_target(state: &BrowseState, target: Option<&HitTarget>) -> OsTarget {
    let Some(target) = target else { return ignore("") };
    let panel = state.panel(target.side);
    match &panel.source {
        None => return ignore("Choose a source for that panel first"),
        Some(PanelSource::Local) => return ignore("Drop files onto a server panel to upload them"),
        Some(PanelSource::Bucket(_)) => {}
    }
    if target.is_up {
        return ignore("Cannot drop onto \"..\"");
    }
    let Some(location) = panel_location(panel) else { return ignore("Choose a source for that panel first") };
    let dest = target.folder().map_or_else(|| location.clone(), |folder| child_location(&location, folder));
    OsTarget::Upload { dest_side: target.side, dest }
}

/// Items relative to their one shared folder; items from different folders are refused.
pub fn group_by_parent(infos: &[DroppedPath]) -> Result<(String, Vec<TopItem>), String> {
    let Some(first) = infos.first() else { return Err("Nothing to drop".into()) };
    if infos.iter().any(|info| info.parent != first.parent) {
        return Err("Drop items from one folder at a time".into());
    }
    let items = infos.iter().map(|info| TopItem { name: info.name.clone(), is_dir: info.is_dir, dest_name: None }).collect();
    Ok((first.parent.clone(), items))
}

/// The panel or folder an OS drag is over, with the cue (copy where the drop would upload, refused elsewhere).
pub fn os_hover(state: &BrowseState, hit: Option<&HitTarget>) -> Option<(Hover, DropCue)> {
    let hit = hit?;
    let name = hit.folder().filter(|_| !hit.is_up).map(str::to_string);
    let cue = if matches!(resolve_os_drop_target(state, Some(hit)), OsTarget::Upload { .. }) { DropCue::Copy } else { DropCue::Refused };
    Some((Hover { side: hit.side, name }, cue))
}

#[cfg(test)]
#[path = "os_drop_tests.rs"]
mod tests;
