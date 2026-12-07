//! `drop_flow.test.tsx`: a drop enters the same plan, conflict and job flow as F5 and F6.

use crate::ops::ops_store::Dialog;
use crate::ops::ops_test_support::*;
use crate::browse::ops_targets::Operation;
use s3_commander_core::transfer_plan::{Location, Mode, Resolutions, TopItem, TransferRequest};

fn operation() -> Operation {
    Operation {
        side: L,
        dest_side: R,
        source: Location::Local { path: "/home/u".into() },
        dest: Location::Bucket { bucket: "alpha".into(), prefix: "in/docs/".into() },
        items: vec![TopItem { name: "a.txt".into(), is_dir: false, dest_name: None }],
    }
}

#[tokio::test]
async fn previews_the_given_operation_and_opens_the_same_plan_dialog_as_f5_and_f6() {
    let s = setup();
    s.ops.preview.answer(|_| Ok(summary(vec![])));
    s.flow.start_transfer_of(operation(), Mode::Move).await;
    let op = operation();
    assert_eq!(s.ops.preview.calls(), [(Some("p1".to_string()), TransferRequest { source: op.source, dest: op.dest, items: op.items, mode: Mode::Move })]);
    assert!(matches!(s.store.dialog(), Some(Dialog::Plan { side: L, dest_side: R, .. })));
}

#[tokio::test]
async fn confirming_the_dropped_plan_starts_a_job_and_closes_the_dialog_at_once() {
    let s = setup();
    s.ops.preview.answer(|_| Ok(summary(vec![])));
    s.queue.start.answer(|_| Ok("job-9".into()));
    s.flow.start_transfer_of(operation(), Mode::Copy).await;
    s.flow.confirm_plan().await;
    let op = operation();
    let calls = s.queue.start.calls();
    assert_eq!(calls[0].1, TransferRequest { source: op.source.clone(), dest: op.dest.clone(), items: op.items, mode: Mode::Copy });
    assert_eq!(calls[0].2, Resolutions::default());
    assert_eq!(s.events.store().read(|state| state.meta.get("job-9").map(|meta| (meta.source.clone(), meta.dest.clone(), meta.mode))), Some((op.source, op.dest, Mode::Copy)));
    assert!(s.store.dialog().is_none());
}

#[tokio::test]
async fn does_nothing_while_another_dialog_is_open() {
    let s = setup();
    s.store.set_dialog(Some(Dialog::Busy { label: "x".into() }));
    s.flow.start_transfer_of(operation(), Mode::Copy).await;
    assert!(s.ops.preview.calls().is_empty());
}
