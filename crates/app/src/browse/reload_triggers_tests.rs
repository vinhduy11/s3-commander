use super::*;
use crate::browse::panel_state::PanelState;
use crate::browse::types::PanelSource;

fn local() -> PanelState {
    PanelState { source: Some(PanelSource::Local), path: "/home/me".into(), ..PanelState::empty() }
}
fn bucket() -> PanelState {
    PanelState { source: Some(PanelSource::Bucket("b".into())), ..PanelState::empty() }
}
fn state(left: PanelState, right: PanelState) -> BrowseState {
    let mut state = BrowseState::new();
    state.active = Side::Right;
    state.left = left;
    state.right = right;
    state
}
const CMD_R: KeyInput<'static> = KeyInput { key: "r", cmd_or_ctrl: true, shift: false, alt: false };

#[test]
fn cmd_or_ctrl_r_reloads_the_active_panel_only_and_prevents_the_webview_reload() {
    let state = state(local(), bucket());
    assert_eq!(reload_key_action(CMD_R, &Gate::default(), &state), KeyAction::Reload(Side::Right));
    assert_eq!(reload_key_action(KeyInput { key: "R", ..CMD_R }, &Gate::default(), &state), KeyAction::Reload(Side::Right));
}

#[test]
fn ignores_other_keys_shift_alt_variants_and_a_plain_r() {
    let state = state(local(), bucket());
    for input in [KeyInput { key: "t", ..CMD_R }, KeyInput { shift: true, ..CMD_R }, KeyInput { alt: true, ..CMD_R }, KeyInput { cmd_or_ctrl: false, ..CMD_R }] {
        assert_eq!(reload_key_action(input, &Gate::default(), &state), KeyAction::Ignore, "{input:?}");
    }
}

#[test]
fn does_not_reload_while_a_dialog_the_viewer_a_menu_or_a_text_input_has_the_focus_but_still_prevents_the_webview_reload() {
    let state = state(local(), bucket());
    for gate in [Gate { overlay_open: true, ..Gate::default() }, Gate { menu_open: true, ..Gate::default() }, Gate { typing: true, ..Gate::default() }] {
        assert_eq!(reload_key_action(CMD_R, &gate, &state), KeyAction::Swallow, "{gate:?}");
    }
}

#[test]
fn the_window_regaining_focus_reloads_local_panels_silently_never_server_panels() {
    let both = state(local(), PanelState { path: "/tmp".into(), ..local() });
    assert_eq!(sides_to_reload_on_focus(&both, &Gate::default()), vec![Side::Left, Side::Right]);
    let mixed = state(local(), bucket());
    assert_eq!(sides_to_reload_on_focus(&mixed, &Gate::default()), vec![Side::Left]);
}

#[test]
fn skips_a_panel_that_is_loading() {
    let state = state(PanelState { loading: true, ..local() }, bucket());
    assert!(sides_to_reload_on_focus(&state, &Gate::default()).is_empty());
}

#[test]
fn skips_while_a_dialog_the_viewer_a_drag_or_a_rubber_band_is_active() {
    let state = state(local(), bucket());
    for gate in [Gate { overlay_open: true, ..Gate::default() }, Gate { dragging: true, ..Gate::default() }, Gate { banding: true, ..Gate::default() }] {
        assert!(sides_to_reload_on_focus(&state, &gate).is_empty(), "{gate:?}");
    }
}

#[test]
fn focus_debounce_restarts_on_every_focus_and_fires_once_after_the_delay() {
    let mut debounce = FocusDebounce::default();
    assert!(!debounce.poll(5000));
    debounce.on_focus(0);
    assert!(!debounce.poll(FOCUS_RELOAD_DELAY_MS - 1));
    debounce.on_focus(FOCUS_RELOAD_DELAY_MS - 1); // restarts the wait
    assert!(!debounce.poll(2 * FOCUS_RELOAD_DELAY_MS - 2));
    assert!(debounce.poll(2 * FOCUS_RELOAD_DELAY_MS - 1));
    assert!(!debounce.poll(10_000), "fires once");
}

#[test]
fn focus_debounce_can_be_cancelled() {
    let mut debounce = FocusDebounce::default();
    debounce.on_focus(0);
    debounce.cancel();
    assert!(!debounce.poll(FOCUS_RELOAD_DELAY_MS));
}
