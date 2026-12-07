use std::collections::HashMap;

use s3_commander_core::transfer_plan::{ConflictInfo, ConflictPolicy, Direction, Location, Mode, PlanSummary, TopItem, TransferRequest};

use super::*;
use crate::browse::types::Side;

fn item(name: &str) -> TopItem {
    TopItem { name: name.into(), is_dir: false, dest_name: None }
}

fn summary(conflicts: usize) -> PlanSummary {
    let list = (0..conflicts).map(|n| ConflictInfo { dest: format!("b/{n}"), incoming_size: 1, incoming_modified: None, existing_size: Some(1), existing_modified: None }).collect();
    PlanSummary { direction: Direction::Upload, files: 3, dirs: 0, total_bytes: 9, conflict_count: conflicts, conflicts: list }
}

fn conflicts_at(total: usize, index: usize) -> Dialog {
    let request = TransferRequest { source: Location::Local { path: "/a".into() }, dest: Location::Bucket { bucket: "b".into(), prefix: String::new() }, items: vec![item("x")], mode: Mode::Copy };
    Dialog::Conflicts { side: Side::Left, dest_side: Side::Right, request, summary: summary(total), index, per_item: HashMap::new() }
}

fn labels(spec: &Spec) -> Vec<Vec<String>> {
    spec.rows.iter().map(|row| row.iter().map(|b| b.label.clone()).collect()).collect()
}

#[test]
fn the_all_buttons_show_only_while_more_conflicts_follow() {
    assert_eq!(labels(&spec(&conflicts_at(3, 0), true)), [vec!["Overwrite", "Skip", "Keep both"], vec!["Overwrite all", "Skip all", "Keep both all", "Cancel"]]);
    assert_eq!(labels(&spec(&conflicts_at(3, 1), true))[1].len(), 4, "still one more to come");
    assert_eq!(labels(&spec(&conflicts_at(3, 2), true)), [vec!["Overwrite", "Skip", "Keep both", "Cancel"]], "the last one has no all buttons");
    assert_eq!(labels(&spec(&conflicts_at(1, 0), true)).len(), 1, "a single conflict has no all buttons");
}

#[test]
fn a_conflict_dialog_starts_on_skip_and_enter_does_not_decide() {
    let spec = spec(&conflicts_at(2, 0), true);
    assert_eq!(spec.buttons().find(|b| b.autofocus).map(|b| b.cmd), Some(DialogCmd::Resolve(ConflictPolicy::Skip)));
    assert_eq!(spec.enter, None);
    assert_eq!(spec.title, "Already exists (1 of 2)");
}

#[test]
fn a_permanent_delete_is_the_filled_red_confirm_and_a_trash_delete_is_primary() {
    let delete = |permanent| Dialog::Delete { side: Side::Left, location: Location::Local { path: "/a".into() }, items: vec![item("x")], permanent };
    let permanent = spec(&delete(true), true);
    let confirm = permanent.buttons().find(|b| b.cmd == DialogCmd::ConfirmDelete).unwrap();
    assert_eq!((confirm.label.as_str(), confirm.kind, confirm.autofocus), ("Delete permanently", Kind::DangerFill, false));
    assert_eq!(permanent.buttons().find(|b| b.autofocus).map(|b| b.cmd), Some(DialogCmd::Cancel), "a permanent delete starts on Cancel");
    assert_eq!(permanent.enter, None, "Enter only presses the focused button");
    assert_eq!(spec(&delete(false), true).enter, Some(DialogCmd::ConfirmDelete));
    assert_eq!(labels(&spec(&delete(false), true))[0], ["Cancel", "Move to Trash"]);
}

#[test]
fn a_busy_dialog_cannot_be_closed_and_has_no_buttons() {
    let busy = spec(&Dialog::Busy { label: "x".into() }, true);
    assert!(!busy.esc && busy.rows.is_empty() && busy.enter.is_none());
}

#[test]
fn the_pattern_button_is_disabled_until_something_matches() {
    let dialog = Dialog::SelectPattern { side: Side::Left, mode: PatternMode::Select };
    assert!(!spec(&dialog, false).buttons().find(|b| b.cmd == DialogCmd::ApplyPattern).unwrap().enabled);
    assert!(spec(&dialog, true).buttons().find(|b| b.cmd == DialogCmd::ApplyPattern).unwrap().enabled);
    assert_eq!(spec(&Dialog::SelectPattern { side: Side::Left, mode: PatternMode::Deselect }, true).title, "Deselect by pattern");
}

#[test]
fn the_plan_title_names_the_direction_and_a_move_is_always_move() {
    assert_eq!(action_name(Direction::Upload, Mode::Copy), "Upload");
    assert_eq!(action_name(Direction::Download, Mode::Copy), "Download");
    assert_eq!(action_name(Direction::LocalCopy, Mode::Copy), "Copy");
    assert_eq!(action_name(Direction::Upload, Mode::Move), "Move");
}

#[test]
fn a_name_dialog_with_a_new_error_is_a_new_dialog_for_focus() {
    let name = |error: &str| Dialog::Name { kind: NameKind::NewFolder, side: Side::Left, location: Location::Local { path: "/a".into() }, item: None, initial: "x".into(), error: error.into() };
    assert_ne!(dialog_key(&name("")), dialog_key(&name("exists")));
    assert_eq!(dialog_key(&conflicts_at(3, 1)), "conflicts:1");
}
