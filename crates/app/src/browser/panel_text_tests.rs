use super::*;
use crate::browse::panel_state::PanelState;
use crate::browse::types::{PanelEntry, PanelSource};

fn panel() -> PanelState {
    PanelState { source: Some(PanelSource::Local), path: "/tmp/a".into(), entries: vec![PanelEntry::dir("d"), PanelEntry::file("a.txt", 1024, None), PanelEntry::file("b.txt", 1024, None)], ..PanelState::empty() }
}

#[test]
fn path_shown_and_edited() {
    let local = panel();
    assert_eq!(shown_path(&local), "/tmp/a");
    assert_eq!(edit_text(&local), "/tmp/a");
    let server = PanelState { source: Some(PanelSource::Bucket("photos".into())), path: "2026/".into(), ..PanelState::empty() };
    assert_eq!(shown_path(&server), "/2026/");
    assert_eq!(edit_text(&server), "s3://photos/2026/");
}

#[test]
fn footer_counts_items_and_hints_at_more() {
    let mut p = panel();
    assert_eq!(footer_text(&p), "3 item(s)");
    p.next_token = Some("t".into());
    assert_eq!(footer_text(&p), "3 item(s) (more below)");
}

#[test]
fn footer_priority_is_error_loading_notice_selection() {
    let mut p = panel();
    p.marked.insert("a.txt".into());
    p.marked.insert("b.txt".into());
    p.marked.insert("d".into());
    assert_eq!(footer_text(&p), "3 selected, 2.0 KB"); // folders add no size
    p.notice = "Folder no longer exists, showing /tmp".into();
    assert_eq!(footer_text(&p), "Folder no longer exists, showing /tmp");
    p.loading = true;
    assert_eq!(footer_text(&p), "Loading...");
    p.error = "boom".into();
    assert_eq!(footer_text(&p), "boom");
}

#[test]
fn source_labels() {
    assert_eq!(source_label(None), "(choose source)");
    assert_eq!(source_label(Some(&PanelSource::Local)), "Local");
    assert_eq!(source_label(Some(&PanelSource::Bucket("photos".into()))), "photos");
}
