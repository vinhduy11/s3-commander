use super::*;
use crate::browse::prefs_store::MemoryPrefsStore;

const WIDE: ColumnWidths = ColumnWidths { ext: 160.0, size: 200.0, date: 220.0 };

fn limits(col: ColumnKey) -> Limits {
    column_limits(col)
}

#[test]
fn clamp_keeps_each_column_inside_its_own_min_and_max() {
    assert_eq!(clamp_width(ColumnKey::Ext, 1.0), limits(ColumnKey::Ext).min);
    assert_eq!(clamp_width(ColumnKey::Size, 9999.0), limits(ColumnKey::Size).max);
    assert_eq!(clamp_width(ColumnKey::Date, 150.0), 150.0);
}

#[test]
fn clamp_rounds_and_falls_back_to_the_default_for_garbage() {
    assert_eq!(clamp_width(ColumnKey::Size, 100.6), 101.0);
    assert_eq!(clamp_width(ColumnKey::Size, f64::NAN), limits(ColumnKey::Size).def);
    assert_eq!(clamp_width(ColumnKey::Size, f64::INFINITY), limits(ColumnKey::Size).def);
}

#[test]
fn step_by_a_delta_and_clamp() {
    assert_eq!(step_width(ColumnKey::Size, 84.0, 16.0), 100.0);
    assert_eq!(step_width(ColumnKey::Size, 84.0, -500.0), limits(ColumnKey::Size).min);
}

#[test]
fn reset_gives_the_default() {
    assert_eq!(reset_width(ColumnKey::Date), limits(ColumnKey::Date).def);
}

#[test]
fn minimums_leave_room_for_dir_and_a_full_date() {
    assert!(limits(ColumnKey::Ext).min >= 5.0 * 7.5);
    assert!(limits(ColumnKey::Date).min >= 16.0 * 7.5);
    assert!(limits(ColumnKey::Size).min >= 10.0 * 7.5);
}

#[test]
fn fit_is_the_identity_when_the_panel_is_unknown_or_wide_enough() {
    assert_eq!(fit_widths(WIDE, 0.0), WIDE);
    assert_eq!(fit_widths(default_widths(), 900.0), default_widths());
}

#[test]
fn fit_shrinks_date_first_then_size_then_ext_never_below_a_minimum_so_name_keeps_its_minimum() {
    let fit = fit_widths(WIDE, 600.0);
    let used = fit.ext + fit.size + fit.date;
    assert!(600.0 - 34.0 - 8.0 * 3.0 - used >= NAME_MIN_PX);
    assert_eq!(fit.ext, 160.0);
    assert!(fit.date < 220.0);
    let tight = fit_widths(WIDE, 440.0);
    assert_eq!(tight.date, limits(ColumnKey::Date).min);
    assert!(tight.size < 200.0);
}

#[test]
fn fit_floors_the_shown_columns_at_their_minimum_when_the_panel_is_tiny() {
    assert_eq!(fit_widths(WIDE, 240.0), ColumnWidths { ext: limits(ColumnKey::Ext).min, size: limits(ColumnKey::Size).min, date: 220.0 });
    assert_eq!(fit_widths(WIDE, 425.0).date, limits(ColumnKey::Date).min);
}

#[test]
fn a_hidden_date_takes_no_space_and_no_budget() {
    let fit = fit_widths(WIDE, 420.0);
    assert!(420.0 - 34.0 - 8.0 * 2.0 - fit.ext - fit.size >= NAME_MIN_PX);
    assert_eq!(fit.date, 220.0);
}

#[test]
fn fit_does_not_mutate_its_input_and_growing_again_restores_the_users_widths() {
    let user = WIDE;
    fit_widths(user, 400.0);
    assert_eq!(user, WIDE);
    assert_eq!(fit_widths(user, 1200.0), WIDE);
}

fn both() -> PanelColumns {
    PanelColumns { left: ColumnWidths { ext: 70.0, size: 100.0, date: 150.0 }, right: default_widths() }
}
fn defaults() -> PanelColumns {
    PanelColumns { left: default_widths(), right: default_widths() }
}

#[test]
fn persistence_round_trips() {
    let store = MemoryPrefsStore::default();
    save_columns(&store, &both());
    assert_eq!(load_columns(&store), both());
}

#[test]
fn falls_back_to_defaults_when_nothing_is_stored_or_on_garbage() {
    let store = MemoryPrefsStore::default();
    assert_eq!(load_columns(&store), defaults());
    for raw in ["", "{", "null", "[1]", "\"x\"", "{\"left\":5}"] {
        store.put(COLUMNS_KEY, raw);
        assert_eq!(load_columns(&store), defaults(), "{raw:?}");
    }
}

#[test]
fn clamps_out_of_range_values_and_replaces_non_numbers_per_field() {
    let store = MemoryPrefsStore::default();
    store.put(COLUMNS_KEY, r#"{"left":{"ext":1,"size":"abc","date":99999},"right":{"ext":60}}"#);
    assert_eq!(
        load_columns(&store),
        PanelColumns {
            left: ColumnWidths { ext: limits(ColumnKey::Ext).min, size: limits(ColumnKey::Size).def, date: limits(ColumnKey::Date).max },
            right: ColumnWidths { ext: 60.0, ..default_widths() },
        }
    );
}

#[test]
fn works_when_storage_fails() {
    let store = MemoryPrefsStore::default();
    store.set_unavailable(true);
    save_columns(&store, &both());
    assert_eq!(store.write_count(), 0);
    assert_eq!(load_columns(&store), defaults());
}
