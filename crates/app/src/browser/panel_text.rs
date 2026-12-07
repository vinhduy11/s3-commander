//! Texts a panel shows: the path, the footer and the source selector label.

use crate::browse::navigation::format_size;
use crate::browse::panel_state::PanelState;
use crate::browse::types::PanelSource;

/// The path field when not editing: a server path starts with "/".
pub fn shown_path(panel: &PanelState) -> String {
    match panel.source {
        Some(PanelSource::Bucket(_)) => format!("/{}", panel.path),
        _ => panel.path.clone(),
    }
}

/// What the path field holds when editing starts.
pub fn edit_text(panel: &PanelState) -> String {
    match &panel.source {
        Some(PanelSource::Bucket(bucket)) => format!("s3://{bucket}/{}", panel.path),
        _ => panel.path.clone(),
    }
}

/// Footer line: error, loading, notice, selection, else the item count.
pub fn footer_text(panel: &PanelState) -> String {
    if !panel.error.is_empty() {
        return panel.error.clone();
    }
    if panel.loading {
        return "Loading...".into();
    }
    if !panel.notice.is_empty() {
        return panel.notice.clone();
    }
    if !panel.marked.is_empty() {
        let size: u64 = panel.entries.iter().filter(|entry| panel.marked.contains(&entry.name) && !entry.is_dir).map(|entry| entry.size).sum();
        return format!("{} selected, {}", panel.marked.len(), format_size(size));
    }
    format!("{} item(s){}", panel.entries.len(), if panel.next_token.is_some() { " (more below)" } else { "" })
}

pub fn source_label(source: Option<&PanelSource>) -> String {
    match source {
        None => "(choose source)".into(),
        Some(PanelSource::Local) => "Local".into(),
        Some(PanelSource::Bucket(bucket)) => bucket.clone(),
    }
}

#[cfg(test)]
#[path = "panel_text_tests.rs"]
mod tests;
