use super::*;
use crate::browse::prefs_store::MemoryPrefsStore;

fn close(actual: f64, expected: f64) {
    assert!((actual - expected).abs() < 1e-9, "{actual} != {expected}");
}

#[test]
fn clamp_keeps_the_range() {
    assert_eq!(clamp_ratio(0.05, 2000.0), 0.2);
    assert_eq!(clamp_ratio(0.95, 2000.0), 0.8);
    assert_eq!(clamp_ratio(0.3, 2000.0), 0.3);
}

#[test]
fn clamp_keeps_240_px_per_panel_when_the_window_is_narrow() {
    close(clamp_ratio(0.2, 1000.0), 0.24);
    close(clamp_ratio(0.8, 1000.0), 0.76);
}

#[test]
fn clamp_falls_back_to_50_50_when_two_minimums_do_not_fit_and_for_garbage() {
    assert_eq!(clamp_ratio(0.3, 400.0), 0.5);
    assert_eq!(clamp_ratio(f64::NAN, 2000.0), 0.5);
    assert_eq!(clamp_ratio(0.3, 0.0), 0.3);
}

#[test]
fn step_moves_by_pixels_of_the_available_width_and_clamps() {
    close(step_ratio(0.5, 16.0, 1600.0), 0.51);
    close(step_ratio(0.5, -64.0, 1600.0), 0.46);
    assert_eq!(step_ratio(0.21, -64.0, 1600.0), 0.2);
}

#[test]
fn pointer_maps_to_the_left_share_of_the_free_width() {
    // container at x=100, width 1008, splitter 8 => free width 1000; splitter centre at x=100+300+4
    close(ratio_from_pointer(404.0, 100.0, 1008.0), 0.3);
    assert_eq!(ratio_from_pointer(0.0, 100.0, 1008.0), 0.24);
}

#[test]
fn persistence_round_trips_a_ratio() {
    let store = MemoryPrefsStore::default();
    save_split(&store, 0.35);
    assert_eq!(load_split(&store), 0.35);
}

#[test]
fn defaults_to_half_when_nothing_or_garbage_is_stored_and_clamps_stored_values() {
    let store = MemoryPrefsStore::default();
    assert_eq!(load_split(&store), 0.5);
    for bad in ["abc", "NaN", "", "{}", "Infinity"] {
        store.put(SPLIT_KEY, bad);
        assert_eq!(load_split(&store), 0.5, "{bad:?}");
    }
    store.put(SPLIT_KEY, "0.99");
    assert_eq!(load_split(&store), 0.8);
    store.put(SPLIT_KEY, "-3");
    assert_eq!(load_split(&store), 0.2);
}

#[test]
fn works_with_storage_unavailable() {
    let store = MemoryPrefsStore::default();
    store.set_unavailable(true);
    assert_eq!(load_split(&store), 0.5);
    save_split(&store, 0.4);
    assert_eq!(store.write_count(), 0);
}
