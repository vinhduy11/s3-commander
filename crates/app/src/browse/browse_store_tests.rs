use super::*;
use crate::browse::prefs_store::PrefsStore;
use crate::browse::fake_api::{listing, rig, rig_with};
use crate::browse::location_memory::{LOCATION_KEY, SAVE_DELAY_MS, parse_memory};
use crate::browse::panel_split::SPLIT_KEY;
use crate::browse::browse_state::{Listing, ListingOptions};
use crate::browse::types::{PanelEntry, PanelSource};
use std::sync::atomic::{AtomicUsize, Ordering};

const L: Side = Side::Left;

#[test]
fn clones_share_one_state() {
    let rig = rig();
    let other = rig.store.clone();
    other.update(|state| state.set_active(Side::Right));
    assert_eq!(rig.store.read(|state| state.active), Side::Right);
}

#[test]
fn every_update_bumps_the_version_and_calls_the_listener_outside_the_lock() {
    let rig = rig();
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    let store = rig.store.clone();
    rig.store.set_listener(Arc::new(move || {
        seen.fetch_add(1, Ordering::SeqCst);
        store.read(|state| state.active); // would deadlock if the listener ran under the lock
    }));
    let before = rig.store.version();
    rig.store.update(|state| state.set_active(Side::Right));
    rig.store.update(|state| state.set_active(Side::Left));
    assert_eq!(rig.store.version(), before + 2);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[test]
fn a_profile_switch_resets_the_server_side_and_lock_keeps_local() {
    let rig = rig();
    rig.store.update(|state| {
        state.set_profile(Some("p1"));
        state.set_buckets(vec!["alpha".into()]);
        state.set_source(L, Some(PanelSource::Local));
        state.set_listing(L, Listing { path: "/home".into(), entries: vec![PanelEntry::file("keep.txt", 1, None)], next_token: None }, ListingOptions::default());
        state.set_source(Side::Right, Some(PanelSource::Bucket("alpha".into())));
    });
    rig.store.lock();
    let state = rig.store.snapshot();
    assert_eq!(state.profile_id, None);
    assert_eq!(state.right.source, None);
    assert!(state.buckets.is_empty());
    assert_eq!(state.left.path, "/home");
}

#[test]
fn choose_default_profile_keeps_a_listed_profile_else_takes_the_first_else_none() {
    let rig = rig();
    let ids = ["p1".to_string(), "p2".to_string()];
    rig.store.choose_default_profile(&ids);
    assert_eq!(rig.store.read(|state| state.profile_id.clone()).as_deref(), Some("p1"));
    rig.store.update(|state| state.set_profile(Some("p2")));
    rig.store.choose_default_profile(&ids);
    assert_eq!(rig.store.read(|state| state.profile_id.clone()).as_deref(), Some("p2"));
    rig.store.choose_default_profile(&["p9".to_string()]);
    assert_eq!(rig.store.read(|state| state.profile_id.clone()).as_deref(), Some("p9"));
    rig.store.choose_default_profile(&[]);
    assert_eq!(rig.store.read(|state| state.profile_id.clone()), None);
}

#[test]
fn the_layout_persists_through_the_prefs_store_and_a_new_store_reads_it_back() {
    let rig = rig();
    assert_eq!(rig.store.set_split_ratio(0.35), 0.35);
    rig.store.set_column_width(L, ColumnKey::Size, 120.0);
    rig.store.reset_column_width(Side::Right, ColumnKey::Date);
    assert!(rig.prefs.read(SPLIT_KEY).is_some());
    let again = BrowseStore::with_clock(Arc::new(rig.api.clone()), rig.prefs.clone(), rig.clock.clone());
    assert_eq!(again.read(|state| state.split_ratio), 0.35);
    assert_eq!(again.read(|state| state.column_widths.left.size), 120.0);
}

#[test]
fn a_blocked_prefs_store_keeps_the_layout_in_memory() {
    let rig = rig_with(|prefs| prefs.set_unavailable(true));
    assert_eq!(rig.store.set_split_ratio(0.3), 0.3);
    assert_eq!(rig.store.read(|state| state.split_ratio), 0.3);
}

#[tokio::test]
async fn navigation_is_saved_a_moment_later_by_tick_and_flushed_by_shutdown() {
    let rig = rig();
    rig.api.local.answer(|path| Ok(listing(path, vec![])));
    rig.clock.set(1000);
    rig.store.open_source(L, Some(PanelSource::Local)).await;
    rig.store.open_path(L, "/a", None).await;
    rig.store.tick();
    assert_eq!(rig.prefs.read(LOCATION_KEY), None, "not before the delay");
    rig.clock.set(1000 + SAVE_DELAY_MS);
    rig.store.tick();
    assert_eq!(parse_memory(rig.prefs.read(LOCATION_KEY).as_deref()).local.left.as_deref(), Some("/a"));
    rig.store.open_path(L, "/b", None).await;
    rig.store.shutdown();
    assert_eq!(parse_memory(rig.prefs.read(LOCATION_KEY).as_deref()).local.left.as_deref(), Some("/b"));
}

#[tokio::test]
async fn load_profile_buckets_stores_the_names_and_restores_the_server_panels_unless_the_profile_changed() {
    let rig = rig();
    rig.api.buckets.answer(|_| Ok(vec!["alpha".into(), "beta".into()]));
    rig.api.bucket.answer(|_| Ok(crate::browse::fake_api::page(vec![], None)));
    rig.store.update(|state| state.set_profile(Some("p1")));
    assert_eq!(rig.store.load_profile_buckets("p1").await, Ok(()));
    assert_eq!(rig.store.read(|state| state.buckets.clone()), ["alpha", "beta"]);
    assert_eq!(rig.store.read(|state| state.right.source.clone()), Some(PanelSource::Bucket("alpha".into())));

    let pending = rig.api.buckets.defer();
    let store = rig.store.clone();
    let loading = tokio::spawn(async move { store.load_profile_buckets("p1").await });
    tokio::task::yield_now().await;
    rig.store.update(|state| state.set_profile(Some("p2")));
    pending.send(Ok(vec!["zzz".into()])).unwrap();
    assert_eq!(loading.await.unwrap(), Ok(()));
    assert!(rig.store.read(|state| state.buckets.is_empty()), "a stale bucket list is dropped");

    rig.api.buckets.answer(|_| Err("denied".into()));
    assert_eq!(rig.store.load_profile_buckets("p2").await, Err("denied".to_string()));
}

/// Remembers whether the store's lock was held while a preference was written.
struct LockProbe {
    inner: crate::browse::prefs_store::MemoryPrefsStore,
    store: std::sync::OnceLock<BrowseStore>,
    held_during_write: std::sync::atomic::AtomicBool,
}

impl PrefsStore for LockProbe {
    fn read(&self, key: &str) -> Option<String> {
        self.inner.read(key)
    }

    fn write(&self, key: &str, value: &str) -> Result<(), String> {
        if self.store.get().is_some_and(|store| store.inner.core.try_lock().is_err()) {
            self.held_during_write.store(true, Ordering::SeqCst);
        }
        self.inner.write(key, value)
    }
}

#[tokio::test]
async fn tick_and_shutdown_write_to_disk_outside_the_state_lock() {
    let rig = rig();
    let probe = Arc::new(LockProbe { inner: Default::default(), store: Default::default(), held_during_write: Default::default() });
    let store = BrowseStore::with_clock(Arc::new(rig.api.clone()), probe.clone(), rig.clock.clone());
    probe.store.set(store.clone()).ok();
    rig.api.local.answer(|path| Ok(listing(path, vec![])));
    rig.clock.set(1000);
    store.open_source(L, Some(PanelSource::Local)).await;
    store.open_path(L, "/a", None).await;
    store.remember(|mut memory| {
        memory.recents.local.push("/r".into());
        memory
    });
    rig.clock.set(1000 + SAVE_DELAY_MS);
    store.tick();
    store.open_path(L, "/b", None).await;
    store.shutdown();
    assert!(probe.inner.write_count() >= 2, "the saves happened");
    assert!(!probe.held_during_write.load(Ordering::SeqCst));
}
