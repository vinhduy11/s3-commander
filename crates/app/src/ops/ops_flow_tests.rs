use std::collections::HashMap;

use super::*;
use crate::browse::fake_api::{listing, page};
use crate::browse::types::PanelEntry;
use crate::ops::ops_test_support::*;
use crate::queue::queue_store::JobMeta;
use s3_commander_core::transfer_plan::{ConflictPolicy, ItemFailure, Location, Mode, Resolutions, TopItem, TransferRequest};
use s3_commander_core::transfer_run::{DeleteReport, RunReport};

fn item(name: &str) -> TopItem {
    TopItem { name: name.into(), is_dir: false, dest_name: None }
}
fn local() -> Location {
    Location::Local { path: "/home/me".into() }
}
fn bucket() -> Location {
    Location::Bucket { bucket: "alpha".into(), prefix: "in/".into() }
}
fn dialog(s: &Setup) -> Option<Dialog> {
    s.store.dialog()
}
fn kind(s: &Setup) -> &'static str {
    match dialog(s) {
        None => "none",
        Some(Dialog::Delete { .. }) => "delete",
        Some(Dialog::Name { .. }) => "name",
        Some(Dialog::Plan { .. }) => "plan",
        Some(Dialog::Conflicts { .. }) => "conflicts",
        Some(Dialog::SelectPattern { .. }) => "pattern",
        Some(Dialog::Busy { .. }) => "busy",
        Some(Dialog::Result { .. }) => "result",
    }
}
fn mark(s: &Setup, side: Side, name: &str) {
    s.rig.store.update(|state| state.toggle_mark(side, name));
}
fn marks(s: &Setup, side: Side) -> usize {
    s.rig.store.read(|state| state.panel(side).marked.len())
}
fn script_preview(s: &Setup, conflicts: Vec<s3_commander_core::transfer_plan::ConflictInfo>) {
    s.ops.preview.answer(move |_| Ok(summary(conflicts.clone())));
}
fn request(items: &[&str], mode: Mode) -> TransferRequest {
    TransferRequest { source: local(), dest: bucket(), items: items.iter().map(|name| item(name)).collect(), mode }
}
fn registered(s: &Setup, id: &str) -> Option<JobMeta> {
    s.events.store().read(|state| state.meta.get(id).cloned())
}

// ---- copy and move flow

#[tokio::test]
async fn shows_a_plan_dialog_from_the_preview_of_the_marked_items_with_the_other_panel_as_destination() {
    let s = setup();
    mark(&s, L, "a.txt");
    mark(&s, L, "b.txt");
    script_preview(&s, vec![]);
    s.flow.start_transfer(Mode::Copy, L).await;
    assert_eq!(s.ops.preview.calls(), [(Some("p1".to_string()), request(&["a.txt", "b.txt"], Mode::Copy))]);
    assert!(matches!(dialog(&s), Some(Dialog::Plan { summary, side: L, dest_side: R, .. }) if summary.files == 3));
}

#[tokio::test]
async fn without_marks_it_operates_on_the_cursor_item_a_preview_error_becomes_a_result_dialog() {
    let s = setup();
    s.ops.preview.answer(|_| Err("bucket does not exist".into()));
    s.flow.start_transfer(Mode::Move, L).await;
    assert_eq!(s.ops.preview.calls()[0].1.items, [item("c.txt")]);
    assert_eq!(dialog(&s), Some(Dialog::Result { title: "Error".into(), lines: vec!["bucket does not exist".into()], failed: vec![] }));
}

#[tokio::test]
async fn nothing_selected_or_no_destination_source_is_an_error_dialog() {
    let s = setup();
    s.rig.store.update(|state| state.set_cursor(L, 0)); // the ".." row
    s.flow.start_transfer(Mode::Copy, L).await;
    assert_eq!(dialog(&s), Some(Dialog::error("Nothing selected")));
    assert!(s.ops.preview.calls().is_empty());
}

#[tokio::test]
async fn without_conflicts_confirming_the_plan_starts_one_job_closes_the_dialog_and_leaves_the_refresh_to_the_queue() {
    let s = setup();
    mark(&s, L, "a.txt");
    script_preview(&s, vec![]);
    s.queue.start.answer(|_| Ok("job-7".into()));
    s.flow.start_transfer(Mode::Copy, L).await;
    s.flow.confirm_plan().await;
    let calls = s.queue.start.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].2, Resolutions::default());
    assert_eq!(registered(&s, "job-7"), Some(JobMeta { source: local(), dest: bucket(), mode: Mode::Copy }));
    assert!(s.rig.api.bucket.calls().is_empty() && s.rig.api.local.calls().is_empty());
    assert_eq!(kind(&s), "none");
}

#[tokio::test]
async fn the_dialog_is_closed_before_the_job_is_even_accepted_no_busy_dialog_for_a_transfer() {
    let s = setup();
    script_preview(&s, vec![]);
    s.flow.start_transfer(Mode::Copy, L).await;
    let accept = s.queue.start.defer();
    let flow = s.flow.clone();
    let pending = tokio::spawn(async move { flow.confirm_plan().await });
    tokio::task::yield_now().await;
    assert_eq!(kind(&s), "none");
    accept.send(Ok("job-1".into())).unwrap();
    pending.await.unwrap();
    assert_eq!(kind(&s), "none");
}

#[tokio::test]
async fn a_move_starts_a_move_job_and_clears_the_source_marks_at_once() {
    let s = setup();
    mark(&s, L, "a.txt");
    script_preview(&s, vec![]);
    s.queue.start.answer(|_| Ok("job-2".into()));
    s.flow.start_transfer(Mode::Move, L).await;
    s.flow.confirm_plan().await;
    assert_eq!(s.queue.start.calls()[0].1.mode, Mode::Move);
    assert_eq!(registered(&s, "job-2").map(|meta| meta.mode), Some(Mode::Move));
    assert_eq!(marks(&s, L), 0);
}

#[tokio::test]
async fn a_job_that_could_not_be_started_is_shown_as_an_error_and_no_job_is_registered() {
    let s = setup();
    script_preview(&s, vec![]);
    s.queue.start.answer(|_| Err("no active server profile selected".into()));
    s.flow.start_transfer(Mode::Copy, L).await;
    s.flow.confirm_plan().await;
    assert_eq!(dialog(&s), Some(Dialog::error("no active server profile selected")));
    assert!(s.events.store().read(|state| state.meta.is_empty()));
}

#[tokio::test]
async fn a_second_start_while_a_dialog_is_open_is_ignored() {
    let s = setup();
    s.store.set_dialog(Some(Dialog::Busy { label: "x".into() }));
    s.flow.start_transfer(Mode::Copy, L).await;
    s.flow.start_delete(L);
    s.flow.start_new_folder(L);
    s.flow.start_rename(L);
    assert!(s.ops.preview.calls().is_empty());
    assert_eq!(kind(&s), "busy");
}

// ---- conflict resolution

async fn open_conflicts(s: &Setup) {
    script_preview(s, vec![conflict("a.txt"), conflict("b.txt"), conflict("c.txt")]);
    s.queue.start.answer(|_| Ok("job-1".into()));
    s.flow.start_transfer(Mode::Copy, L).await;
    s.flow.confirm_plan().await;
}
fn per_item(entries: &[(&str, ConflictPolicy)]) -> HashMap<String, ConflictPolicy> {
    entries.iter().map(|(name, policy)| (format!("alpha/in/{name}"), *policy)).collect()
}

#[tokio::test]
async fn walks_through_the_conflicts_one_at_a_time_and_runs_only_after_the_last_one_is_decided() {
    let s = setup();
    open_conflicts(&s).await;
    assert!(matches!(dialog(&s), Some(Dialog::Conflicts { index: 0, .. })));
    s.flow.resolve_conflict(ConflictPolicy::Overwrite).await;
    assert!(matches!(dialog(&s), Some(Dialog::Conflicts { index: 1, .. })));
    s.flow.resolve_conflict(ConflictPolicy::Skip).await;
    assert!(s.queue.start.calls().is_empty());
    s.flow.resolve_conflict(ConflictPolicy::KeepBoth).await;
    let calls = s.queue.start.calls();
    assert_eq!(calls.len(), 1);
    let expected = per_item(&[("a.txt", ConflictPolicy::Overwrite), ("b.txt", ConflictPolicy::Skip), ("c.txt", ConflictPolicy::KeepBoth)]);
    assert_eq!(calls[0].2, Resolutions { per_item: expected, default: None });
}

#[tokio::test]
async fn an_all_button_resolves_every_remaining_conflict_at_once() {
    for policy in [ConflictPolicy::Overwrite, ConflictPolicy::Skip, ConflictPolicy::KeepBoth] {
        let s = setup();
        open_conflicts(&s).await;
        s.flow.resolve_conflict(ConflictPolicy::Skip).await;
        s.flow.resolve_all_conflicts(policy).await;
        let calls = s.queue.start.calls();
        assert_eq!(calls.len(), 1, "{policy:?}");
        assert_eq!(calls[0].2, Resolutions { per_item: per_item(&[("a.txt", ConflictPolicy::Skip)]), default: Some(policy) });
    }
}

#[tokio::test]
async fn cancel_aborts_the_whole_operation_before_anything_runs() {
    let s = setup();
    open_conflicts(&s).await;
    s.flow.resolve_conflict(ConflictPolicy::Overwrite).await;
    s.flow.cancel_dialog();
    assert_eq!(kind(&s), "none");
    assert!(s.queue.start.calls().is_empty());
    assert!(s.rig.api.bucket.calls().is_empty());
}

#[tokio::test]
async fn the_busy_dialog_has_no_cancel() {
    let s = setup();
    s.store.set_dialog(Some(Dialog::Busy { label: "Deleting...".into() }));
    s.flow.cancel_dialog();
    assert_eq!(kind(&s), "busy");
}

// ---- delete flow

#[tokio::test]
async fn delete_asks_for_confirmation_permanent_on_a_server_panel_trash_on_a_local_one() {
    let s = setup();
    s.flow.start_delete(L);
    assert!(matches!(dialog(&s), Some(Dialog::Delete { permanent: false, items, .. }) if items == [item("c.txt")]));
    s.flow.cancel_dialog();
    s.flow.start_delete(R);
    assert!(matches!(dialog(&s), Some(Dialog::Delete { permanent: true, items, .. }) if items == [item("old.txt")]));
}

#[tokio::test]
async fn confirming_deletes_the_marked_items_and_refreshes_that_panel_only() {
    let s = setup();
    mark(&s, R, "old.txt");
    s.ops.delete.answer(|_| Ok(DeleteReport { deleted: 1, failed: vec![] }));
    s.flow.start_delete(R);
    s.flow.confirm_delete().await;
    assert_eq!(s.ops.delete.calls(), [(Some("p1".to_string()), bucket(), vec![item("old.txt")])]);
    assert!(!s.rig.api.bucket.calls().is_empty());
    assert!(s.rig.api.local.calls().is_empty());
    assert_eq!(marks(&s, R), 0);
    assert_eq!(kind(&s), "none");
}

#[tokio::test]
async fn delete_failures_are_reported() {
    let s = setup();
    let failed = vec![ItemFailure { name: "c.txt".into(), message: "trash unavailable".into() }];
    let report = failed.clone();
    s.ops.delete.answer(move |_| Ok(DeleteReport { deleted: 0, failed: report.clone() }));
    s.flow.start_delete(L);
    s.flow.confirm_delete().await;
    assert_eq!(dialog(&s), Some(Dialog::Result { title: "Delete finished with errors".into(), lines: vec!["0 deleted, 1 failed".into()], failed }));
}

#[tokio::test]
async fn a_delete_call_that_fails_is_an_error_dialog_after_the_refresh() {
    let s = setup();
    s.ops.delete.answer(|_| Err("denied".into()));
    s.flow.start_delete(L);
    s.flow.confirm_delete().await;
    assert_eq!(dialog(&s), Some(Dialog::error("denied")));
    assert!(!s.rig.api.local.calls().is_empty());
}

#[tokio::test]
async fn delete_does_nothing_when_nothing_is_selected() {
    let s = setup();
    s.rig.store.update(|state| state.set_cursor(L, 0)); // the ".." row
    s.flow.start_delete(L);
    assert_eq!(dialog(&s), Some(Dialog::error("Nothing selected")));
}

// ---- new folder and rename

#[tokio::test]
async fn new_folder_creates_in_the_panels_location_refreshes_and_puts_the_cursor_on_it() {
    let s = setup();
    s.rig.api.bucket.answer(|_| Ok(page(vec![file("old.txt"), PanelEntry::dir("fresh")], None)));
    s.flow.start_new_folder(R);
    assert!(matches!(dialog(&s), Some(Dialog::Name { kind: NameKind::NewFolder, initial, .. }) if initial.is_empty()));
    s.flow.submit_name("fresh").await;
    assert_eq!(s.ops.folder.calls(), [(Some("p1".to_string()), bucket(), "fresh".to_string())]);
    assert_eq!(kind(&s), "none");
    // listing is [dir fresh, old.txt] and the panel is below the root, so ".." + fresh = row 1
    assert_eq!(s.rig.store.read(|state| state.panel(R).cursor), 1);
}

#[tokio::test]
async fn a_failed_new_folder_keeps_the_dialog_open_with_the_error() {
    let s = setup();
    s.ops.folder.answer(|_| Err("already exists: x".into()));
    s.flow.start_new_folder(L);
    s.flow.submit_name("x").await;
    assert!(matches!(dialog(&s), Some(Dialog::Name { error, initial, .. }) if error == "already exists: x" && initial == "x"));
    assert!(s.rig.api.local.calls().is_empty(), "no refresh after a failure");
}

#[tokio::test]
async fn an_empty_or_unchanged_name_is_refused_without_calling_the_backend() {
    let s = setup();
    s.flow.start_rename(L);
    assert!(matches!(dialog(&s), Some(Dialog::Name { kind: NameKind::Rename, initial, .. }) if initial == "c.txt"));
    s.flow.submit_name("   ").await;
    assert!(matches!(dialog(&s), Some(Dialog::Name { error, .. }) if error == "Enter a name"));
    s.flow.submit_name("c.txt").await;
    assert!(matches!(dialog(&s), Some(Dialog::Name { error, .. }) if error == "Enter a different name"));
    assert!(s.ops.rename.calls().is_empty());
}

#[tokio::test]
async fn rename_renames_the_cursor_item_marks_ignored_and_reports_partial_failures() {
    let s = setup();
    mark(&s, L, "a.txt");
    let failed = vec![ItemFailure { name: "alpha/in/x".into(), message: "boom".into() }];
    let report = failed.clone();
    s.ops.rename.answer(move |_| Ok(RunReport { transferred: 3, failed: report.clone(), ..RunReport::default() }));
    s.flow.start_rename(L);
    s.flow.submit_name("renamed.txt").await;
    assert_eq!(s.ops.rename.calls(), [(Some("p1".to_string()), local(), item("c.txt"), "renamed.txt".to_string())]);
    assert!(!s.rig.api.local.calls().is_empty());
    assert_eq!(dialog(&s), Some(Dialog::Result { title: "Rename finished with errors".into(), lines: vec!["Some items could not be renamed".into()], failed }));
}

#[tokio::test]
async fn a_clean_rename_closes_the_dialog_and_focuses_the_new_name() {
    let s = setup();
    s.rig.api.local.answer(|_| Ok(listing("/home/me", vec![file("a.txt"), file("z.txt")])));
    s.flow.start_rename(L);
    s.flow.submit_name("z.txt").await;
    assert_eq!(kind(&s), "none");
    assert_eq!(s.rig.store.read(|state| state.panel(L).cursor), 2); // ".." + a.txt + z.txt
}

// ---- one activation, one job (a double click or key repeat on a multi-thread executor)

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_confirms_of_one_plan_start_one_job() {
    for round in 0..200 {
        let s = setup();
        script_preview(&s, vec![]);
        s.flow.start_transfer(Mode::Copy, L).await;
        let gate = std::sync::Arc::new(tokio::sync::Barrier::new(2));
        let tasks: Vec<_> = (0..2)
            .map(|_| {
                let (flow, gate) = (s.flow.clone(), gate.clone());
                tokio::spawn(async move {
                    gate.wait().await;
                    flow.confirm_plan().await;
                })
            })
            .collect();
        for task in tasks {
            task.await.unwrap();
        }
        assert_eq!(s.queue.start.calls().len(), 1, "round {round}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_conflict_decisions_and_delete_confirms_run_once() {
    for round in 0..200 {
        let s = setup();
        open_conflicts(&s).await;
        s.flow.resolve_conflict(ConflictPolicy::Skip).await;
        s.flow.resolve_conflict(ConflictPolicy::Skip).await; // the last one is next
        let gate = std::sync::Arc::new(tokio::sync::Barrier::new(2));
        let tasks: Vec<_> = (0..2)
            .map(|_| {
                let (flow, gate) = (s.flow.clone(), gate.clone());
                tokio::spawn(async move {
                    gate.wait().await;
                    flow.resolve_conflict(ConflictPolicy::Overwrite).await;
                })
            })
            .collect();
        for task in tasks {
            task.await.unwrap();
        }
        assert_eq!(s.queue.start.calls().len(), 1, "conflicts, round {round}");

        let s = setup();
        s.flow.start_delete(L);
        let gate = std::sync::Arc::new(tokio::sync::Barrier::new(2));
        let tasks: Vec<_> = (0..2)
            .map(|_| {
                let (flow, gate) = (s.flow.clone(), gate.clone());
                tokio::spawn(async move {
                    gate.wait().await;
                    flow.confirm_delete().await;
                })
            })
            .collect();
        for task in tasks {
            task.await.unwrap();
        }
        assert_eq!(s.ops.delete.calls().len(), 1, "delete, round {round}");
    }
}

#[tokio::test]
async fn confirming_a_delete_clears_the_marks_even_when_the_reload_fails() {
    let s = setup();
    s.rig.api.bucket.answer(|_| Err("listing failed".into()));
    mark(&s, R, "old.txt");
    s.flow.start_delete(R);
    s.flow.confirm_delete().await;
    assert_eq!(marks(&s, R), 0);
}

// ---- Lock while something is in flight

#[tokio::test]
async fn a_plan_that_arrives_after_the_lock_is_discarded() {
    let s = setup();
    let answer = s.ops.preview.defer();
    let flow = s.flow.clone();
    let planning = tokio::spawn(async move { flow.start_transfer(Mode::Copy, L).await });
    tokio::task::yield_now().await;
    assert_eq!(kind(&s), "busy");
    s.store.set_dialog(None);
    s.store.bump_epoch(); // what Ops::reset does on Lock
    answer.send(Ok(summary(vec![]))).unwrap();
    planning.await.unwrap();
    assert_eq!(kind(&s), "none");
}

#[tokio::test]
async fn a_delete_or_rename_result_that_arrives_after_the_lock_shows_nothing() {
    let s = setup();
    let answer = s.ops.delete.defer();
    s.flow.start_delete(L);
    let flow = s.flow.clone();
    let deleting = tokio::spawn(async move { flow.confirm_delete().await });
    tokio::task::yield_now().await;
    s.store.set_dialog(None);
    s.store.bump_epoch();
    answer.send(Err("denied".into())).unwrap();
    deleting.await.unwrap();
    assert_eq!(kind(&s), "none");
}
