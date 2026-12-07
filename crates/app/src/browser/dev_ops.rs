//! Sandbox screenshot scripts of the operation views (`S3C_DEV_VIEW=ops-delete | ops-conflicts | ops-queue |
//! ops-drag`, with `S3C_DEV_DIRS`). They only draw a state: the delete confirm is shown but never
//! confirmed, the queue rows are made up, the drag is a pointer sequence over two sandbox folders.

use std::collections::HashMap;
use std::time::Duration;

use gpui::{Context, Window, point, px};
use s3_commander_core::transfer_job::{JobSnapshot, JobState, ProgressEvent};
use s3_commander_core::transfer_plan::{ConflictInfo, Direction, ItemFailure, Location, Mode, PlanSummary, TopItem, TransferRequest};

use crate::browse::drag_drop_logic::HitTester;
use crate::browse::types::Side;
use crate::browser::browser_view::BrowserView;
use crate::browser::drag_view::FixedHit;
use crate::browser::geometry::ROW_PX;
use crate::ops::ops_store::Dialog;

fn job(id: &str, title: &str, state: JobState, bytes_done: u64, bytes_total: u64) -> JobSnapshot {
    JobSnapshot { id: id.into(), title: title.into(), state, message: None, item_count: 12, items_done: 4, items_skipped: 0, items_failed: 0, bytes_total, bytes_done, current_name: None, failures: Vec::new(), failures_total: 0 }
}

const SAMPLE_JSON: &str = "{\n  \"service\": \"billing-api\",\n  \"version\": \"2.4.1\",\n  \"replicas\": 3,\n  \"features\": { \"invoices\": true, \"refunds\": false, \"export\": [\"csv\", \"pdf\"] },\n  \"limits\": { \"rate_per_minute\": 600, \"burst\": 50 },\n  \"owners\": [\"payments\", \"platform\"]\n}\n";

fn sample_csv() -> String {
    let mut text = String::from("order_id,customer,city,amount,status\r\n");
    for row in 1..=40 {
        text.push_str(&format!("{},\"Customer {}, Ltd\",{},{}.50,{}\r\n", 1000 + row, row, ["Hanoi", "Hue", "Da Nang", "Saigon"][row % 4], row * 17, if row % 5 == 0 { "refunded" } else { "paid" }));
    }
    text
}

impl BrowserView {
    /// `S3C_DEV_VIEW=viewer-*`: the sample files go into the left sandbox folder before the panels list it.
    pub(super) fn dev_viewer_files(script: &str, left: &str) {
        if script.contains("viewer-") {
            let dir = std::path::Path::new(left);
            let _ = std::fs::write(dir.join("config.json"), SAMPLE_JSON);
            let _ = std::fs::write(dir.join("orders.csv"), sample_csv());
        }
    }

    /// Opens the sample file of a `viewer-*` / `presign-*` script (the panels are listed by now).
    pub(super) fn dev_viewer(&mut self, script: &str, window: &mut Window, cx: &mut Context<Self>) {
        if script.contains("presign-result") {
            let item = |name: &str| s3_commander_core::presign::PresignOutcome { key: format!("reports/{name}"), name: name.into(), url: Some(format!("https://s3.example.test/backups/reports/{name}?X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Expires=3600&X-Amz-Signature=0123456789abcdef")), expires_at: Some(1_900_000_000), error: None };
            let failed = s3_commander_core::presign::PresignOutcome { key: "reports/q5.xlsx".into(), name: "q5.xlsx".into(), url: None, expires_at: None, error: Some("Access denied".into()) };
            self.ops.presign.set(Some(crate::ops::presign_store::PresignDialog::Result { items: vec![item("q3.xlsx"), item("q4.xlsx"), failed], total: 3, capped: false }));
            return;
        }
        let (name, edit) = if script.contains("viewer-csv") { ("orders.csv", true) } else { ("config.json", script.contains("dirty") || script.contains("edit")) };
        let ix = self.store.read(|state| (0..state.left.row_count()).find(|ix| state.left.row_name(*ix) == Some(name)));
        let Some(ix) = ix else { return };
        self.store.update(|state| state.set_cursor(Side::Left, ix as i64));
        let flow = self.ops.viewer_flow.clone();
        let (table, dirty) = (script.contains("csv"), script.contains("dirty"));
        cx.spawn_in(window, async move |this, cx| {
            flow.start(if edit { crate::viewer::viewer_store::ViewerMode::Edit } else { crate::viewer::viewer_store::ViewerMode::View }, Side::Left).await;
            cx.background_executor().timer(Duration::from_millis(500)).await;
            if table {
                flow.set_view(crate::viewer::viewer_store::ViewerView::Table);
            }
            if dirty {
                flow.set_text(&format!("{}\n  // edited", SAMPLE_JSON.trim_end()));
                flow.request_close();
            }
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }

    /// Applies the `ops-*` part of a dev script (the folders are the sandbox ones the panels opened).
    pub(super) fn dev_ops(&mut self, script: &str, left: &str, right: &str, window: &mut Window, cx: &mut Context<Self>) {
        if script.contains("ops-delete") {
            self.store.update(|state| {
                state.set_cursor(Side::Left, 3);
                state.toggle_mark(Side::Left, "a.txt");
                state.toggle_mark(Side::Left, "b.txt");
            });
            self.ops.flow.start_delete(Side::Left);
        }
        if script.contains("ops-conflicts") {
            let item = |name: &str| TopItem { name: name.into(), is_dir: false, dest_name: None };
            let conflicts: Vec<ConflictInfo> = ["report.csv", "notes.txt", "logo.png"]
                .iter()
                .map(|name| ConflictInfo { dest: format!("{right}/{name}"), incoming_size: 48_213, incoming_modified: Some(1_767_000_000), existing_size: Some(51_004), existing_modified: Some(1_760_000_000) })
                .collect();
            let summary = PlanSummary { direction: Direction::LocalCopy, files: 7, dirs: 1, total_bytes: 3_400_000, conflict_count: conflicts.len(), conflicts };
            let request = TransferRequest { source: Location::Local { path: left.into() }, dest: Location::Local { path: right.into() }, items: vec![item("report.csv"), item("notes.txt"), item("logo.png")], mode: Mode::Copy };
            self.ops.store.set_dialog(Some(Dialog::Conflicts { side: Side::Left, dest_side: Side::Right, request, summary, index: 0, per_item: HashMap::new() }));
        }
        if script.contains("ops-queue") {
            let queue = &self.ops.queue;
            queue.apply_state(job("j1", "Upload 12 items to backups/2026/", JobState::Running, 0, 480_000_000));
            for (at, bytes) in [(1_000, 40_000_000), (3_000, 142_000_000)] {
                queue.apply_progress(ProgressEvent { job_id: "j1".into(), item_index: 4, item_count: 12, item_name: "archive-2026-q4.tar.gz".into(), item_bytes_done: bytes / 4, item_bytes_total: 200_000_000, job_bytes_done: bytes, job_bytes_total: 480_000_000 }, at);
            }
            queue.apply_state(job("j2", "Copy 3 items to /tmp/out/", JobState::Queued, 0, 5_000_000));
            let mut failed = job("j3", "Download 5 items to ~/Downloads", JobState::Failed, 1_200_000, 9_000_000);
            failed.items_failed = 2;
            failed.failures_total = 3;
            failed.failures = vec![ItemFailure { name: "reports/q3.xlsx".into(), message: "Access denied".into() }, ItemFailure { name: "reports/q4.xlsx".into(), message: "Connection reset by peer".into() }];
            failed.message = Some("2 of 5 items failed".into());
            queue.apply_state(failed);
            queue.apply_state(job("j4", "Move 2 items to docs/", JobState::Done, 2_000_000, 2_000_000));
            queue.set_expanded(true);
            self.failures_open.insert("j3".into());
        }
        if script.contains("ops-drag") {
            self.store.update(|state| {
                state.toggle_mark(Side::Left, "a.txt");
                state.toggle_mark(Side::Left, "b.txt");
            });
            // The bounds of the rows are known after the first paint.
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(700)).await;
                let _ = this.update(cx, |view, cx| {
                    let (from, to) = (view.ui[0].list_bounds.get(), view.ui[1].list_bounds.get());
                    let start = point(from.origin.x + px(90.), from.origin.y + px((ROW_PX * 3.5) as f32));
                    let target = point(to.origin.x + px(90.), to.origin.y + px((ROW_PX * 1.5) as f32));
                    let hit = FixedHit(view.hit_at(target));
                    debug_assert!(hit.hit(0., 0.).is_some(), "the target row is under the pointer");
                    let mut drag = view.ops.drag();
                    drag.press_row(Side::Left, "a.txt", f32::from(start.x) as f64, f32::from(start.y) as f64, 0, false);
                    for at in [point(start.x + px(10.), start.y), target] {
                        view.store.read(|state| drag.pointer_move(f32::from(at.x) as f64, f32::from(at.y) as f64, false, state, &hit));
                    }
                    drop(drag);
                    cx.notify();
                });
            })
            .detach();
        }
    }
}
