use super::*;
use crate::browse::location_memory::{LOCATION_KEY, PanelKind, PerSide, parse_memory};
use crate::browse::panel_state::PanelState;
use crate::browse::prefs_store::{MemoryPrefsStore, PrefsStore};
use crate::browse::types::PanelSource;
use std::sync::Arc;

const L: Side = Side::Left;
const R: Side = Side::Right;

fn listed(source: Option<PanelSource>, path: &str) -> PanelState {
    PanelState { source, path: path.into(), ..PanelState::empty() }
}
fn bucket(name: &str) -> Option<PanelSource> {
    Some(PanelSource::Bucket(name.into()))
}
fn loc(bucket: &str, prefix: &str) -> ServerLocation {
    ServerLocation { bucket: bucket.into(), prefix: prefix.into() }
}

#[test]
fn records_a_listed_local_panel_and_a_listed_server_panel_under_the_profile() {
    let mut state = BrowseState::new();
    state.profile_id = Some("p1".into());
    state.active = R;
    state.left = listed(Some(PanelSource::Local), "/a");
    state.right = listed(bucket("alpha"), "x/");
    let next = snapshot_locations(&state, &Memory::empty());
    assert_eq!(next.active, R);
    assert_eq!((next.kinds.left, next.kinds.right), (Some(PanelKind::Local), Some(PanelKind::Server)));
    assert_eq!(next.local.left.as_deref(), Some("/a"));
    assert_eq!(next.servers, vec![("p1".to_string(), PerSide { left: None, right: Some(loc("alpha", "x/")) })]);
}

fn remembered_old() -> Memory {
    let mut memory = Memory::empty();
    memory.local.left = Some("/old".into());
    memory.kinds.left = Some(PanelKind::Local);
    memory
}

#[test]
fn keeps_the_previous_value_for_a_panel_that_is_loading_empty_or_has_no_source() {
    let mut state = BrowseState::new();
    state.left = PanelState { loading: true, ..listed(Some(PanelSource::Local), "/new") };
    assert_eq!(snapshot_locations(&state, &remembered_old()).local.left.as_deref(), Some("/old"));
    state.left = listed(Some(PanelSource::Local), "");
    assert_eq!(snapshot_locations(&state, &remembered_old()).local.left.as_deref(), Some("/old"));
    state.left = listed(None, "");
    assert_eq!(snapshot_locations(&state, &remembered_old()).local.left.as_deref(), Some("/old"));
}

#[test]
fn does_not_record_a_server_location_without_a_profile() {
    let mut state = BrowseState::new();
    state.right = listed(bucket("alpha"), "x/");
    assert!(snapshot_locations(&state, &Memory::empty()).servers.is_empty());
}

#[test]
fn another_profiles_location_is_left_untouched() {
    let mut before = Memory::empty();
    before.servers.push(("p2".into(), PerSide { left: Some(loc("b", "")), right: None }));
    let mut state = BrowseState::new();
    state.profile_id = Some("p1".into());
    state.right = listed(bucket("alpha"), "");
    let next = snapshot_locations(&state, &before);
    assert_eq!(next.server_of("p2"), Some(&PerSide { left: Some(loc("b", "")), right: None }));
    assert_eq!(next.server_of("p1"), Some(&PerSide { left: None, right: Some(loc("alpha", "")) }));
}

#[test]
fn the_oldest_profiles_are_dropped_at_the_cap_and_the_current_one_is_re_inserted_last() {
    let mut before = Memory::empty();
    for idx in 0..MAX_PROFILES {
        before.servers.push((format!("p{idx}"), PerSide { left: Some(loc("b", "")), right: None }));
    }
    let mut state = BrowseState::new();
    state.profile_id = Some("new".into());
    state.right = listed(bucket("alpha"), "");
    let next = snapshot_locations(&state, &before);
    assert_eq!(next.servers.len(), MAX_PROFILES);
    assert_eq!(next.servers.last().unwrap().0, "new");
    assert!(next.server_of("p0").is_none());
}

fn saver() -> (Arc<MemoryPrefsStore>, LocationSaver, BrowseState) {
    let store = Arc::new(MemoryPrefsStore::default());
    let state = BrowseState::new();
    let saver = LocationSaver::new(LocationMemory::new(store.clone()), &state);
    (store, saver, state)
}
fn stored(store: &MemoryPrefsStore) -> Memory {
    parse_memory(store.read(LOCATION_KEY).as_deref())
}
fn go(state: &mut BrowseState, path: &str) {
    state.left = listed(Some(PanelSource::Local), path);
}

#[test]
fn saves_after_navigation_debounced_and_stops_on_stop() {
    let (store, mut saver, mut state) = saver();
    go(&mut state, "/a");
    saver.observe(&state, 0);
    go(&mut state, "/b");
    saver.observe(&state, 100);
    assert_eq!(store.read(LOCATION_KEY), None);
    assert!(!saver.poll(&state, 100 + SAVE_DELAY_MS - 1));
    assert!(saver.poll(&state, 100 + SAVE_DELAY_MS));
    assert_eq!(stored(&store).local.left.as_deref(), Some("/b"));
    saver.stop(&state);
    go(&mut state, "/c");
    saver.observe(&state, 1000);
    assert!(!saver.poll(&state, 5000));
    assert_eq!(stored(&store).local.left.as_deref(), Some("/b"));
}

#[test]
fn stop_flushes_a_pending_save() {
    let (store, mut saver, mut state) = saver();
    go(&mut state, "/z");
    saver.observe(&state, 0);
    saver.stop(&state);
    assert_eq!(stored(&store).local.left.as_deref(), Some("/z"));
}

#[test]
fn saves_the_active_panel() {
    let (store, mut saver, mut state) = saver();
    state.active = R;
    go(&mut state, "/a");
    saver.observe(&state, 0);
    assert!(saver.poll(&state, SAVE_DELAY_MS));
    assert_eq!(stored(&store).active, R);
}

#[test]
fn writes_nothing_for_a_locked_store_with_no_profile_and_no_panels() {
    let (store, mut saver, mut state) = saver();
    state.profile_id = None;
    saver.observe(&state, 0);
    assert!(!saver.poll(&state, SAVE_DELAY_MS * 2));
    assert_eq!(store.write_count(), 0);
    assert!(stored(&store).servers.is_empty());
}

fn memory_with(change: impl FnOnce(&mut Memory)) -> Memory {
    let mut memory = Memory::empty();
    change(&mut memory);
    memory
}

#[test]
fn local_restore_first_run_opens_home_on_the_left_and_leaves_the_right_empty() {
    let plan = plan_local_restore(&Memory::empty(), &BrowseState::new());
    assert_eq!(plan.active, L);
    assert_eq!(plan.panels, vec![(L, String::new())]);
}

#[test]
fn local_restore_opens_the_remembered_folder_of_each_local_side_and_the_active_panel() {
    let memory = memory_with(|memory| {
        memory.active = R;
        memory.kinds.left = Some(PanelKind::Local);
        memory.kinds.right = Some(PanelKind::Local);
        memory.local.left = Some("/a".into());
        memory.local.right = Some("/b".into());
    });
    let plan = plan_local_restore(&memory, &BrowseState::new());
    assert_eq!(plan.active, R);
    assert_eq!(plan.panels, vec![(L, "/a".to_string()), (R, "/b".to_string())]);
}

#[test]
fn local_restore_skips_a_left_panel_remembered_as_server_and_one_that_already_has_state() {
    let server_left = memory_with(|memory| memory.kinds.left = Some(PanelKind::Server));
    assert!(plan_local_restore(&server_left, &BrowseState::new()).panels.is_empty());
    let local_left = memory_with(|memory| {
        memory.kinds.left = Some(PanelKind::Local);
        memory.local.left = Some("/a".into());
    });
    let mut state = BrowseState::new();
    state.left = listed(Some(PanelSource::Local), "/kept");
    assert!(plan_local_restore(&local_left, &state).panels.is_empty());
}

fn names() -> Vec<String> {
    vec!["alpha".into(), "beta".into()]
}
fn server_memory(kind: PanelKind, side: Side, bucket: &str, prefix: &str) -> Memory {
    memory_with(|memory| {
        let mut sides = PerSide::default();
        sides.set(side, loc(bucket, prefix));
        memory.servers.push(("p1".into(), sides));
        if side == L { memory.kinds.left = Some(kind) } else { memory.kinds.right = Some(kind) }
    })
}

#[test]
fn server_restore_first_run_opens_the_first_bucket_root_on_the_right_and_leaves_the_left() {
    let plan = plan_server_restore(&Memory::empty(), "p1", &names(), &BrowseState::new());
    assert_eq!(plan, vec![(R, PanelSource::Bucket("alpha".into()), String::new())]);
}

#[test]
fn server_restore_uses_the_remembered_bucket_and_prefix_of_this_profile_only() {
    let mut memory = server_memory(PanelKind::Server, R, "beta", "a/b/");
    memory.servers.push(("p2".into(), PerSide { left: None, right: Some(loc("alpha", "zzz/")) }));
    assert_eq!(plan_server_restore(&memory, "p1", &names(), &BrowseState::new()), vec![(R, PanelSource::Bucket("beta".into()), "a/b/".to_string())]);
    assert_eq!(plan_server_restore(&memory, "p2", &names(), &BrowseState::new()), vec![(R, PanelSource::Bucket("alpha".into()), "zzz/".to_string())]);
}

#[test]
fn server_restore_replaces_a_remembered_bucket_that_is_gone_by_the_first_bucket_root() {
    let memory = server_memory(PanelKind::Server, R, "gone", "x/");
    assert_eq!(plan_server_restore(&memory, "p1", &names(), &BrowseState::new()), vec![(R, PanelSource::Bucket("alpha".into()), String::new())]);
}

#[test]
fn server_restore_opens_local_home_on_a_left_panel_remembered_as_server_with_a_missing_bucket() {
    let memory = server_memory(PanelKind::Server, L, "gone", "");
    let plan = plan_server_restore(&memory, "p1", &names(), &BrowseState::new());
    assert!(plan.contains(&(L, PanelSource::Local, String::new())));
}

#[test]
fn server_restore_does_not_replace_a_panel_that_already_has_a_source_and_skips_a_right_panel_remembered_as_local() {
    let memory = server_memory(PanelKind::Server, R, "beta", "x/");
    let mut state = BrowseState::new();
    state.right = listed(bucket("alpha"), "kept/");
    assert!(plan_server_restore(&memory, "p1", &names(), &state).is_empty());
    let local_right = memory_with(|memory| memory.kinds.right = Some(PanelKind::Local));
    assert!(plan_server_restore(&local_right, "p1", &names(), &BrowseState::new()).is_empty());
}
