//! Dual-pane browser views (phase 3b): thin GPUI views over `browse::BrowseStore`. The rules they use
//! (keys, hit-testing, resize math, texts) are pure and tested in `keymap`, `geometry`, `panel_text` and
//! `browser_ops`; `browser_ops::BrowserActions` is the seam the file operations (phases 4 and 5) plug into.

pub mod browser_ops;
pub mod browser_view;
mod chrome_view;
pub mod dialog_spec;
mod dev_ops;
pub mod dialog_view;
mod drag_view;
pub mod modal_kit;
mod csv_grid_view;
pub mod presign_view;
pub mod viewer_view;
pub mod queue_view;
pub mod geometry;
pub mod keymap;
mod panel_view;
pub mod panel_text;
pub mod popup;

use gpui::{App, KeyBinding, actions};

actions!(browser, [SwitchPanel, CloseMenu, CloseSource, DialogTab, DialogBackTab]);

pub const PANEL_CONTEXT: &str = "BrowserPanel";
pub const MENU_CONTEXT: &str = "BrowserMenu";
pub const SOURCE_CONTEXT: &str = "BrowserSource";
pub const DIALOG_CONTEXT: &str = "OpsDialog";

/// Key bindings of the browser. gpui-component binds Tab to "focus next" on the window root, and a bound
/// action runs before any `on_key_down` handler, so Tab only switches the panel (and closes the menu)
/// because a deeper context binds it first. Shift+Tab is left to the root (focus previous), so the header
/// controls, column resizers and splitter are reached backwards from a list; Tab moves on from a control.
pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("tab", SwitchPanel, Some(PANEL_CONTEXT)),
        KeyBinding::new("tab", CloseSource, Some(SOURCE_CONTEXT)),
        KeyBinding::new("shift-tab", CloseSource, Some(SOURCE_CONTEXT)),
        KeyBinding::new("tab", CloseMenu, Some(MENU_CONTEXT)),
        KeyBinding::new("shift-tab", CloseMenu, Some(MENU_CONTEXT)),
        KeyBinding::new("tab", DialogTab, Some(DIALOG_CONTEXT)),
        KeyBinding::new("shift-tab", DialogBackTab, Some(DIALOG_CONTEXT)),
    ]);
}

/// The browser that Quit asks before the app ends (set when a browser is built).
pub(crate) struct QuitTarget(pub gpui::WeakEntity<browser_view::BrowserView>);

impl gpui::Global for QuitTarget {}

/// Cmd+Q and the app menu's Quit: ends the app unless the browser holds unsaved viewer edits, in which case it
/// opens the Save / Discard / Cancel question and the app ends only after Save or Discard.
pub fn quit(cx: &mut App) {
    let target = cx.try_global::<QuitTarget>().map(|target| target.0.clone());
    let allowed = target.map_or(true, |browser| browser.update(cx, |browser, cx| browser.guard_exit(cx)).unwrap_or(true));
    if allowed {
        cx.quit();
    }
}
