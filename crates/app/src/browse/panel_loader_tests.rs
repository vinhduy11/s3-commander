use super::*;
use crate::browse::browse_api::{DirPage, LocalListing};
use crate::browse::fake_api::{listing, page, rig};
use crate::browse::location_memory::{LOCATION_KEY, PanelKind};
use crate::browse::location_memory::{Memory, PerSide, ServerLocation};
use crate::browse::panel_state::PanelState;
use crate::browse::types::PanelEntry;
use std::sync::Arc;
use tokio::task::yield_now;

const L: Side = Side::Left;
const R: Side = Side::Right;

fn entry() -> PanelEntry {
    PanelEntry::file("a.txt", 1, Some(1))
}
fn file(name: &str) -> PanelEntry {
    PanelEntry::file(name, 1, Some(1))
}
fn bucket(name: &str) -> Option<PanelSource> {
    Some(PanelSource::Bucket(name.into()))
}
fn names(panel: &PanelState) -> Vec<&str> {
    panel.entries.iter().map(|entry| entry.name.as_str()).collect()
}

// ---- panel loading is never left stuck (panel_loader.test.ts)

#[tokio::test]
async fn a_local_listing_survives_set_profile_changing_the_profile_while_in_flight() {
    let rig = rig();
    let pending = rig.api.local.defer();
    let store = rig.store.clone();
    let opening = tokio::spawn(async move { store.open_source(L, Some(PanelSource::Local)).await });
    yield_now().await;
    rig.store.update(|state| state.set_profile(Some("p1"))); // profile_list resolved while the first Local request is in flight
    pending.send(Ok(listing("/home", vec![entry()]))).unwrap();
    opening.await.unwrap();
    let state = rig.store.snapshot();
    assert!(!state.left.loading);
    assert_eq!(state.left.path, "/home");
    assert_eq!(state.left.entries, vec![entry()]);
}

#[tokio::test]
async fn a_local_error_survives_set_profile_while_in_flight() {
    let rig = rig();
    let pending = rig.api.local.defer();
    let store = rig.store.clone();
    let opening = tokio::spawn(async move { store.open_source(L, Some(PanelSource::Local)).await });
    yield_now().await;
    rig.store.update(|state| state.set_profile(Some("p1")));
    pending.send(Err("boom".into())).unwrap();
    opening.await.unwrap();
    let state = rig.store.snapshot();
    assert!(!state.left.loading);
    assert_eq!(state.left.error, "boom");
}

#[tokio::test]
async fn a_bucket_response_dropped_by_a_profile_change_leaves_no_loading() {
    let rig = rig();
    rig.store.update(|state| state.set_profile(Some("p1")));
    let pending = rig.api.bucket.defer();
    let store = rig.store.clone();
    let opening = tokio::spawn(async move { store.open_source(R, bucket("b")).await });
    yield_now().await;
    rig.store.update(|state| state.set_profile(Some("p2")));
    pending.send(Ok(page(vec![entry()], None))).unwrap();
    opening.await.unwrap();
    let state = rig.store.snapshot();
    assert!(!state.right.loading);
    assert!(state.right.entries.is_empty());
}

#[tokio::test]
async fn a_bucket_error_dropped_by_a_profile_change_leaves_no_loading() {
    let rig = rig();
    rig.store.update(|state| state.set_profile(Some("p1")));
    let pending = rig.api.bucket.defer();
    let store = rig.store.clone();
    let opening = tokio::spawn(async move { store.open_source(R, bucket("b")).await });
    yield_now().await;
    rig.store.update(|state| state.set_profile(Some("p2")));
    pending.send(Err("boom".into())).unwrap();
    opening.await.unwrap();
    let state = rig.store.snapshot();
    assert!(!state.right.loading);
    assert_eq!(state.right.error, "");
}

#[tokio::test]
async fn a_bucket_source_without_a_profile_does_not_stay_loading() {
    let rig = rig();
    rig.store.open_source(R, bucket("b")).await;
    assert!(!rig.store.snapshot().right.loading);
    assert!(rig.api.bucket.calls().is_empty());
}

#[tokio::test]
async fn a_superseded_request_keeps_loading_for_the_newer_one_which_then_wins() {
    let rig = rig();
    let first = rig.api.local.defer();
    let second = rig.api.local.defer();
    let store = rig.store.clone();
    let opening = tokio::spawn(async move { store.open_source(L, Some(PanelSource::Local)).await });
    yield_now().await;
    let store = rig.store.clone();
    let next = tokio::spawn(async move { store.open_path(L, "/x", None).await });
    yield_now().await;
    first.send(Ok(listing("/old", vec![]))).unwrap();
    opening.await.unwrap();
    assert!(rig.store.snapshot().left.loading);
    second.send(Ok(listing("/x", vec![entry()]))).unwrap();
    next.await.unwrap();
    let state = rig.store.snapshot();
    assert!(!state.left.loading);
    assert_eq!(state.left.path, "/x");
}

// ---- load all

fn big_page(from: usize, count: usize, next: Option<&str>) -> DirPage {
    page((0..count).map(|idx| file(&format!("f{:06}", from + idx))).collect(), next)
}

async fn start_bucket(rig: &crate::browse::fake_api::Rig) {
    rig.store.update(|state| {
        state.set_profile(Some("p1"));
        state.set_source(L, bucket("alpha"));
    });
    rig.api.bucket.answer(|_| Ok(big_page(0, 1000, Some("t1"))));
    rig.store.open_path(L, "", None).await;
}

#[tokio::test]
async fn load_all_loads_every_remaining_page() {
    let rig = rig();
    start_bucket(&rig).await;
    let mut pages = vec![big_page(2000, 5, None), big_page(1000, 1000, Some("t2"))];
    rig.api.bucket.answer(move |_| Ok(pages.pop().unwrap()));
    rig.store.load_all(L, LOAD_ALL_CAP).await;
    let state = rig.store.snapshot();
    assert_eq!(state.left.entries.len(), 2005);
    assert_eq!(state.left.next_token, None);
    assert_eq!(state.left.error, "");
}

#[tokio::test]
async fn load_all_stops_at_the_cap_with_a_clear_message_and_keeps_the_continuation_token() {
    let rig = rig();
    start_bucket(&rig).await;
    let mut from = 1000;
    rig.api.bucket.answer(move |_| {
        let result = big_page(from, 1000, Some("more"));
        from += 1000;
        Ok(result)
    });
    rig.store.load_all(L, 3000).await;
    let state = rig.store.snapshot();
    assert_eq!(state.left.entries.len(), 3000);
    assert_eq!(state.left.next_token.as_deref(), Some("more"));
    assert!(state.left.error.contains("3000"));
}

#[tokio::test]
async fn load_all_stops_on_an_error() {
    let rig = rig();
    start_bucket(&rig).await;
    rig.api.bucket.answer(|_| Err("boom".into()));
    rig.store.load_all(L, LOAD_ALL_CAP).await;
    let state = rig.store.snapshot();
    assert_eq!(state.left.error, "boom");
    assert_eq!(state.left.entries.len(), 1000);
}

// ---- reload (panel_reload.test.ts)

fn local_panel(rig: &crate::browse::fake_api::Rig) {
    rig.store.update(|state| {
        state.left = PanelState {
            source: Some(PanelSource::Local),
            path: "/home/me/docs".into(),
            entries: vec![file("a"), file("b"), file("c")],
            cursor: 2,
            marked: ["a", "c"].map(String::from).into_iter().collect(),
            anchor: Some("c".into()),
            scroll_top: 120.0,
            ..PanelState::empty()
        };
    });
}

#[tokio::test]
async fn reload_keeps_the_old_rows_while_loading_then_replaces_them_and_keeps_cursor_marks_anchor_and_scroll() {
    let rig = rig();
    local_panel(&rig);
    let pending = rig.api.local.defer();
    let store = rig.store.clone();
    let reloading = tokio::spawn(async move { store.reload_panel(L, false).await });
    yield_now().await;
    let mid = rig.store.snapshot();
    assert!(mid.left.loading);
    assert_eq!(names(&mid.left), ["a", "b", "c"]);
    pending.send(Ok(listing("/home/me/docs", vec![file("new"), file("b"), file("c")]))).unwrap();
    reloading.await.unwrap();
    let state = rig.store.snapshot();
    assert!(!state.left.loading);
    assert_eq!(names(&state.left), ["b", "c", "new"]);
    assert_eq!(state.left.cursor, 1); // the cursor was on "b"; rows are now "..", b, c, new
    assert_eq!(state.left.marked, ["c"].map(String::from).into_iter().collect());
    assert_eq!(state.left.anchor.as_deref(), Some("c"));
    assert_eq!(state.left.scroll_top, 120.0);
}

#[tokio::test]
async fn a_failed_server_reload_keeps_the_old_rows_and_shows_the_error() {
    let rig = rig();
    rig.store.update(|state| {
        state.profile_id = Some("p1".into());
        state.right = PanelState { source: bucket("b"), path: "in/".into(), entries: vec![file("a")], marked: ["a"].map(String::from).into_iter().collect(), ..PanelState::empty() };
    });
    rig.api.bucket.answer(|_| Err("boom".into()));
    rig.store.reload_panel(R, false).await;
    let state = rig.store.snapshot();
    assert_eq!(state.right.error, "boom");
    assert!(!state.right.loading);
    assert_eq!(names(&state.right), ["a"]);
    assert_eq!(state.right.marked.len(), 1);
}

#[tokio::test]
async fn a_vanished_local_folder_falls_back_to_the_nearest_existing_parent_with_a_notice() {
    let rig = rig();
    local_panel(&rig);
    rig.api.local.answer(|path| if path == "/home/me" { Ok(listing(path, vec![file("x")])) } else { Err("no such directory".into()) });
    rig.store.reload_panel(L, false).await;
    assert_eq!(rig.api.local.calls(), ["/home/me/docs", "/home/me"]);
    let state = rig.store.snapshot();
    assert_eq!(state.left.path, "/home/me");
    assert_eq!(names(&state.left), ["x"]);
    assert_eq!(state.left.notice, "Folder no longer exists, showing /home/me");
    assert_eq!(state.left.error, "");
    assert_eq!(state.left.cursor, 0);
}

#[tokio::test]
async fn it_walks_up_several_levels_and_reports_the_error_when_nothing_lists() {
    let rig = rig();
    local_panel(&rig);
    rig.api.local.answer(|path| if path == "/home" { Ok(listing(path, vec![])) } else { Err("gone".into()) });
    rig.store.reload_panel(L, false).await;
    let state = rig.store.snapshot();
    assert_eq!(state.left.path, "/home");
    assert_eq!(state.left.notice, "Folder no longer exists, showing /home");

    local_panel(&rig);
    rig.api.local.answer(|_| Err("denied".into()));
    rig.store.reload_panel(L, false).await;
    let state = rig.store.snapshot();
    assert_eq!(state.left.error, "denied");
    assert_eq!(state.left.path, "/home/me/docs");
    assert_eq!(state.left.entries.len(), 3);
}

#[tokio::test]
async fn a_server_prefix_without_objects_is_an_empty_listing_and_the_path_is_kept() {
    let rig = rig();
    rig.store.update(|state| {
        state.profile_id = Some("p1".into());
        state.right = PanelState { source: bucket("b"), path: "in/".into(), entries: vec![file("a")], ..PanelState::empty() };
    });
    rig.api.bucket.answer(|_| Ok(page(vec![], None)));
    rig.store.reload_panel(R, false).await;
    let state = rig.store.snapshot();
    assert!(state.right.entries.is_empty());
    assert_eq!(state.right.path, "in/");
    assert_eq!((state.right.error.as_str(), state.right.notice.as_str()), ("", ""));
}

#[tokio::test]
async fn a_server_reload_restarts_from_the_first_page_and_keeps_the_sort() {
    use crate::browse::sort::{SortDir, SortKey, SortState};
    let rig = rig();
    let sort = SortState { key: SortKey::Size, dir: SortDir::Desc };
    rig.store.update(|state| {
        state.profile_id = Some("p1".into());
        state.right = PanelState { source: bucket("b"), path: "in/".into(), entries: vec![file("a")], next_token: Some("t1".into()), sort, ..PanelState::empty() };
    });
    rig.api.bucket.answer(|_| Ok(page(vec![file("a"), file("b")], Some("t2"))));
    rig.store.reload_panel(R, false).await;
    assert_eq!(rig.api.bucket.calls(), [("p1".to_string(), "b".to_string(), "in/".to_string(), None)]);
    let state = rig.store.snapshot();
    assert_eq!(state.right.next_token.as_deref(), Some("t2"));
    assert_eq!(state.right.sort, sort);
}

#[tokio::test]
async fn a_reload_drops_the_response_when_the_user_navigated_meanwhile() {
    let rig = rig();
    local_panel(&rig);
    let slow = rig.api.local.defer();
    let store = rig.store.clone();
    let reloading = tokio::spawn(async move { store.reload_panel(L, false).await });
    yield_now().await;
    rig.api.local.answer(|path| Ok(listing(path, vec![file("other")])));
    rig.store.open_path(L, "/elsewhere", None).await;
    slow.send(Ok(listing("/home/me/docs", vec![file("stale")]))).unwrap();
    reloading.await.unwrap();
    let state = rig.store.snapshot();
    assert_eq!(state.left.path, "/elsewhere");
    assert_eq!(names(&state.left), ["other"]);
    assert!(!state.left.loading);
}

#[tokio::test]
async fn a_silent_reload_never_sets_loading_and_swallows_a_plain_failure() {
    let rig = rig();
    local_panel(&rig);
    let pending = rig.api.local.defer();
    let store = rig.store.clone();
    let reloading = tokio::spawn(async move { store.reload_panel(L, true).await });
    yield_now().await;
    assert!(!rig.store.snapshot().left.loading);
    pending.send(Err("denied".into())).unwrap();
    reloading.await.unwrap();
    let state = rig.store.snapshot();
    assert_eq!(state.left.error, "");
    assert_eq!(state.left.entries.len(), 3);
    assert!(!state.left.loading);
}

#[tokio::test]
async fn a_reload_does_nothing_without_a_source() {
    let rig = rig();
    rig.store.reload_panel(L, false).await;
    assert!(rig.api.local.calls().is_empty());
    assert!(!rig.store.snapshot().left.loading);
}

// ---- navigation helpers

#[tokio::test]
async fn enter_dir_go_up_and_open_row_at_navigate_through_the_loader() {
    let rig = rig();
    rig.api.local.answer(|path| Ok(listing(path, vec![PanelEntry::dir("sub"), file("f")])));
    rig.store.open_source(L, Some(PanelSource::Local)).await;
    rig.store.open_path(L, "/a/b", None).await;
    rig.store.open_row_at(L, 1).await; // row 0 is "..", row 1 is "sub"
    assert_eq!(rig.store.snapshot().left.path, "/a/b/sub");
    rig.store.open_row_at(L, 0).await; // ".." goes up and puts the cursor on the folder we left
    let state = rig.store.snapshot();
    assert_eq!(state.left.path, "/a/b");
    assert_eq!(state.left.cursor, 1);
    rig.store.open_row_at(L, 2).await; // a file does nothing
    assert_eq!(rig.store.snapshot().left.path, "/a/b");
    rig.store.go_up(L).await;
    assert_eq!(rig.store.snapshot().left.path, "/a");
}

// ---- restore (last_location.test.ts)

fn remember_json(rig: &crate::browse::fake_api::Rig, change: impl FnOnce(&mut Memory)) {
    rig.store.remember(|mut memory| {
        change(&mut memory);
        memory
    });
}
fn ok_local(path: &str) -> Result<LocalListing, String> {
    Ok(listing(path, vec![PanelEntry::dir("x")]))
}

#[tokio::test]
async fn restore_local_first_run_the_left_panel_opens_the_home_directory_the_right_stays_empty() {
    let rig = rig();
    rig.api.local.answer(|_| ok_local("/Users/me"));
    rig.store.restore_local_panels().await;
    assert_eq!(rig.api.local.calls(), [""]);
    let state = rig.store.snapshot();
    assert_eq!(state.left.source, Some(PanelSource::Local));
    assert_eq!(state.right.source, None);
    assert_eq!(state.active, L);
}

#[tokio::test]
async fn restore_local_opens_the_remembered_folder_of_each_local_side_and_the_active_panel() {
    let rig = rig();
    remember_json(&rig, |memory| {
        memory.active = R;
        memory.kinds.left = Some(PanelKind::Local);
        memory.kinds.right = Some(PanelKind::Local);
        memory.local.left = Some("/a".into());
        memory.local.right = Some("/b".into());
    });
    rig.api.local.answer(|path| ok_local(path));
    rig.store.restore_local_panels().await;
    let state = rig.store.snapshot();
    assert_eq!((state.left.path.as_str(), state.right.path.as_str()), ("/a", "/b"));
    assert_eq!(state.active, R);
}

#[tokio::test]
async fn restore_local_a_vanished_folder_falls_back_to_its_nearest_existing_parent_with_the_notice() {
    let rig = rig();
    remember_json(&rig, |memory| {
        memory.kinds.left = Some(PanelKind::Local);
        memory.local.left = Some("/a/gone/deeper".into());
    });
    rig.api.local.answer(|path| if path == "/a" { ok_local("/a") } else { Err("not found".into()) });
    rig.store.restore_local_panels().await;
    let state = rig.store.snapshot();
    assert_eq!(state.left.path, "/a");
    assert!(state.left.notice.contains("/a"));
    assert_eq!(state.left.error, "");
}

#[tokio::test]
async fn restore_local_when_nothing_lists_it_falls_back_to_the_home_directory() {
    let rig = rig();
    remember_json(&rig, |memory| {
        memory.kinds.left = Some(PanelKind::Local);
        memory.local.left = Some("/gone".into());
    });
    rig.api.local.answer(|path| if path.is_empty() { ok_local("/Users/me") } else { Err("not found".into()) });
    rig.store.restore_local_panels().await;
    assert_eq!(rig.store.snapshot().left.path, "/Users/me");
}

#[tokio::test]
async fn restore_local_a_left_panel_remembered_as_server_does_not_open_local() {
    let rig = rig();
    remember_json(&rig, |memory| memory.kinds.left = Some(PanelKind::Server));
    rig.store.restore_local_panels().await;
    assert!(rig.api.local.calls().is_empty());
    assert_eq!(rig.store.snapshot().left.source, None);
}

#[tokio::test]
async fn restore_local_does_not_touch_a_panel_that_already_has_state() {
    let rig = rig();
    remember_json(&rig, |memory| {
        memory.kinds.left = Some(PanelKind::Local);
        memory.local.left = Some("/a".into());
    });
    rig.store.update(|state| state.left = PanelState { source: Some(PanelSource::Local), path: "/kept".into(), ..PanelState::empty() });
    rig.store.restore_local_panels().await;
    assert!(rig.api.local.calls().is_empty());
    assert_eq!(rig.store.snapshot().left.path, "/kept");
}

#[tokio::test]
async fn restore_local_garbage_in_storage_behaves_as_a_first_run() {
    let rig = crate::browse::fake_api::rig_with(|prefs| prefs.put(LOCATION_KEY, "{{{"));
    rig.api.local.answer(|_| ok_local("/Users/me"));
    rig.store.restore_local_panels().await;
    assert_eq!(rig.api.local.calls(), [""]);
}

fn names3() -> Vec<String> {
    vec!["alpha".into(), "beta".into()]
}
fn bucket_ok(rig: &crate::browse::fake_api::Rig) {
    rig.api.bucket.answer(|_| Ok(page(vec![PanelEntry::dir("x")], None)));
}
fn with_profile(rig: &crate::browse::fake_api::Rig) {
    rig.store.update(|state| {
        state.profile_id = Some("p1".into());
        state.buckets = names3();
    });
}
fn server_at(memory: &mut Memory, profile: &str, side: Side, bucket: &str, prefix: &str) {
    let location = ServerLocation { bucket: bucket.into(), prefix: prefix.into() };
    match memory.servers.iter_mut().find(|(id, _)| id == profile) {
        Some((_, sides)) => sides.set(side, location),
        None => {
            let mut sides = PerSide::default();
            sides.set(side, location);
            memory.servers.push((profile.into(), sides));
        }
    }
}

#[tokio::test]
async fn restore_server_first_run_the_right_panel_opens_the_first_bucket_root_the_left_stays() {
    let rig = rig();
    with_profile(&rig);
    bucket_ok(&rig);
    rig.store.restore_server_panels("p1", &names3()).await;
    assert_eq!(rig.api.bucket.calls(), [("p1".to_string(), "alpha".to_string(), String::new(), None)]);
    let state = rig.store.snapshot();
    assert_eq!(state.right.source, bucket("alpha"));
    assert_eq!(state.left.source, None);
}

#[tokio::test]
async fn restore_server_restores_the_remembered_bucket_and_prefix_of_this_profile() {
    let rig = rig();
    with_profile(&rig);
    bucket_ok(&rig);
    remember_json(&rig, |memory| {
        memory.kinds.right = Some(PanelKind::Server);
        server_at(memory, "p1", R, "beta", "a/b/");
        server_at(memory, "p2", R, "alpha", "zzz/");
    });
    rig.store.restore_server_panels("p1", &names3()).await;
    assert_eq!(rig.api.bucket.calls(), [("p1".to_string(), "beta".to_string(), "a/b/".to_string(), None)]);
    assert_eq!(rig.store.snapshot().right.path, "a/b/");
}

#[tokio::test]
async fn restore_server_a_profile_switch_restores_the_other_profiles_location() {
    let rig = rig();
    with_profile(&rig);
    bucket_ok(&rig);
    remember_json(&rig, |memory| {
        memory.kinds.right = Some(PanelKind::Server);
        server_at(memory, "p1", R, "beta", "one/");
        server_at(memory, "p2", R, "alpha", "two/");
    });
    rig.store.restore_server_panels("p1", &names3()).await;
    rig.store.update(|state| state.set_profile(Some("p2")));
    rig.store.restore_server_panels("p2", &names3()).await;
    let state = rig.store.snapshot();
    assert_eq!(state.right.source, bucket("alpha"));
    assert_eq!(state.right.path, "two/");
}

#[tokio::test]
async fn restore_server_a_remembered_bucket_that_no_longer_exists_falls_back_to_the_first_bucket_root() {
    let rig = rig();
    with_profile(&rig);
    bucket_ok(&rig);
    remember_json(&rig, |memory| {
        memory.kinds.right = Some(PanelKind::Server);
        server_at(memory, "p1", R, "gone", "x/");
    });
    rig.store.restore_server_panels("p1", &names3()).await;
    assert_eq!(rig.api.bucket.calls(), [("p1".to_string(), "alpha".to_string(), String::new(), None)]);
}

#[tokio::test]
async fn restore_server_a_prefix_that_cannot_be_listed_falls_back_to_the_bucket_root() {
    let rig = rig();
    with_profile(&rig);
    remember_json(&rig, |memory| {
        memory.kinds.right = Some(PanelKind::Server);
        server_at(memory, "p1", R, "beta", "bad/");
    });
    rig.api.bucket.answer(|(_, _, prefix, _)| if prefix == "bad/" { Err("denied".into()) } else { Ok(page(vec![PanelEntry::dir("x")], None)) });
    rig.store.restore_server_panels("p1", &names3()).await;
    let state = rig.store.snapshot();
    assert_eq!(state.right.source, bucket("beta"));
    assert_eq!(state.right.path, "");
    assert_eq!(state.right.error, "");
}

#[tokio::test]
async fn restore_server_a_left_panel_remembered_as_server_with_a_missing_bucket_opens_local_home() {
    let rig = rig();
    with_profile(&rig);
    bucket_ok(&rig);
    remember_json(&rig, |memory| {
        memory.kinds.left = Some(PanelKind::Server);
        server_at(memory, "p1", L, "gone", "");
    });
    rig.api.local.answer(|_| ok_local("/Users/me"));
    rig.store.restore_server_panels("p1", &names3()).await;
    assert_eq!(rig.store.snapshot().left.source, Some(PanelSource::Local));
}

#[tokio::test]
async fn restore_server_does_not_replace_a_panel_that_already_has_a_source() {
    let rig = rig();
    with_profile(&rig);
    remember_json(&rig, |memory| {
        memory.kinds.right = Some(PanelKind::Server);
        server_at(memory, "p1", R, "beta", "x/");
    });
    rig.store.update(|state| state.right = PanelState { source: bucket("alpha"), path: "kept/".into(), ..PanelState::empty() });
    rig.store.restore_server_panels("p1", &names3()).await;
    assert!(rig.api.bucket.calls().is_empty());
    assert_eq!(rig.store.snapshot().right.path, "kept/");
}

#[tokio::test]
async fn restore_server_a_profile_that_was_switched_away_leaves_no_state_of_the_old_one() {
    let rig = rig();
    with_profile(&rig);
    remember_json(&rig, |memory| {
        memory.kinds.right = Some(PanelKind::Server);
        server_at(memory, "p1", R, "beta", "x/");
    });
    let pending = rig.api.bucket.defer();
    let store = rig.store.clone();
    let names = names3();
    let restoring = tokio::spawn(async move { store.restore_server_panels("p1", &names).await });
    yield_now().await;
    rig.store.update(|state| state.set_profile(Some("p2")));
    pending.send(Ok(page(vec![file("late")], None))).unwrap();
    restoring.await.unwrap();
    let state = rig.store.snapshot();
    assert_eq!(state.right.source, None);
    assert!(state.right.entries.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_load_more_calls_start_one_request() {
    let rig = rig();
    start_bucket(&rig).await;
    rig.api.bucket.answer(|_| Ok(big_page(1000, 10, None)));
    let before = rig.api.bucket.calls().len();
    let gate = Arc::new(tokio::sync::Barrier::new(16));
    let tasks: Vec<_> = (0..16)
        .map(|_| {
            let (store, gate) = (rig.store.clone(), gate.clone());
            tokio::spawn(async move {
                gate.wait().await;
                store.load_more(L).await;
            })
        })
        .collect();
    for task in tasks {
        task.await.unwrap();
    }
    assert_eq!(rig.api.bucket.calls().len() - before, 1);
}
