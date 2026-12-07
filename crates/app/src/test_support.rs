//! Headless GPUI test rig (compiled for tests only): a sandbox backend on a tempdir with an
//! in-memory key store, the app's real theme, and helpers to let background work finish.

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{TestAppContext, VisualTestContext};
use gpui_component::theme::ThemeMode;
use s3_commander_core::app_state::AppState;
use s3_commander_core::channel_sink::{JobEvent, channel_sink};
use s3_commander_core::key_store::memory::MemoryKeyStore;
use s3_commander_core::unlock_throttle::Clock;
use tokio::sync::mpsc::UnboundedReceiver;

use crate::backend::Backend;

pub struct Sandbox {
    pub dir: tempfile::TempDir,
    pub backend: Arc<Backend>,
    pub events: Option<UnboundedReceiver<JobEvent>>,
}

impl Sandbox {
    /// A data dir; `vault_key` creates the vault with that master key first (then the state is fresh, locked).
    pub fn new(vault_key: Option<&str>) -> Self {
        Self::with_clock(vault_key, None)
    }

    pub fn with_clock(vault_key: Option<&str>, clock: Option<Arc<dyn Clock + Send + Sync>>) -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        if let Some(key) = vault_key {
            let (sink, _rx) = channel_sink();
            AppState::new(dir.path(), Arc::new(sink), Box::new(MemoryKeyStore::new())).vault_create(key).expect("create vault");
        }
        let (sink, events) = channel_sink();
        let state = match clock {
            Some(clock) => AppState::with_clock(dir.path(), Arc::new(sink), Box::new(MemoryKeyStore::new()), clock),
            None => AppState::new(dir.path(), Arc::new(sink), Box::new(MemoryKeyStore::new())),
        };
        Self { dir, backend: Arc::new(Backend::new(Arc::new(state))), events: Some(events) }
    }
}

/// Gpui-component and the app theme, as `main` sets them up.
pub fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::browser::init(cx);
        crate::theme::apply(ThemeMode::Light, None, cx);
    });
}

/// Runs the gpui executor and waits (real time) for helper-thread work, until `done` holds or 10 s pass.
pub fn wait_until(cx: &mut VisualTestContext, mut done: impl FnMut(&mut VisualTestContext) -> bool) {
    let start = Instant::now();
    loop {
        cx.run_until_parked();
        if done(cx) {
            return;
        }
        assert!(start.elapsed() < Duration::from_secs(15), "timed out waiting for the UI");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Lets pending helper-thread work finish when there is no condition to poll.
pub fn settle(cx: &mut VisualTestContext) {
    for _ in 0..10 {
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(5));
    }
    cx.run_until_parked();
}

/// Opens a window whose root is gpui-component's `Root` (inputs and popups need it) holding the view
/// `build` makes; returns that view and the window's context.
pub fn open<V: gpui::Render + 'static>(cx: &mut TestAppContext, build: impl FnOnce(&mut gpui::Window, &mut gpui::Context<V>) -> V) -> (gpui::Entity<V>, &mut VisualTestContext) {
    use gpui::AppContext;
    let slot = std::cell::RefCell::new(None);
    let (_root, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| build(window, cx));
        *slot.borrow_mut() = Some(view.clone());
        gpui_component::Root::new(view, window, cx)
    });
    let view = slot.into_inner().expect("view built");
    (view, cx)
}

/// Presses named keys and chords without simulated text input (`"enter"`, `"cmd-a"`, `"down down"`),
/// the way the OS delivers a key that is bound to an action. Typed text goes through `simulate_input`.
pub fn press(cx: &mut VisualTestContext, keys: &str) {
    for key in keys.split(' ') {
        let keystroke = gpui::Keystroke::parse(key).expect("keystroke");
        cx.simulate_event(gpui::KeyDownEvent { keystroke, is_held: false });
    }
}

/// Centre of the element marked with `debug_selector`.
pub fn center(cx: &mut VisualTestContext, selector: &str) -> gpui::Point<gpui::Pixels> {
    cx.debug_bounds(Box::leak(selector.to_string().into_boxed_str())).unwrap_or_else(|| panic!("no element marked `{selector}` in the last frame")).center()
}

pub fn click(cx: &mut VisualTestContext, selector: &str) {
    click_with(cx, selector, gpui::Modifiers::none());
}

pub fn click_with(cx: &mut VisualTestContext, selector: &str, modifiers: gpui::Modifiers) {
    let at = center(cx, selector);
    cx.simulate_click(at, modifiers);
}

/// Presses a printable key with its character, as the OS delivers it (`+`, `-`, `*`).
pub fn press_char(cx: &mut VisualTestContext, ch: &str) {
    let keystroke = gpui::Keystroke { modifiers: gpui::Modifiers::none(), key: ch.into(), key_char: Some(ch.into()) };
    cx.simulate_event(gpui::KeyDownEvent { keystroke, is_held: false });
}

/// A key that is pressed and released (Enter and Space activate a focused element on release).
pub fn tap(cx: &mut VisualTestContext, key: &str) {
    press(cx, key);
    let keystroke = gpui::Keystroke::parse(key).expect("keystroke");
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
}
