use super::*;
use crate::browse::fake_api::{Rig, listing, page, rig};
use crate::browse::location_memory::RECENT_CAP;
use crate::browse::panel_state::PanelState;
use crate::browse::types::PanelEntry;

const L: Side = Side::Left;
const R: Side = Side::Right;

fn dir(name: &str) -> PanelEntry {
    PanelEntry::dir(name)
}
fn bucket(name: &str) -> Option<PanelSource> {
    Some(PanelSource::Bucket(name.into()))
}
fn names(panel: &PanelState) -> Vec<&str> {
    panel.entries.iter().map(|entry| entry.name.as_str()).collect()
}

fn setup() -> Rig {
    let rig = rig();
    rig.store.update(|state| {
        state.profile_id = Some("p1".into());
        state.buckets = vec!["alpha".into(), "beta".into()];
        state.left = PanelState {
            source: Some(PanelSource::Local),
            path: "/Users/me/docs".into(),
            entries: vec![dir("old")],
            cursor: 1,
            marked: ["old".to_string()].into_iter().collect(),
            anchor: Some("old".into()),
            ..PanelState::empty()
        };
        state.right = PanelState { source: bucket("alpha"), path: "in/".into(), entries: vec![dir("old")], ..PanelState::empty() };
    });
    rig
}
fn local_ok(rig: &Rig, path: &'static str) {
    rig.api.local.answer(move |_| Ok(listing(path, vec![dir("a")])));
}
fn empty_page(rig: &Rig) {
    rig.api.bucket.answer(|_| Ok(page(vec![], None)));
}

#[tokio::test]
async fn local_lists_the_parsed_absolute_path_through_the_loader_and_resets_marks_and_anchor() {
    let rig = setup();
    local_ok(&rig, "/Users/me/x");
    assert_eq!(rig.store.go_to_location(L, "/Users/me/x/").await, "");
    assert_eq!(rig.api.local.calls(), ["/Users/me/x"]);
    let state = rig.store.snapshot();
    assert_eq!(state.left.path, "/Users/me/x");
    assert!(state.left.marked.is_empty());
    assert_eq!(state.left.anchor, None);
    assert_eq!(state.left.error, "");
}

#[tokio::test]
async fn local_expands_tilde_with_the_home_directory_from_the_backend() {
    let rig = setup();
    local_ok(&rig, "/Users/me/x");
    rig.store.go_to_location(L, "~/x").await;
    assert_eq!(rig.api.local.calls(), ["/Users/me/x"]);
}

#[tokio::test]
async fn local_a_relative_path_is_resolved_against_the_current_folder() {
    let rig = setup();
    local_ok(&rig, "/Users/me/sub");
    rig.store.go_to_location(L, "../sub").await;
    assert_eq!(rig.api.local.calls(), ["/Users/me/sub"]);
}

#[tokio::test]
async fn local_a_folder_that_cannot_be_listed_keeps_the_old_location_and_rows_returns_the_error_leaves_the_footer_clean() {
    let rig = setup();
    rig.api.local.answer(|_| Err("not found: /nope".into()));
    assert_eq!(rig.store.go_to_location(L, "/nope").await, "not found: /nope");
    let state = rig.store.snapshot();
    assert_eq!(state.left.path, "/Users/me/docs");
    assert_eq!(names(&state.left), ["old"]);
    assert_eq!(state.left.error, "");
    assert!(!state.left.loading);
    assert!(rig.store.recents_for(L).is_empty());
}

#[tokio::test]
async fn local_a_parse_error_is_returned_without_any_listing() {
    let rig = setup();
    assert!(rig.store.go_to_location(L, "   ").await.to_lowercase().contains("type a path"));
    assert!(rig.api.local.calls().is_empty());
}

#[tokio::test]
async fn local_records_the_resolved_path_as_a_recent_location() {
    let rig = setup();
    local_ok(&rig, "/real/target");
    rig.store.go_to_location(L, "/link").await;
    assert_eq!(rig.store.recents_for(L), ["/real/target"]);
}

#[tokio::test]
async fn server_a_prefix_in_the_current_bucket_lists_with_the_right_arguments() {
    let rig = setup();
    empty_page(&rig);
    assert_eq!(rig.store.go_to_location(R, "/a/b").await, "");
    assert_eq!(rig.api.bucket.calls(), [("p1".to_string(), "alpha".to_string(), "a/b/".to_string(), None)]);
    assert_eq!(rig.store.snapshot().right.path, "a/b/");
}

#[tokio::test]
async fn server_an_empty_prefix_is_just_an_empty_listing_not_an_error() {
    let rig = setup();
    empty_page(&rig);
    assert_eq!(rig.store.go_to_location(R, "nothing-here/").await, "");
    assert!(rig.store.snapshot().right.entries.is_empty());
}

#[tokio::test]
async fn server_s3_other_bucket_switches_the_bucket_of_the_panel() {
    let rig = setup();
    empty_page(&rig);
    rig.store.go_to_location(R, "s3://beta/p").await;
    assert_eq!(rig.api.bucket.calls(), [("p1".to_string(), "beta".to_string(), "p/".to_string(), None)]);
    let state = rig.store.snapshot();
    assert_eq!(state.right.source, bucket("beta"));
    assert_eq!(state.right.path, "p/");
    assert_eq!(rig.store.recents_for(R), ["s3://beta/p/"]);
}

#[tokio::test]
async fn server_a_failed_bucket_switch_restores_the_previous_source_path_and_rows() {
    let rig = setup();
    rig.api.bucket.answer(|_| Err("access denied: beta".into()));
    assert_eq!(rig.store.go_to_location(R, "s3://beta/p").await, "access denied: beta");
    let state = rig.store.snapshot();
    assert_eq!(state.right.source, bucket("alpha"));
    assert_eq!(state.right.path, "in/");
    assert_eq!(names(&state.right), ["old"]);
    assert_eq!(state.right.error, "");
}

#[tokio::test]
async fn server_a_bucket_missing_from_the_list_is_an_inline_error_and_nothing_is_listed() {
    let rig = setup();
    assert!(rig.store.go_to_location(R, "s3://gamma").await.contains("gamma"));
    assert!(rig.api.bucket.calls().is_empty());
}

#[tokio::test]
async fn switch_s3_typed_in_the_local_panel_switches_it_to_the_server_with_a_notice() {
    let rig = setup();
    empty_page(&rig);
    assert_eq!(rig.store.go_to_location(L, "s3://alpha/z").await, "");
    let state = rig.store.snapshot();
    assert_eq!(state.left.source, bucket("alpha"));
    assert_eq!(state.left.path, "z/");
    assert!(state.left.notice.to_lowercase().contains("server"));
}

#[tokio::test]
async fn switch_tilde_typed_in_a_server_panel_switches_it_to_local_with_a_notice() {
    let rig = setup();
    local_ok(&rig, "/Users/me");
    assert_eq!(rig.store.go_to_location(R, "~").await, "");
    let state = rig.store.snapshot();
    assert_eq!(state.right.source, Some(PanelSource::Local));
    assert_eq!(state.right.path, "/Users/me");
    assert!(state.right.notice.to_lowercase().contains("local"));
}

#[tokio::test]
async fn switch_s3_with_no_active_profile_is_an_inline_error_and_the_local_panel_stays() {
    let rig = setup();
    rig.store.update(|state| {
        state.profile_id = None;
        state.buckets = vec![];
    });
    assert!(rig.store.go_to_location(L, "s3://alpha").await.to_lowercase().contains("profile"));
    assert_eq!(rig.store.snapshot().left.source, Some(PanelSource::Local));
}

#[tokio::test]
async fn switch_a_failed_switch_to_local_puts_the_server_panel_back() {
    let rig = setup();
    rig.api.local.answer(|_| Err("not found: /Users/me/zz".into()));
    assert!(rig.store.go_to_location(R, "~/zz").await.contains("not found"));
    let state = rig.store.snapshot();
    assert_eq!(state.right.source, bucket("alpha"));
    assert_eq!(state.right.path, "in/");
}

#[tokio::test]
async fn an_unknown_home_directory_reports_it_and_is_retried_next_time() {
    let rig = setup();
    rig.api.home.answer(|_| Err("the home directory is not known".into()));
    assert!(rig.store.go_to_location(L, "~/x").await.to_lowercase().contains("home directory"));
    rig.api.home.answer(|_| Ok("/Users/me".into()));
    local_ok(&rig, "/Users/me/x");
    assert_eq!(rig.store.go_to_location(L, "~/x").await, "");
    assert_eq!(rig.api.home.calls().len(), 2);
    rig.store.go_to_location(L, "~/x").await;
    assert_eq!(rig.api.home.calls().len(), 2, "a known home is asked once");
}

#[tokio::test]
async fn recents_are_newest_first_and_capped_at_20() {
    let rig = setup();
    rig.api.local.answer(|path| Ok(listing(path, vec![])));
    for idx in 0..25 {
        rig.store.go_to_location(L, &format!("/p{idx}")).await;
    }
    let recents = rig.store.recents_for(L);
    assert_eq!(recents.len(), RECENT_CAP);
    assert_eq!(recents[0], "/p24");
    assert_eq!(recents[RECENT_CAP - 1], "/p5");
}

#[tokio::test]
async fn recents_are_shared_by_both_panels_of_the_same_kind() {
    let rig = setup();
    rig.api.local.answer(|path| Ok(listing(path, vec![])));
    rig.store.go_to_location(L, "/one").await;
    rig.store.go_to_location(R, "~/two").await; // the right panel is a server panel: this switches it to Local
    assert_eq!(rig.store.recents_for(L), ["/Users/me/two", "/one"]);
    assert_eq!(rig.store.recents_for(R), rig.store.recents_for(L));
}

#[tokio::test]
async fn a_server_panel_has_its_own_recents_list() {
    let rig = setup();
    rig.api.local.answer(|_| Ok(listing("/l", vec![])));
    empty_page(&rig);
    rig.store.go_to_location(L, "/l").await;
    rig.store.go_to_location(R, "/s").await;
    assert_eq!(rig.store.recents_for(L), ["/l"]);
    assert_eq!(rig.store.recents_for(R), ["s3://alpha/s/"]);
}

#[tokio::test]
async fn a_repeated_visit_moves_to_the_top_without_a_duplicate() {
    let rig = setup();
    rig.api.local.answer(|path| Ok(listing(path, vec![])));
    for path in ["/a", "/b", "/a"] {
        rig.store.go_to_location(L, path).await;
    }
    assert_eq!(rig.store.recents_for(L), ["/a", "/b"]);
}
