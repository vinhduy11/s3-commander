//! What each operation dialog shows as buttons and keys, without GPUI (`ops_dialogs.tsx`): the title, the
//! rows of buttons (which one has the initial focus, which one is the destructive confirm), what Enter
//! and Esc do. The view in `dialog_view.rs` only draws a `Spec` and runs the `DialogCmd` it is given.

use s3_commander_core::transfer_plan::{ConflictPolicy, Direction, Mode};

use crate::browse::browse_state::PatternMode;
use crate::ops::ops_store::{Dialog, NameKind};
use crate::ops::pattern_dialog::{pattern_button, pattern_title};
use crate::ui::Kind;

/// A decision the dialog buttons and keys can ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogCmd {
    Cancel,
    ConfirmDelete,
    ConfirmPlan,
    Resolve(ConflictPolicy),
    ResolveAll(ConflictPolicy),
    SubmitName,
    ApplyPattern,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BtnSpec {
    pub cmd: DialogCmd,
    pub label: String,
    pub kind: Kind,
    /// Gets the focus when the dialog opens (`data-autofocus`).
    pub autofocus: bool,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Spec {
    pub title: String,
    pub rows: Vec<Vec<BtnSpec>>,
    /// Enter outside a button (`onConfirm`).
    pub enter: Option<DialogCmd>,
    /// Esc closes the dialog (`onCancel`); a busy dialog cannot be closed.
    pub esc: bool,
    /// The dialog has a text field that takes the initial focus.
    pub has_input: bool,
}

impl Spec {
    /// Every button in tab order.
    pub fn buttons(&self) -> impl Iterator<Item = &BtnSpec> {
        self.rows.iter().flatten()
    }
}

fn btn(cmd: DialogCmd, label: &str, kind: Kind) -> BtnSpec {
    BtnSpec { cmd, label: label.into(), kind, autofocus: false, enabled: true }
}

fn focused(mut button: BtnSpec) -> BtnSpec {
    button.autofocus = true;
    button
}

fn cancel() -> BtnSpec {
    btn(DialogCmd::Cancel, "Cancel", Kind::Secondary)
}

/// "Upload", "Download", "Copy", or "Move" for a move.
pub fn action_name(direction: Direction, mode: Mode) -> &'static str {
    match (mode, direction) {
        (Mode::Move, _) => "Move",
        (_, Direction::Upload) => "Upload",
        (_, Direction::Download) => "Download",
        _ => "Copy",
    }
}

/// `can_apply`: the pattern dialog's Select button is enabled only when something matches.
pub fn spec(dialog: &Dialog, can_apply: bool) -> Spec {
    let (title, rows, enter, esc, has_input) = match dialog {
        Dialog::Delete { permanent, .. } => {
            // A permanent delete starts on Cancel and Enter only presses the focused button; a Trash delete
            // keeps the original behaviour (confirm focused, Enter confirms).
            if *permanent {
                let confirm = btn(DialogCmd::ConfirmDelete, "Delete permanently", Kind::DangerFill);
                ("Delete".to_string(), vec![vec![focused(cancel()), confirm]], None, true, false)
            } else {
                let confirm = btn(DialogCmd::ConfirmDelete, "Move to Trash", Kind::Primary);
                ("Delete".to_string(), vec![vec![cancel(), focused(confirm)]], Some(DialogCmd::ConfirmDelete), true, false)
            }
        }
        Dialog::Name { kind, .. } => {
            let title = if *kind == NameKind::Rename { "Rename" } else { "New folder" };
            (title.to_string(), vec![vec![cancel(), btn(DialogCmd::SubmitName, "OK", Kind::Primary)]], Some(DialogCmd::SubmitName), true, true)
        }
        Dialog::Plan { summary, request, .. } => {
            let verb = action_name(summary.direction, request.mode);
            let label = if summary.conflict_count > 0 { "Resolve conflicts" } else { verb };
            (verb.to_string(), vec![vec![cancel(), focused(btn(DialogCmd::ConfirmPlan, label, Kind::Primary))]], Some(DialogCmd::ConfirmPlan), true, false)
        }
        Dialog::Conflicts { summary, index, .. } => {
            let has_more = index + 1 < summary.conflicts.len();
            let mut first = vec![btn(DialogCmd::Resolve(ConflictPolicy::Overwrite), "Overwrite", Kind::Secondary), focused(btn(DialogCmd::Resolve(ConflictPolicy::Skip), "Skip", Kind::Secondary)), btn(DialogCmd::Resolve(ConflictPolicy::KeepBoth), "Keep both", Kind::Secondary)];
            let mut rows = Vec::new();
            if has_more {
                rows.push(first);
                rows.push(vec![
                    btn(DialogCmd::ResolveAll(ConflictPolicy::Overwrite), "Overwrite all", Kind::Secondary),
                    btn(DialogCmd::ResolveAll(ConflictPolicy::Skip), "Skip all", Kind::Secondary),
                    btn(DialogCmd::ResolveAll(ConflictPolicy::KeepBoth), "Keep both all", Kind::Secondary),
                    cancel(),
                ]);
            } else {
                first.push(cancel());
                rows.push(first);
            }
            (format!("Already exists ({} of {})", index + 1, summary.conflicts.len()), rows, None, true, false)
        }
        Dialog::Busy { .. } => ("Working".to_string(), Vec::new(), None, false, false),
        Dialog::Result { title, .. } => (title.clone(), vec![vec![focused(btn(DialogCmd::Cancel, "OK", Kind::Primary))]], Some(DialogCmd::Cancel), true, false),
        Dialog::SelectPattern { mode, .. } => {
            let mut apply = btn(DialogCmd::ApplyPattern, pattern_button(*mode), Kind::Primary);
            apply.enabled = can_apply;
            (pattern_title(*mode).to_string(), vec![vec![cancel(), apply]], Some(DialogCmd::ApplyPattern), true, true)
        }
    };
    Spec { title, rows, enter, esc, has_input }
}

/// Identifies a dialog for focus purposes: the view sets up focus and the text field again only when
/// this changes (a new dialog, the next conflict, or a name dialog that shows a new error).
pub fn dialog_key(dialog: &Dialog) -> String {
    match dialog {
        Dialog::Delete { .. } => "delete".into(),
        Dialog::Name { kind, initial, error, .. } => format!("name:{kind:?}:{initial}:{error}"),
        Dialog::Plan { .. } => "plan".into(),
        Dialog::Conflicts { index, .. } => format!("conflicts:{index}"),
        Dialog::SelectPattern { side, mode } => format!("pattern:{side:?}:{}", matches!(mode, PatternMode::Select)),
        Dialog::Busy { .. } => "busy".into(),
        Dialog::Result { title, lines, .. } => format!("result:{title}:{}", lines.join("|")),
    }
}

#[cfg(test)]
#[path = "dialog_spec_tests.rs"]
mod tests;
