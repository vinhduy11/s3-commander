//! The dual-pane browser view: state, input handling and the glue to `BrowseStore`. The drawing lives
//! in `panel_view.rs` (one panel) and `chrome_view.rs` (splitter, F-key bar, context menu, toast).
//! Everything that can be decided without GPUI is in `keymap`, `geometry`, `panel_text` and `browse::*`.

use std::collections::HashSet;
use std::future::Future;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{AppContext, Bounds, Context, Entity, FocusHandle, Focusable, InteractiveElement, IntoElement, KeyDownEvent, Modifiers, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point, Render, ScrollStrategy, Styled, Subscription, UniformListScrollHandle, Window, point, px};
use gpui_component::input::{InputEvent, InputState, SelectAll};
use gpui_component::{h_flex, v_flex};
use s3_commander_core::vault::ProfileSummary;
use s3_commander_core::unlock_throttle::{Clock, SystemClock};

use crate::backend::Backend;
use crate::browse::app_state_api::AppStateApi;
use crate::browse::browse_store::BrowseStore;
use crate::browse::context_menu::{ContextMenuState, MenuAction, MenuItem, MenuSize, OpenMenu, build_menu_items, clamp_menu_position, run_selection_action};
use crate::browse::panel_columns::{ColumnKey, step_width};
use crate::browse::panel_split::{SPLITTER_PX, ratio_from_pointer, step_ratio, DEFAULT_RATIO};
use crate::browse::prefs_store::FilePrefsStore;
use crate::browse::reload_triggers::{FocusDebounce, Gate, KeyAction, KeyInput, reload_key_action, sides_to_reload_on_focus};
use crate::browse::rubber_band::{BandRelease, Edges, auto_scroll_step, band_rows, exceeds_threshold, release_action, to_content_y};
use crate::browse::types::{Marks, PanelSource, Side};
use crate::browser::browser_ops::{BrowserActions, BrowserOp, op_for_key, op_for_menu};
use crate::browser::dialog_view::DialogUi;
use crate::browser::presign_view::PresignView;
use crate::browser::viewer_view::ViewerView;
use crate::platform::{GpuiClipboard, GpuiSavePathChooser, serve_save_requests};
use crate::browse::drag_drop::{DropCue, Hover};
use crate::ops::wiring::Ops;
use crate::browser::geometry::{LOAD_MORE_DISTANCE_ROWS, ROW_PX, Resize, column_key, dragged_column_width, ScrollEdge, scroll_edge_for, menu_nav, menu_size, near_end, recents_nav, split_key};
use crate::browser::keymap::{Mods, PanelCmd, move_target, page_rows, panel_cmd};
use crate::browser::panel_text::edit_text;
use crate::browser::popup::BoundsCell;

pub struct PathEdit {
    pub input: Entity<InputState>,
    pub recents: Vec<String>,
    pub highlight: Option<usize>,
    pub error: String,
    _subs: Vec<Subscription>,
}

pub struct PanelUi {
    pub focus: FocusHandle,
    pub col_focus: [FocusHandle; 3],
    pub scroll: UniformListScrollHandle,
    pub panel_bounds: BoundsCell,
    pub list_bounds: BoundsCell,
    pub source_bounds: BoundsCell,
    pub path: Option<PathEdit>,
    /// What the list last showed; a change scrolls the cursor row into view.
    seen: (Option<PanelSource>, String),
}

pub enum Drag {
    None,
    Split { grab: f64 },
    Col { side: Side, col: ColumnKey, x0: f64, w0: f64 },
    Band { side: Side, start: (f64, f64), base: Marks, additive: bool, moved: bool, cur: (f64, f64) },
}

pub struct MenuUi {
    pub open: OpenMenu,
    pub items: Vec<MenuItem>,
    pub active: Option<usize>,
    pub focus: FocusHandle,
    pub pos: (f32, f32),
}

/// A quit (Cmd+Q, the app menu) or a window close that is waiting for the unsaved-changes question.
pub(super) struct ExitPending {
    /// The viewer was drawn since the request: when the browser is not drawn (lock screen) nothing can ask.
    rendered: bool,
}

pub struct BrowserView {
    pub(super) backend: Arc<Backend>,
    pub store: BrowseStore,
    pub(super) actions: Rc<dyn BrowserActions>,
    pub profiles: Vec<ProfileSummary>,
    pub top_error: String,
    pub(super) ui: [PanelUi; 2],
    pub(super) drag: Drag,
    pub(super) ctx: ContextMenuState,
    pub(super) menu: Option<MenuUi>,
    pub(super) source_popup: Option<Side>,
    pub(super) source_focus: FocusHandle,
    pub(super) source_active: usize,
    /// The file operations (phase 4): dialog, queue, toast and drag stores and the flows over them.
    pub ops: Ops,
    pub(super) dialog_ui: Option<DialogUi>,
    /// The viewer / editor and the presigned URL dialogs (phase 5b): their state is in `ops.viewer` / `ops.presign`.
    pub(crate) viewer_view: Entity<ViewerView>,
    pub(super) presign_view: Entity<PresignView>,
    /// A viewer or presign dialog was open at the last frame (the keyboard goes back to the panel when it closes).
    overlay_was_open: bool,
    /// A quit or window close waits for the viewer's unsaved-changes question (see `guard_exit`).
    exit_pending: Option<ExitPending>,
    #[cfg(test)]
    pub(crate) exits: std::cell::Cell<usize>,
    pub(super) queue_focus: FocusHandle,
    pub(super) failures_open: HashSet<String>,
    /// A plain click on a marked row among several waits for the button release, so a drag keeps the marks.
    pub(super) pending_click: Option<(Side, usize)>,
    pub(super) autoscrolling: bool,
    /// The panel or folder an OS file drag is over, with the cue.
    pub(super) os_hover: Option<(Hover, DropCue)>,
    pub(super) split_focus: FocusHandle,
    pub(super) split_bounds: BoundsCell,
    pub(super) grid: BoundsCell,
    focus_debounce: FocusDebounce,
    _subs: Vec<Subscription>,
}

fn now_ms() -> u64 {
    SystemClock.now_ms()
}

pub fn side_ix(side: Side) -> usize {
    usize::from(side == Side::Right)
}

fn mods_of(modifiers: &Modifiers) -> Mods {
    Mods { cmd_or_ctrl: modifiers.secondary(), shift: modifiers.shift, alt: modifiers.alt }
}

fn px_f(value: Pixels) -> f64 {
    f32::from(value) as f64
}

impl BrowserView {
    pub fn new(backend: Arc<Backend>, data_dir: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let ops_backend = backend.clone();
        let clipboard = Arc::new(GpuiClipboard::default());
        let (chooser, save_requests) = crate::platform::save_channel();
        let (chooser, ops_clipboard): (Arc<GpuiSavePathChooser>, Arc<GpuiClipboard>) = (Arc::new(chooser), clipboard.clone());
        let view = Self::with_ops_and_clipboard(backend, data_dir, move |store| Ops::with_platform(ops_backend, store, chooser, ops_clipboard), Some(clipboard), window, cx);
        cx.spawn(async move |_, cx| serve_save_requests(save_requests, cx).await).detach();
        view
    }

    /// `new` with the file operations built by `make_ops` over the browser's store (the tests pass fakes).
    pub fn with_ops(backend: Arc<Backend>, data_dir: PathBuf, make_ops: impl FnOnce(BrowseStore) -> Ops, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with_ops_and_clipboard(backend, data_dir, make_ops, None, window, cx)
    }

    /// `clipboard`: the queue a real `Ops` copies into; the views flush it to the system clipboard.
    pub fn with_ops_and_clipboard(backend: Arc<Backend>, data_dir: PathBuf, make_ops: impl FnOnce(BrowseStore) -> Ops, clipboard: Option<Arc<GpuiClipboard>>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let api = Arc::new(AppStateApi::new(backend.clone()));
        let store = BrowseStore::new(api, Arc::new(FilePrefsStore::new(data_dir.join("browser"))));
        let ops = make_ops(store.clone());
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<()>();
        let notify = move |tx: tokio::sync::mpsc::UnboundedSender<()>| -> crate::ops::observable::ChangeListener {
            Arc::new(move || {
                let _ = tx.send(());
            })
        };
        store.set_listener(notify(tx.clone()));
        ops.store.set_listener(notify(tx.clone()));
        ops.queue.set_listener(notify(tx.clone()));
        ops.viewer.set_listener(notify(tx.clone()));
        ops.presign.set_listener(notify(tx.clone()));
        ops.toast.set_listener(notify(tx));
        cx.spawn(async move |this, cx| {
            while rx.recv().await.is_some() {
                while rx.try_recv().is_ok() {}
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(250)).await;
                if this.update(cx, |view, cx| view.tick(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        let panel_ui = |cx: &mut Context<Self>| PanelUi {
            focus: cx.focus_handle().tab_stop(true),
            col_focus: [cx.focus_handle().tab_stop(true), cx.focus_handle().tab_stop(true), cx.focus_handle().tab_stop(true)],
            scroll: UniformListScrollHandle::new(),
            panel_bounds: Rc::default(),
            list_bounds: Rc::default(),
            source_bounds: Rc::default(),
            path: None,
            seen: (None, String::new()),
        };
        let ui = [panel_ui(cx), panel_ui(cx)];
        let quit_store = store.clone();
        let mut subs = vec![
            cx.on_app_quit(move |_, _| {
                quit_store.shutdown();
                async {}
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.focus_debounce.on_focus(now_ms());
                } else {
                    // A drag cannot go on when the window loses the pointer.
                    this.ops.drag().abort();
                    this.pending_click = None;
                    if this.menu.is_some() {
                        this.close_menu(window, cx);
                    }
                }
            }),
            cx.observe_window_bounds(window, |_, _, cx| cx.notify()),
        ];
        subs.shrink_to_fit();
        let viewer_view = cx.new(|_| ViewerView::new(ops.viewer.clone(), ops.viewer_flow.clone()));
        let presign_view = cx.new(|_| PresignView::new(ops.presign.clone(), ops.presign_flow.clone(), clipboard));
        let mut view = Self {
            backend,
            store,
            actions: Rc::new(ops.actions()),
            ops,
            dialog_ui: None,
            viewer_view,
            presign_view,
            overlay_was_open: false,
            exit_pending: None,
            #[cfg(test)]
            exits: std::cell::Cell::new(0),
            queue_focus: cx.focus_handle().tab_stop(true),
            failures_open: HashSet::new(),
            pending_click: None,
            autoscrolling: false,
            os_hover: None,
            profiles: Vec::new(),
            top_error: String::new(),
            ui,
            drag: Drag::None,
            ctx: ContextMenuState::default(),
            menu: None,
            source_popup: None,
            source_focus: cx.focus_handle(),
            source_active: 0,
            split_focus: cx.focus_handle().tab_stop(true),
            split_bounds: Rc::default(),
            grid: Rc::default(),
            focus_debounce: FocusDebounce::default(),
            _subs: subs,
        };
        view.focus_active(window, cx);
        // The window's close button and the app's Quit both ask `guard_exit` (unsaved viewer edits).
        let weak = cx.entity().downgrade();
        let for_window = weak.clone();
        window.on_window_should_close(cx, move |_, app| for_window.update(app, |browser, cx| browser.guard_exit(cx)).unwrap_or(true));
        cx.set_global(crate::browser::QuitTarget(weak));
        view
    }

    /// Tests (and phase 5) swap the actions.
    #[allow(dead_code)]
    pub fn set_actions(&mut self, actions: Rc<dyn BrowserActions>) {
        self.actions = actions;
    }

    // ---- session -------------------------------------------------------------------------------

    /// After unlock (and at launch): load the profile list, pick the default, restore the panels
    /// (`restore` false: only the profile list, for the sandbox screenshot runs).
    pub fn start(&mut self, restore: bool, window: &mut Window, cx: &mut Context<Self>) {
        let list = self.backend.blocking(|state| state.profile_list());
        let store = self.store.clone();
        cx.spawn_in(window, async move |this, cx| {
            let profiles = match list.await {
                Ok(Ok(profiles)) => profiles,
                Ok(Err(err)) => {
                    let _ = this.update(cx, |view, cx| {
                        view.top_error = err.to_string();
                        cx.notify();
                    });
                    Vec::new()
                }
                Err(_) => return,
            };
            let ids: Vec<String> = profiles.iter().map(|profile| profile.id.clone()).collect();
            let _ = this.update(cx, |view, cx| {
                view.profiles = profiles;
                cx.notify();
            });
            store.choose_default_profile(&ids);
            if !restore {
                return; // screenshot runs open their own folders and never reach a server
            }
            let local = store.clone();
            let server = store.clone();
            let current = store.read(|state| state.profile_id.clone());
            let buckets = async move {
                match current {
                    Some(id) => server.load_profile_buckets(&id).await,
                    None => Ok(()),
                }
            };
            let (_, result) = futures_join(async move { local.restore_local_panels().await }, buckets).await;
            let _ = this.update(cx, |view, cx| {
                view.top_error = result.err().unwrap_or_default();
                cx.notify();
            });
        })
        .detach();
    }

    /// Screenshot runs: open two given folders (never the home directory) and optionally script a state.
    pub fn dev_setup(&mut self, left: String, right: String, script: String, window: &mut Window, cx: &mut Context<Self>) {
        let store = self.store.clone();
        Self::dev_viewer_files(&script, &left);
        cx.spawn_in(window, async move |this, cx| {
            store.open_location(Side::Left, PanelSource::Local, &left).await;
            store.open_location(Side::Right, PanelSource::Local, &right).await;
            let _ = this.update_in(cx, |view, window, cx| {
                view.dev_ops(&script, &left, &right, window, cx);
                if script.contains("viewer-") || script.contains("presign-") {
                    view.dev_viewer(&script, window, cx);
                }
                if script.contains("marks") {
                    view.store.update(|state| {
                        for index in [1, 2, 4] {
                            if let Some(name) = state.left.row_name(index).map(str::to_string) {
                                state.toggle_mark(Side::Left, &name);
                            }
                        }
                        state.set_cursor(Side::Left, 2);
                    });
                }
                if script.contains("menu") {
                    view.open_menu(Side::Left, Some(2), point(px(150.), px(150.)), window, cx);
                }
                if script.contains("path") {
                    view.start_path_edit(Side::Right, window, cx);
                }
                cx.notify();
            });
            if script.contains("source") {
                // Popups are placed from the bounds of the previous frame: open after the first paint.
                cx.background_executor().timer(Duration::from_millis(600)).await;
                let _ = this.update(cx, |view, cx| {
                    view.source_popup = Some(Side::Left);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn select_profile(&mut self, id: &str, cx: &mut Context<Self>) {
        self.store.update(|state| state.set_profile(Some(id)));
        self.top_error.clear();
        let store = self.store.clone();
        let id = id.to_string();
        cx.spawn(async move |this, cx| {
            let result = store.load_profile_buckets(&id).await;
            let _ = this.update(cx, |view, cx| {
                view.top_error = result.err().unwrap_or_default();
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Lock: the server side and the profile go, Local stays; menus and edits close.
    pub fn on_lock(&mut self, cx: &mut Context<Self>) {
        self.store.lock();
        self.drag = Drag::None;
        self.top_error.clear();
        self.menu = None;
        self.source_popup = None;
        for ui in &mut self.ui {
            ui.path = None;
        }
        self.profiles.clear();
        self.dialog_ui = None;
        self.pending_click = None;
        self.os_hover = None;
        // The widgets drop what they hold (the file text, signed URLs); the viewer's unsaved text stays in the store.
        self.viewer_view.update(cx, |view, _| view.reset());
        self.presign_view.update(cx, |view, _| view.reset());
        // At once, not after the vault lock: no dialog may be confirmed against a locking vault, and
        // anything still in flight is dropped when it arrives (the epoch moved).
        self.ops.on_lock();
        cx.notify();
    }

    /// The vault lock finished: nothing of the operations may outlive it (dialog, queue rows, a drag).
    pub fn after_lock(&mut self, cx: &mut Context<Self>) {
        self.ops.reset();
        self.dialog_ui = None;
        self.failures_open.clear();
        // the browser kept drawing until the lock finished and rebuilt the editor from the kept text: drop it again
        // (the shell shows the master-key screen from here on, so nothing of the file is rendered)
        self.viewer_view.update(cx, |view, _| view.reset());
        self.presign_view.update(cx, |view, _| view.reset());
        cx.notify();
    }

    /// After unlock: load the jobs the backend already holds into the queue.
    pub fn attach_ops(&mut self, cx: &mut Context<Self>) {
        // Open at once (not inside the task): events that follow the unlock must not be dropped.
        self.ops.queue.open();
        let events = self.ops.events.clone();
        cx.spawn(async move |_, _| events.seed().await).detach();
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        // An exit waits for the question, which is only asked while the browser is drawn: on the lock screen it is
        // not, so the exit goes through (the unsaved text then stays only in memory and is lost).
        match self.exit_pending.as_mut() {
            Some(pending) if !pending.rendered => {
                self.exit_pending = None;
                self.exit(cx);
            }
            Some(pending) => {
                pending.rendered = false;
                cx.notify();
            }
            None => {}
        }
        self.store.tick();
        self.ops.toast.tick();
        if self.os_hover.is_some() && !cx.has_active_drag() {
            self.os_hover = None;
            cx.notify();
        }
        if self.focus_debounce.poll(now_ms()) {
            let gate = self.gate();
            let sides = self.store.read(|state| sides_to_reload_on_focus(state, &gate));
            for side in sides {
                let store = self.store.clone();
                cx.spawn(async move |_, _| store.reload_panel(side, true).await).detach();
            }
        }
    }

    pub(super) fn gate(&self) -> Gate {
        Gate {
            overlay_open: self.overlay_open(),
            menu_open: self.menu.is_some(),
            typing: self.ui.iter().any(|ui| ui.path.is_some()),
            dragging: matches!(self.drag, Drag::Split { .. } | Drag::Col { .. }),
            banding: matches!(self.drag, Drag::Band { moved: true, .. }),
        }
    }

    #[cfg(test)]
    pub(crate) fn exit_pending_unrendered_for_test(&mut self) {
        if let Some(pending) = self.exit_pending.as_mut() {
            pending.rendered = false;
        }
    }

    /// Quit (Cmd+Q, the app menu) and the window close button ask this first: true means go ahead. Unsaved viewer
    /// edits (including an open cell and text still being composed) open the Save / Discard / Cancel question
    /// instead and return false; the exit then runs from `render` once the viewer is gone (Save or Discard), and is
    /// forgotten when the question is cancelled.
    pub fn guard_exit(&mut self, cx: &mut Context<Self>) -> bool {
        if self.exit_pending.is_some() {
            return false;
        }
        self.viewer_view.update(cx, |view, cx| view.flush_pending(cx));
        match self.ops.viewer.read(|state| state.session.as_ref().map(|session| (session.is_dirty(), session.saving))) {
            Some((true, false)) => {
                self.ops.viewer_flow.request_close();
                self.exit_pending = Some(ExitPending { rendered: true });
                cx.notify();
                false
            }
            Some((_, true)) => false, // a save is running: the user asks again when it is done
            _ => true,
        }
    }

    /// The app ends: `cx.quit()` (tests count it instead).
    fn exit(&mut self, cx: &mut Context<Self>) {
        #[cfg(test)]
        self.exits.set(self.exits.get() + 1);
        #[cfg(not(test))]
        cx.quit();
        #[cfg(test)]
        let _ = cx;
    }

    /// Called every frame the viewer is drawn: runs or forgets a waiting exit.
    fn settle_exit(&mut self, viewer_open: bool, cx: &mut Context<Self>) {
        let Some(pending) = self.exit_pending.as_mut() else { return };
        pending.rendered = true;
        let (guard, saving) = self.ops.viewer.read(|state| state.session.as_ref().map_or((None, false), |session| (session.guard, session.saving)));
        if !viewer_open {
            self.exit_pending = None;
            self.exit(cx);
        } else if guard.is_none() && !saving {
            self.exit_pending = None; // Cancel, or a save that failed: the app stays
        }
    }

    /// Any dialog, the viewer or the presigned URL dialog is up: no panel key, F-key or reload acts behind it.
    /// (`OpsStore::is_open` does not see the viewer and the presign store.)
    pub fn overlay_open(&self) -> bool {
        self.ops.store.is_open() || self.ops.viewer.is_open() || self.ops.presign.is_open()
    }

    pub(super) fn say(&mut self, text: String, cx: &mut Context<Self>) {
        if !text.is_empty() {
            self.ops.toast.show(&text, true);
            cx.notify();
        }
    }

    pub(super) fn run_op(&mut self, op: BrowserOp, cx: &mut Context<Self>) {
        let side = self.store.read(|state| state.active);
        let text = self.actions.run(op, side);
        self.say(text, cx);
    }

    /// True when the active panel's list has the keyboard focus.
    #[cfg(test)]
    pub fn active_panel_focused(&self, window: &Window) -> bool {
        let side = self.store.read(|state| state.active);
        self.ui[side_ix(side)].focus.is_focused(window)
    }

    pub fn focus_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let side = self.store.read(|state| state.active);
        window.focus(&self.ui[side_ix(side)].focus);
        cx.notify();
    }

    // ---- per-frame upkeep (called from render) ---------------------------------------------------

    /// A new listing scrolls its cursor row into view; a near end of a server listing fetches the next page.
    pub(super) fn sync_lists(&mut self, cx: &mut Context<Self>) {
        for side in Side::BOTH {
            let (source, path, cursor, rows, more, idle) = self.store.read(|state| {
                let panel = state.panel(side);
                (panel.source.clone(), panel.path.clone(), panel.cursor, panel.row_count(), panel.next_token.is_some(), !panel.loading && panel.error.is_empty())
            });
            let ui = &mut self.ui[side_ix(side)];
            if ui.seen != (source, path.clone()) {
                ui.seen = (self.store.read(|state| state.panel(side).source.clone()), path);
                ui.scroll.scroll_to_item(cursor, ScrollStrategy::Center);
            }
            if more && idle {
                let offset = ui.scroll.0.borrow().base_handle.offset();
                let viewport = px_f(ui.list_bounds.get().size.height);
                let last_visible = ((-px_f(offset.y) + viewport) / ROW_PX) as usize;
                if near_end(cursor.max(last_visible), rows, LOAD_MORE_DISTANCE_ROWS) {
                    let store = self.store.clone();
                    cx.spawn(async move |_, _| store.load_more(side).await).detach();
                }
            }
        }
    }

    // ---- keyboard --------------------------------------------------------------------------------

    /// Root key handler: F-keys and Cmd/Ctrl+R, wherever the focus is inside the browser.
    pub(super) fn on_root_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let mods = mods_of(&event.keystroke.modifiers);
        if self.overlay_open() {
            // A dialog owns the keyboard: no command key reaches the panels, the F-keys or reload behind it.
            // Typed text is left alone, so it still reaches the dialog's text field.
            if event.keystroke.key_char.is_none() || mods.cmd_or_ctrl {
                cx.stop_propagation();
            }
            return;
        }
        if key == "escape" && self.drag_escape(cx) {
            return cx.stop_propagation();
        }
        let reload = reload_key_action(KeyInput { key, cmd_or_ctrl: mods.cmd_or_ctrl, shift: mods.shift, alt: mods.alt }, &self.gate(), &self.store.snapshot());
        match reload {
            KeyAction::Reload(side) => {
                let store = self.store.clone();
                cx.spawn(async move |_, _| store.reload_panel(side, false).await).detach();
                cx.stop_propagation();
                return;
            }
            KeyAction::Swallow => return cx.stop_propagation(),
            KeyAction::Ignore => {}
        }
        if mods.cmd_or_ctrl || mods.alt || mods.shift || self.menu.is_some() {
            return;
        }
        if let Some(op) = op_for_key(key) {
            if event.is_held {
                return cx.stop_propagation(); // a held F-key never re-runs (or re-opens) an operation
            }
            let can = op != BrowserOp::Presign || self.can_presign();
            if can {
                self.run_op(op, cx);
            }
            cx.stop_propagation();
        }
    }

    pub(super) fn can_presign(&self) -> bool {
        self.store.read(|state| crate::browse::ops_targets::presign_selection(state.panel(state.active)).is_some())
    }

    pub(super) fn on_panel_key(&mut self, side: Side, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let mods = mods_of(&event.keystroke.modifiers);
        if key == "escape" && self.drag_escape(cx) {
            return cx.stop_propagation();
        }
        if self.ui[side_ix(side)].path.is_some() {
            return self.on_path_key(side, key, mods, window, cx);
        }
        if !self.ui[side_ix(side)].focus.is_focused(window) {
            return;
        }
        let Some(cmd) = panel_cmd(key, event.keystroke.key_char.as_deref(), mods) else { return };
        cx.stop_propagation();
        if event.is_held && matches!(cmd, PanelCmd::Open | PanelCmd::Pattern(_)) {
            return;
        }
        self.run_cmd(side, cmd, window, cx);
    }

    /// Scrolls the least that shows `row`: nothing when it is fully visible, else it lands at the nearest edge.
    fn keep_in_view(&mut self, side: Side, row: usize) {
        let ui = &self.ui[side_ix(side)];
        let scrolled = -px_f(ui.scroll.0.borrow().base_handle.offset().y);
        match scroll_edge_for(row, scrolled, px_f(ui.list_bounds.get().size.height), ROW_PX) {
            Some(ScrollEdge::Top) => ui.scroll.scroll_to_item(row, ScrollStrategy::Top),
            Some(ScrollEdge::Bottom) => ui.scroll.scroll_to_item(row, ScrollStrategy::Bottom),
            None => {}
        }
    }

    /// Tab / Shift+Tab with the panel focused (an open path field keeps Tab for itself).
    pub(super) fn on_switch_panel(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        if !self.ui[side_ix(side)].focus.is_focused(window) {
            return cx.propagate();
        }
        self.run_cmd(side, PanelCmd::SwitchPanel, window, cx);
    }

    fn run_cmd(&mut self, side: Side, cmd: PanelCmd, window: &mut Window, cx: &mut Context<Self>) {
        let store = self.store.clone();
        match cmd {
            PanelCmd::Move { to, extend } => {
                let page = page_rows(px_f(self.ui[side_ix(side)].list_bounds.get().size.height), ROW_PX);
                let (cursor, rows) = store.read(|state| (state.panel(side).cursor, state.panel(side).row_count()));
                let target = move_target(to, cursor, rows, page);
                store.update(|state| if extend { state.extend_selection(side, target) } else { state.set_cursor(side, target as i64) });
                self.keep_in_view(side, target);
            }
            PanelCmd::Open => {
                let row = store.read(|state| state.panel(side).row_at(state.panel(side).cursor));
                match row {
                    Some(row) if !row.is_up && !row.entry.is_dir => self.run_op(BrowserOp::View, cx),
                    Some(_) => {
                        let index = store.read(|state| state.panel(side).cursor);
                        cx.spawn(async move |_, _| store.open_row_at(side, index).await).detach();
                    }
                    None => {}
                }
            }
            PanelCmd::Up => {
                cx.spawn(async move |_, _| store.go_up(side).await).detach();
            }
            PanelCmd::MarkAndNext => {
                store.update(|state| {
                    let cursor = state.panel(side).cursor;
                    if let Some(name) = state.panel(side).row_name(cursor).filter(|name| *name != "..").map(str::to_string) {
                        state.toggle_mark(side, &name);
                    }
                    state.set_cursor(side, cursor as i64 + 1);
                });
                let cursor = store.read(|state| state.panel(side).cursor);
                self.keep_in_view(side, cursor);
            }
            PanelCmd::InvertSelection => store.update(|state| state.invert_selection(side)),
            PanelCmd::MarkAll => store.update(|state| state.mark_all(side)),
            PanelCmd::ClearMarks => store.update(|state| state.clear_marks(side)),
            PanelCmd::Pattern(mode) => {
                let text = self.actions.run(BrowserOp::SelectPattern(mode), side);
                self.say(text, cx);
            }
            PanelCmd::SwitchPanel => {
                let other = side.other();
                store.update(|state| state.set_active(other));
                window.focus(&self.ui[side_ix(other)].focus);
            }
            PanelCmd::EditPath => self.start_path_edit(side, window, cx),
            PanelCmd::ContextMenu => {
                let list = self.ui[side_ix(side)].list_bounds.get();
                let cursor = store.read(|state| state.panel(side).cursor);
                let top = self.ui[side_ix(side)].scroll.0.borrow().base_handle.offset().y;
                let at = point(list.origin.x + px(ROW_PX as f32), list.origin.y + px(((cursor + 1) as f64 * ROW_PX) as f32) + top);
                self.open_menu(side, Some(cursor), at, window, cx);
            }
        }
        cx.notify();
    }

    // ---- mouse on rows ---------------------------------------------------------------------------

    pub(super) fn on_row_down(&mut self, side: Side, index: usize, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        self.close_popups(cx);
        window.focus(&self.ui[side_ix(side)].focus);
        let store = self.store.clone();
        store.update(|state| state.set_active(side));
        if event.button == gpui::MouseButton::Right {
            return self.open_menu(side, Some(index), event.position, window, cx);
        }
        let mods = mods_of(&event.modifiers);
        self.pending_click = None;
        if mods.shift {
            store.update(|state| state.extend_selection(side, index));
        } else if mods.cmd_or_ctrl {
            store.update(|state| state.toggle_at(side, index));
        } else if event.click_count < 2 && store.read(|state| state.panel(side).row_name(index).is_some_and(|name| state.panel(side).marked.len() > 1 && state.panel(side).marked.contains(name))) {
            self.pending_click = Some((side, index));
        } else {
            store.update(|state| state.select_only(side, index));
        }
        if !mods.shift && !mods.cmd_or_ctrl {
            self.drag_press(side, index, event);
        }
        if event.click_count >= 2 && !mods.shift && !mods.cmd_or_ctrl {
            let row = store.read(|state| state.panel(side).row_at(index));
            match row {
                Some(row) if !row.is_up && !row.entry.is_dir => self.run_op(BrowserOp::View, cx),
                Some(_) => {
                    cx.spawn(async move |_, _| store.open_row_at(side, index).await).detach();
                }
                None => {}
            }
        }
        cx.notify();
    }

    /// Mouse down on the list outside any row: right-click = empty menu, left = start a rubber band.
    pub(super) fn on_list_down(&mut self, side: Side, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.close_popups(cx);
        window.focus(&self.ui[side_ix(side)].focus);
        self.store.update(|state| state.set_active(side));
        if event.button == gpui::MouseButton::Right {
            return self.open_menu(side, None, event.position, window, cx);
        }
        let ui = &self.ui[side_ix(side)];
        let list = ui.list_bounds.get();
        let scroll_top = -px_f(ui.scroll.0.borrow().base_handle.offset().y);
        let start = (px_f(event.position.x), to_content_y(px_f(event.position.y), px_f(list.origin.y), scroll_top));
        let additive = event.modifiers.secondary() || event.modifiers.shift;
        let base = if additive { self.store.read(|state| state.panel(side).marked.clone()) } else { Marks::new() };
        self.drag = Drag::Band { side, start, base, additive, moved: false, cur: start };
        cx.notify();
    }

    pub(super) fn on_mouse_move(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.drag_move(event, window, cx) {
            return;
        }
        if cx.has_active_drag() && event.pressed_button == Some(gpui::MouseButton::Left) {
            return self.os_drag_hover(event.position, cx);
        }
        if event.pressed_button != Some(gpui::MouseButton::Left) {
            if !matches!(self.drag, Drag::None) {
                self.end_drag(cx);
            }
            return;
        }
        let x = px_f(event.position.x);
        let y = px_f(event.position.y);
        match &mut self.drag {
            Drag::None => {}
            Drag::Split { grab } => {
                let grid = self.grid.get();
                let ratio = ratio_from_pointer(x - *grab, px_f(grid.origin.x), px_f(grid.size.width));
                self.store.preview_split_ratio(ratio);
            }
            Drag::Col { side, col, x0, w0 } => {
                let (side, col) = (*side, *col);
                self.store.preview_column_width(side, col, dragged_column_width(*w0, *x0, x));
            }
            Drag::Band { side, start, base, moved, cur, .. } => {
                let side = *side;
                let ui = &self.ui[side_ix(side)];
                let list = ui.list_bounds.get();
                if !*moved && !exceeds_threshold((start.0, to_screen_y(start.1, &ui.scroll, &list)), (x, y)) {
                    return;
                }
                *moved = true;
                let step = auto_scroll_step(y, Edges { top: px_f(list.origin.y), bottom: px_f(list.origin.y + list.size.height) });
                if step != 0.0 {
                    let handle = ui.scroll.0.borrow().base_handle.clone();
                    let rows = self.store.read(|state| state.panel(side).row_count()) as f64;
                    let max = (rows * ROW_PX - px_f(list.size.height)).max(0.0);
                    let top = (-px_f(handle.offset().y) + step).clamp(0.0, max);
                    handle.set_offset(point(handle.offset().x, px(-(top as f32))));
                }
                let scroll_top = -px_f(ui.scroll.0.borrow().base_handle.offset().y);
                let content_y = to_content_y(y, px_f(list.origin.y), scroll_top);
                *cur = (x, content_y);
                let marks = self.store.read(|state| {
                    // Only the rows the band touches are visited; no copy of the whole listing per mouse move.
                    let panel = state.panel(side);
                    let mut marks = base.clone();
                    if let Some(hit) = band_rows(start.1, content_y, ROW_PX, panel.row_count()) {
                        marks.extend((hit.first..=hit.last).filter_map(|index| panel.row_name(index)).filter(|name| *name != "..").map(str::to_string));
                    }
                    marks
                });
                self.store.update(|state| state.set_marks(side, marks, false));
            }
        }
        cx.notify();
    }

    pub(super) fn end_drag(&mut self, cx: &mut Context<Self>) {
        self.os_hover = None;
        if let Drag::Band { side, moved, additive, .. } = &self.drag {
            let (side, moved, additive) = (*side, *moved, *additive);
            match release_action(moved, additive) {
                BandRelease::Commit => {
                    let marks = self.store.read(|state| state.panel(side).marked.clone());
                    self.store.update(|state| state.set_marks(side, marks, true));
                }
                BandRelease::ClearMarks => self.store.update(|state| state.clear_marks(side)),
                BandRelease::Nothing => {}
            }
        }
        if matches!(self.drag, Drag::Split { .. } | Drag::Col { .. }) {
            self.store.commit_layout();
        }
        self.drag = Drag::None;
        cx.notify();
    }

    // ---- splitter and column resizers ------------------------------------------------------------

    pub(super) fn on_split_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.split_focus);
        if event.click_count >= 2 {
            self.store.set_split_ratio(DEFAULT_RATIO);
        } else {
            let center = self.split_bounds.get().center();
            self.drag = Drag::Split { grab: px_f(event.position.x) - px_f(center.x) };
        }
        cx.stop_propagation();
        cx.notify();
    }

    pub(super) fn on_split_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let Some(resize) = split_key(event.keystroke.key.as_str(), event.keystroke.modifiers.shift) else { return };
        let ratio = match resize {
            Resize::Reset => DEFAULT_RATIO,
            Resize::By(delta) => step_ratio(self.store.read(|state| state.split_ratio), delta, px_f(self.grid.get().size.width) - SPLITTER_PX),
        };
        self.store.set_split_ratio(ratio);
        cx.stop_propagation();
        cx.notify();
    }

    pub(super) fn on_col_down(&mut self, side: Side, col: ColumnKey, col_ix: usize, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.ui[side_ix(side)].col_focus[col_ix]);
        if event.click_count >= 2 {
            self.store.reset_column_width(side, col);
        } else {
            let w0 = self.store.read(|state| state.column_widths.side(side).get(col));
            self.drag = Drag::Col { side, col, x0: px_f(event.position.x), w0 };
        }
        cx.stop_propagation();
        cx.notify();
    }

    pub(super) fn on_col_key(&mut self, side: Side, col: ColumnKey, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let Some(resize) = column_key(event.keystroke.key.as_str(), event.keystroke.modifiers.shift) else { return };
        match resize {
            Resize::Reset => self.store.reset_column_width(side, col),
            Resize::By(delta) => {
                let width = self.store.read(|state| state.column_widths.side(side).get(col));
                self.store.set_column_width(side, col, step_width(col, width, delta));
            }
        }
        cx.stop_propagation();
        cx.notify();
    }

    // ---- path field --------------------------------------------------------------------------------

    pub(super) fn start_path_edit(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.store.read(|state| edit_text(state.panel(side)));
        let input = cx.new(|cx| InputState::new(window, cx).default_value(text));
        let sub = cx.subscribe_in(&input, window, move |this, _input, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => this.submit_path(side, None, window, cx),
            InputEvent::Blur => this.cancel_path(side, false, window, cx),
            _ => {}
        });
        let change = cx.subscribe_in(&input, window, move |this, _input, event: &InputEvent, _window, cx| {
            if matches!(event, InputEvent::Change) {
                if let Some(edit) = this.ui[side_ix(side)].path.as_mut() {
                    edit.error.clear();
                    edit.highlight = None;
                    cx.notify();
                }
            }
        });
        let recents = self.store.recents_for(side);
        self.ui[side_ix(side)].path = Some(PathEdit { input: input.clone(), recents, highlight: None, error: String::new(), _subs: vec![sub, change] });
        input.update(cx, |state, cx| state.focus(window, cx));
        // The input only exists in the dispatch tree once a frame has drawn it, so selecting right now finds
        // nothing to act on. A task runs after the current update (and its draw); the nested next-frame
        // callback covers a platform that runs tasks before the frame. Selecting twice is harmless.
        cx.spawn_in(window, async move |_, cx| {
            let _ = cx.update(|window, cx| window.dispatch_action(Box::new(SelectAll), cx));
        })
        .detach();
        window.on_next_frame(|window, _| window.on_next_frame(|window, cx| window.dispatch_action(Box::new(SelectAll), cx)));
        cx.notify();
    }

    fn cancel_path(&mut self, side: Side, refocus: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.ui[side_ix(side)].path.take().is_some() && refocus {
            window.focus(&self.ui[side_ix(side)].focus);
        }
        cx.notify();
    }

    fn on_path_key(&mut self, side: Side, key: &str, mods: Mods, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = self.ui[side_ix(side)].path.as_mut() else { return };
        match key {
            "escape" => self.cancel_path(side, true, window, cx),
            "up" | "down" => {
                if let Some(next) = recents_nav(edit.highlight, edit.recents.len(), key) {
                    edit.highlight = next;
                }
            }
            "l" if mods.cmd_or_ctrl => window.dispatch_action(Box::new(SelectAll), cx),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    pub(super) fn submit_path(&mut self, side: Side, picked: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = self.ui[side_ix(side)].path.as_ref() else { return };
        let text = match picked.or(edit.highlight) {
            Some(index) => edit.recents.get(index).cloned().unwrap_or_default(),
            None => edit.input.read(cx).value().to_string(),
        };
        let store = self.store.clone();
        cx.spawn_in(window, async move |this, cx| {
            let message = store.go_to_location(side, &text).await;
            let _ = this.update_in(cx, |view, window, cx| {
                if message.is_empty() {
                    view.cancel_path(side, true, window, cx);
                } else if let Some(edit) = view.ui[side_ix(side)].path.as_mut() {
                    edit.error = message;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    // ---- popups ------------------------------------------------------------------------------------

    /// The entries of the source selector: Local, then the buckets of the current profile.
    pub(super) fn source_options(&self) -> Vec<(String, Option<PanelSource>)> {
        let mut options: Vec<(String, Option<PanelSource>)> = vec![("Local".into(), Some(PanelSource::Local))];
        options.extend(self.store.read(|state| state.buckets.clone()).into_iter().map(|bucket| (bucket.clone(), Some(PanelSource::Bucket(bucket)))));
        options
    }

    pub(super) fn toggle_source_popup(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        if self.source_popup == Some(side) {
            return self.close_source(window, cx);
        }
        let current = self.store.read(|state| state.panel(side).source.clone());
        self.source_active = self.source_options().iter().position(|(_, source)| *source == current).unwrap_or(0);
        self.source_popup = Some(side);
        window.focus(&self.source_focus);
        cx.notify();
    }

    pub(super) fn close_source(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(side) = self.source_popup.take() {
            window.focus(&self.ui[side_ix(side)].focus);
            cx.notify();
        }
    }

    pub(super) fn on_source_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(side) = self.source_popup else { return };
        cx.stop_propagation();
        let key = event.keystroke.key.as_str();
        match key {
            "escape" => self.close_source(window, cx),
            "enter" | "space" => {
                if let Some((_, source)) = self.source_options().get(self.source_active).cloned() {
                    self.pick_source(side, source, window, cx);
                }
            }
            _ => {
                let enabled = vec![true; self.source_options().len()];
                if let Some(next) = menu_nav(Some(self.source_active), &enabled, key) {
                    self.source_active = next;
                    cx.notify();
                }
            }
        }
    }

    pub(super) fn close_popups(&mut self, cx: &mut Context<Self>) {
        if self.source_popup.take().is_some() {
            cx.notify();
        }
    }

    pub(super) fn pick_source(&mut self, side: Side, source: Option<PanelSource>, window: &mut Window, cx: &mut Context<Self>) {
        self.source_popup = None;
        let store = self.store.clone();
        cx.spawn(async move |_, _| store.open_source(side, source).await).detach();
        window.focus(&self.ui[side_ix(side)].focus);
        cx.notify();
    }

    pub(super) fn open_menu(&mut self, side: Side, index: Option<usize>, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let (x, y) = (px_f(at.x), px_f(at.y));
        let ctx = &mut self.ctx;
        self.store.update(|state| match index {
            Some(index) => ctx.open_row_menu(state, false, side, index, x, y),
            None => ctx.open_empty_menu(state, false, side, x, y),
        });
        let Some(open) = self.ctx.menu.clone() else { return };
        let items = self.store.read(|state| build_menu_items(state, open.side, open.kind));
        let enabled: Vec<bool> = items.iter().map(|item| item.enabled).collect();
        let viewport = window.viewport_size();
        let (cx_x, cx_y) = clamp_menu_position(open.x, open.y, menu_size(items.len()), MenuSize { width: px_f(viewport.width), height: px_f(viewport.height) });
        let active = menu_nav(None, &enabled, "down");
        let focus = cx.focus_handle();
        window.focus(&focus);
        self.menu = Some(MenuUi { open, items, active, focus, pos: (cx_x as f32, cx_y as f32) });
        cx.notify();
    }

    pub(super) fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(menu) = self.menu.take() {
            self.ctx.close();
            window.focus(&self.ui[side_ix(menu.open.side)].focus);
            cx.notify();
        }
    }

    pub(super) fn on_menu_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let key = event.keystroke.key.as_str();
        let Some(menu) = self.menu.as_mut() else { return };
        match key {
            "escape" | "tab" => self.close_menu(window, cx),
            "enter" | "space" => {
                if let Some(index) = menu.active {
                    self.run_menu_item(index, window, cx);
                }
            }
            _ => {
                let enabled: Vec<bool> = menu.items.iter().map(|item| item.enabled).collect();
                if let Some(next) = menu_nav(menu.active, &enabled, key) {
                    menu.active = Some(next);
                    cx.notify();
                }
            }
        }
    }

    pub(super) fn run_menu_item(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.menu.as_ref().and_then(|menu| menu.items.get(index).cloned()) else { return };
        if !item.enabled {
            return;
        }
        self.close_menu(window, cx);
        let side = item.side;
        let store = self.store.clone();
        if store.update(|state| run_selection_action(state, side, &item.action)) {
            return;
        }
        match &item.action {
            MenuAction::Open { index } => {
                let index = *index;
                cx.spawn(async move |_, _| store.open_row_at(side, index).await).detach();
            }
            MenuAction::Refresh => {
                cx.spawn(async move |_, _| store.reload_panel(side, false).await).detach();
            }
            action => {
                if let Some(op) = op_for_menu(action) {
                    let text = self.actions.run(op, side);
                    self.say(text, cx);
                }
            }
        }
    }
}

/// Screen y of a content y (the band start follows the scrolling list).
fn to_screen_y(content_y: f64, scroll: &UniformListScrollHandle, list: &Bounds<Pixels>) -> f64 {
    content_y + px_f(list.origin.y) - (-px_f(scroll.0.borrow().base_handle.offset().y))
}

impl Focusable for BrowserView {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.ui[0].focus.clone()
    }
}

/// Runs two futures to completion together (the local restore and the bucket list).
async fn futures_join<A: Future, B: Future>(a: A, b: B) -> (A::Output, B::Output) {
    tokio::join!(a, b)
}

impl Render for BrowserView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_lists(cx);
        let ratio = self.store.read(|state| state.split_ratio);
        let left = self.panel(Side::Left, ratio, window, cx);
        let right = self.panel(Side::Right, 1.0 - ratio, window, cx);
        let splitter = self.splitter(window, cx);
        let panels = h_flex().relative().flex_1().min_h_0().child(crate::browser::popup::track(&self.grid)).child(left).child(splitter).child(right);
        let mut root = v_flex()
            .size_full()
            .px(px(12.))
            .py(px(8.))
            .gap(px(8.))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.on_root_key(event, window, cx)))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| this.on_mouse_move(event, window, cx)))
            .on_mouse_up(gpui::MouseButton::Left, cx.listener(|this, event: &MouseUpEvent, _, cx| {
                this.drag_release(event, cx);
                this.end_drag(cx);
            }))
            .on_mouse_up_out(gpui::MouseButton::Left, cx.listener(|this, event: &MouseUpEvent, _, cx| {
                this.drag_release(event, cx);
                this.end_drag(cx);
            }))
            .on_modifiers_changed(cx.listener(|this, event: &gpui::ModifiersChangedEvent, window, cx| {
                if this.ops.drag().view().active {
                    this.drag_shift(event.modifiers.shift, window, cx);
                }
            }))
            .on_drop(cx.listener(|this, paths: &gpui::ExternalPaths, window, cx| {
                let paths = paths.paths().iter().map(|path| path.to_string_lossy().to_string()).collect();
                this.on_os_drop(paths, window.mouse_position(), cx);
            }))
            .child(panels)
            .child(self.queue_view(window, cx))
            .child(self.fkey_bar(cx))
            .child(self.hint_line(cx));
        if let Some(popup) = self.source_popup_view(window, cx) {
            root = root.child(popup);
        }
        if let Some(popup) = self.path_popup_view(cx) {
            root = root.child(popup);
        }
        if let Some(menu) = self.menu_view(cx) {
            root = root.child(menu);
        }
        if let Some(dialog) = self.dialog_view(window, cx) {
            root = root.child(dialog);
        }
        let viewer_open = self.ops.viewer.is_open();
        if viewer_open {
            root = root.child(self.viewer_view.clone());
        }
        let presign_open = self.ops.presign.is_open();
        if presign_open {
            root = root.child(self.presign_view.clone());
        }
        if self.overlay_was_open && !viewer_open && !presign_open {
            // closed: the keyboard goes back to the panel the file came from, the widgets let go of the text
            self.viewer_view.update(cx, |view, _| view.reset());
            self.presign_view.update(cx, |view, _| view.reset());
            self.focus_active(window, cx);
        }
        self.overlay_was_open = viewer_open || presign_open;
        self.settle_exit(viewer_open, cx);
        if let Some(ghost) = self.drag_ghost(cx) {
            root = root.child(ghost);
        }
        if let Some(toast) = self.toast_view(cx) {
            root = root.child(toast);
        }
        root
    }
}

#[cfg(test)]
#[path = "browser_view_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "ops_view_tests.rs"]
mod ops_tests;
#[cfg(test)]
#[path = "viewer_view_tests.rs"]
mod viewer_tests;
