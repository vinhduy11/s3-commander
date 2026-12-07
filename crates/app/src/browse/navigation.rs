//! Pure helpers for panel paths and rows. Local paths are absolute ("/a/b"); bucket paths are key
//! prefixes ("" for the root, "a/b/" below it). Windows ones start with a drive; see `local_path`.

use super::local_path::{is_local_root, join_local, parent_local};
use super::types::{PanelEntry, PanelSource, Row};

/// Same kind, and for a bucket the same bucket.
pub fn same_source(first: Option<&PanelSource>, second: Option<&PanelSource>) -> bool {
    first == second
}

pub fn is_root(source: &PanelSource, path: &str) -> bool {
    match source {
        PanelSource::Local => is_local_root(path),
        PanelSource::Bucket(_) => path.is_empty(),
    }
}

pub fn child_path(source: &PanelSource, path: &str, name: &str) -> String {
    match source {
        PanelSource::Bucket(_) => format!("{path}{name}/"),
        PanelSource::Local => join_local(path, name),
    }
}

/// Parent path plus the name of the directory we leave (to put the cursor back on it).
#[derive(Debug, Clone, PartialEq)]
pub struct Parent {
    pub path: String,
    pub focus_name: String,
}

/// `None` at the root.
pub fn parent_of(source: &PanelSource, path: &str) -> Option<Parent> {
    if is_root(source, path) {
        return None;
    }
    match source {
        PanelSource::Local => parent_local(path).map(|(path, focus_name)| Parent { path, focus_name }),
        PanelSource::Bucket(_) => {
            let trimmed = &path[..path.len() - 1];
            let cut = trimmed.rfind('/').map_or(0, |cut| cut + 1);
            Some(Parent { path: trimmed[..cut].to_string(), focus_name: trimmed[cut..].to_string() })
        }
    }
}

/// Whether a panel shows a ".." row first.
pub fn has_up_row(source: Option<&PanelSource>, path: &str) -> bool {
    source.is_some_and(|source| !is_root(source, path))
}

/// Rows shown in a panel: a ".." row (unless at the root) followed by the entries.
pub fn build_rows(source: Option<&PanelSource>, path: &str, entries: &[PanelEntry]) -> Vec<Row> {
    let up = has_up_row(source, path).then(|| Row { entry: PanelEntry::dir(".."), is_up: true });
    up.into_iter().chain(entries.iter().map(|entry| Row { entry: entry.clone(), is_up: false })).collect()
}

pub fn split_name(name: &str) -> (String, String) {
    match name.rfind('.') {
        Some(dot) if dot >= 1 => (name[..dot].to_string(), name[dot + 1..].to_string()),
        _ => (name.to_string(), String::new()),
    }
}

const KB: f64 = 1024.0;
const MB: f64 = KB * KB;
const GB: f64 = MB * KB;

/// `toFixed`: an exact tie rounds up (Rust's formatter would round it to even).
fn fixed(value: f64, decimals: i32) -> String {
    let scale = 10f64.powi(decimals);
    format!("{:.*}", decimals as usize, (value * scale).round() / scale)
}

pub fn format_size(bytes: u64) -> String {
    let value = bytes as f64;
    if value < KB {
        format!("{bytes} B")
    } else if value < MB {
        format!("{} KB", fixed(value / KB, 1))
    } else if value < GB {
        format!("{} MB", fixed(value / MB, 1))
    } else {
        format!("{} GB", fixed(value / GB, 2))
    }
}

/// Local time, `2026-11-26 14:30`; empty without a date.
pub fn format_date(epoch_seconds: Option<i64>) -> String {
    use chrono::TimeZone;
    epoch_seconds
        .and_then(|secs| chrono::Local.timestamp_opt(secs, 0).single())
        .map_or_else(String::new, |time| time.format("%Y-%m-%d %H:%M").to_string())
}

#[cfg(test)]
#[path = "navigation_tests.rs"]
mod tests;
