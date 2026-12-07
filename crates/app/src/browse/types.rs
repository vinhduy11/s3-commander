//! Shared browser types: sides, sources, entries, rows and the marked set.

use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    pub const BOTH: [Side; 2] = [Side::Left, Side::Right];

    pub fn other(self) -> Side {
        match self {
            Side::Left => Side::Right,
            Side::Right => Side::Left,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PanelSource {
    Local,
    Bucket(String),
}

impl PanelSource {
    pub fn is_bucket(&self) -> bool {
        matches!(self, PanelSource::Bucket(_))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PanelEntry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    /// Seconds since the Unix epoch.
    pub modified: Option<i64>,
}

impl PanelEntry {
    pub fn file(name: &str, size: u64, modified: Option<i64>) -> Self {
        Self { name: name.into(), is_dir: false, size, modified }
    }

    pub fn dir(name: &str) -> Self {
        Self { name: name.into(), is_dir: true, size: 0, modified: None }
    }
}

/// A row of a panel: an entry, or the ".." row.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub entry: PanelEntry,
    pub is_up: bool,
}

impl Row {
    pub fn name(&self) -> &str {
        &self.entry.name
    }
}

/// The marked names. A name, never an index, so a re-sorted list keeps its selection.
pub type Marks = BTreeSet<String>;
