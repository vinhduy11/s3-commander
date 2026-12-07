//! The operations the F-key bar, the keyboard and the context menu ask for. The browser only decides
//! WHEN one runs and on which panel; `BrowserActions` is the seam the later phases implement
//! (phase 4: transfers, rename, delete, new folder; phase 5: viewer, editor, presigned URLs). Until
//! then `NotYetAvailable` answers each with a short toast text and does nothing else.

use crate::browse::browse_state::PatternMode;
use crate::browse::context_menu::MenuAction;
use crate::browse::types::Side;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserOp {
    Rename,
    View,
    Edit,
    Copy,
    Move,
    NewFolder,
    Delete,
    Presign,
    /// The `+` / `-` pattern dialog.
    SelectPattern(PatternMode),
}

impl BrowserOp {
    pub fn name(self) -> &'static str {
        match self {
            BrowserOp::Rename => "Rename",
            BrowserOp::View => "View",
            BrowserOp::Edit => "Edit",
            BrowserOp::Copy => "Copy",
            BrowserOp::Move => "Move",
            BrowserOp::NewFolder => "New folder",
            BrowserOp::Delete => "Delete",
            BrowserOp::Presign => "Presign",
            BrowserOp::SelectPattern(_) => "Select by pattern",
        }
    }
}

/// Implemented by phase 4/5. `run` acts on the panel `side`; it returns the text to toast (empty: nothing to say).
pub trait BrowserActions {
    fn run(&self, op: BrowserOp, side: Side) -> String;
}

pub struct NotYetAvailable;

impl BrowserActions for NotYetAvailable {
    fn run(&self, op: BrowserOp, _side: Side) -> String {
        format!("{} is not available yet", op.name())
    }
}

pub struct FKey {
    pub key: &'static str,
    pub label: &'static str,
    pub op: BrowserOp,
}

pub const FKEYS: [FKey; 8] = [
    FKey { key: "F2", label: "Rename", op: BrowserOp::Rename },
    FKey { key: "F3", label: "View", op: BrowserOp::View },
    FKey { key: "F4", label: "Edit", op: BrowserOp::Edit },
    FKey { key: "F5", label: "Copy", op: BrowserOp::Copy },
    FKey { key: "F6", label: "Move", op: BrowserOp::Move },
    FKey { key: "F7", label: "New folder", op: BrowserOp::NewFolder },
    FKey { key: "F8", label: "Delete", op: BrowserOp::Delete },
    FKey { key: "F9", label: "Presign", op: BrowserOp::Presign },
];

/// `key` is GPUI's lower-case key name ("f5").
pub fn op_for_key(key: &str) -> Option<BrowserOp> {
    FKEYS.iter().find(|fkey| fkey.key.eq_ignore_ascii_case(key)).map(|fkey| fkey.op)
}

/// The context-menu items that run a flow (the rest only change the store or reload).
pub fn op_for_menu(action: &MenuAction) -> Option<BrowserOp> {
    match action {
        MenuAction::View => Some(BrowserOp::View),
        MenuAction::Edit => Some(BrowserOp::Edit),
        MenuAction::Copy => Some(BrowserOp::Copy),
        MenuAction::Move => Some(BrowserOp::Move),
        MenuAction::Presign => Some(BrowserOp::Presign),
        MenuAction::Rename => Some(BrowserOp::Rename),
        MenuAction::Delete => Some(BrowserOp::Delete),
        MenuAction::NewFolder => Some(BrowserOp::NewFolder),
        MenuAction::SelectPattern => Some(BrowserOp::SelectPattern(PatternMode::Select)),
        _ => None,
    }
}

#[cfg(test)]
#[path = "browser_ops_tests.rs"]
mod tests;
