//! `handleOsDrop` of `os_drop.test.ts`: an OS file drop uploads through the same flow as F5.

use super::*;
use crate::browse::drag_drop_logic::HitTarget;
use crate::browse::drag_drop_logic::{HitMap, Rect};
use crate::ops::ops_store::Dialog;
use crate::ops::ops_test_support::*;
use s3_commander_core::local::DroppedPath;
use s3_commander_core::transfer_plan::{Location, Mode, TopItem, TransferRequest};

fn hits() -> HitMap {
    let rect = |left, top, right, bottom| Rect { left, top, right, bottom };
    let mut map = HitMap::default();
    map.add(rect(0.0, 0.0, 100.0, 400.0), HitTarget::body(L));
    map.add(rect(100.0, 0.0, 400.0, 400.0), HitTarget::body(R));
    map.add(rect(150.0, 50.0, 300.0, 150.0), HitTarget::row(R, "docs", true));
    map
}
fn dropped(name: &str, is_dir: bool) -> DroppedPath {
    DroppedPath { parent: "/Users/x".into(), name: name.into(), is_dir }
}
fn item(name: &str, is_dir: bool) -> TopItem {
    TopItem { name: name.into(), is_dir, dest_name: None }
}
fn paths() -> Vec<String> {
    vec!["/Users/x/photo.jpg".into(), "/Users/x/album".into()]
}
fn setup_os() -> Setup {
    let s = setup();
    s.ops.stat.answer(|_| Ok(vec![dropped("photo.jpg", false), dropped("album", true)]));
    s.ops.preview.answer(|_| Ok(summary(vec![])));
    s
}

#[tokio::test]
async fn starts_a_copy_upload_into_the_folder_under_the_pointer_through_the_shared_flow() {
    let s = setup_os();
    // physical (400, 200) at ratio 2 is css (200, 100): the docs row
    let message = s.flow.handle_os_drop(paths(), Point { x: 400.0, y: 200.0 }, 2.0, &hits()).await;
    assert_eq!(message, None);
    assert_eq!(
        s.ops.preview.calls(),
        [(
            Some("p1".to_string()),
            TransferRequest {
                source: Location::Local { path: "/Users/x".into() },
                dest: Location::Bucket { bucket: "alpha".into(), prefix: "in/docs/".into() },
                items: vec![item("photo.jpg", false), item("album", true)],
                mode: Mode::Copy,
            }
        )]
    );
    assert!(matches!(s.store.dialog(), Some(Dialog::Plan { side: R, dest_side: R, .. })));
}

#[tokio::test]
async fn ignores_a_drop_on_a_local_panel_with_a_message_and_runs_nothing() {
    let s = setup_os();
    let message = s.flow.handle_os_drop(paths(), Point { x: 10.0, y: 10.0 }, 1.0, &hits()).await;
    assert!(message.is_some_and(|text| text.to_lowercase().contains("server")));
    assert!(s.ops.preview.calls().is_empty());
    assert!(s.ops.stat.calls().is_empty());
}

#[tokio::test]
async fn ignores_everything_while_a_dialog_is_open() {
    let s = setup_os();
    s.store.set_dialog(Some(Dialog::Busy { label: "x".into() }));
    assert_eq!(s.flow.handle_os_drop(paths(), Point { x: 10.0, y: 10.0 }, 1.0, &hits()).await, None);
    assert!(s.ops.preview.calls().is_empty() && s.ops.stat.calls().is_empty());
}

#[tokio::test]
async fn reports_an_unreadable_path_instead_of_failing_silently() {
    let s = setup_os();
    s.ops.stat.answer(|_| Err("not found: /Users/x/gone".into()));
    let message = s.flow.handle_os_drop(vec!["/Users/x/gone".into()], Point { x: 200.0, y: 100.0 }, 1.0, &hits()).await;
    assert!(message.is_some_and(|text| text.contains("not found")));
    assert!(s.ops.preview.calls().is_empty());
}

#[tokio::test]
async fn refuses_items_from_different_folders_with_a_message() {
    let s = setup_os();
    s.ops.stat.answer(|_| Ok(vec![DroppedPath { parent: "/a".into(), name: "x".into(), is_dir: false }, DroppedPath { parent: "/b".into(), name: "y".into(), is_dir: false }]));
    let message = s.flow.handle_os_drop(paths(), Point { x: 200.0, y: 100.0 }, 1.0, &hits()).await;
    assert!(message.is_some_and(|text| text.contains("one folder")));
    assert!(s.ops.preview.calls().is_empty());
}

#[tokio::test]
async fn a_drop_outside_both_panels_is_ignored_silently() {
    let s = setup_os();
    assert_eq!(s.flow.handle_os_drop(paths(), Point { x: 900.0, y: 900.0 }, 1.0, &hits()).await, None);
    assert!(s.ops.stat.calls().is_empty());
}
