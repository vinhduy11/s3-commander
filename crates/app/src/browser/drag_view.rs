//! Drag and drop between the panels (`drag_drop_view.tsx`) and from the OS file manager (`os_drop.ts`):
//! the views feed the pointer to `ops.drag` (`DragController`), ask what lies under it, draw the ghost and
//! the drop cues, run the drop through `OpsFlow::start_transfer_of` and keep the lists scrolling while the
//! pointer rests near an edge. The rules live in `browse::drag_drop*` and `browse::os_drop`.

use std::time::Duration;

use gpui::{AnyElement, Context, FontWeight, InteractiveElement, IntoElement, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point, Styled, Window, anchored, deferred, div, point, px};
use gpui_component::v_flex;

use crate::browse::drag_drop::{DragView, DropAction, DropCue, DropHighlight, Hover, drop_highlight};
use crate::browse::drag_drop_logic::{Edges, HitTarget, HitTester, Point as LogicPoint};
use crate::browse::os_drop::os_hover;
use crate::browse::types::Side;
use crate::browser::browser_view::{BrowserView, side_ix};
use crate::browser::geometry::ROW_PX;
use crate::theme::{Palette, color, current, scale, shadow_color};

/// What is under the pointer, worked out before the controller runs (the controller reads the store, so
/// it must not be asked to look rows up while it holds the store).
pub(super) struct FixedHit(pub Option<HitTarget>);

impl HitTester for FixedHit {
    fn hit(&self, _x: f64, _y: f64) -> Option<HitTarget> {
        self.0.clone()
    }
}

fn f(value: Pixels) -> f64 {
    f32::from(value) as f64
}

pub fn cue_colors(cue: DropCue, p: &Palette) -> (u32, u32) {
    match cue {
        DropCue::Copy => (p.accent, p.accent_soft),
        DropCue::Move => (p.mark, p.warn_soft),
        DropCue::Refused => (p.danger, p.danger_soft),
    }
}

impl BrowserView {
    /// The panel, folder row or file row at a window position (logical pixels); `None` outside both panels.
    pub(super) fn hit_at(&self, at: Point<Pixels>) -> Option<HitTarget> {
        for side in Side::BOTH {
            let ui = &self.ui[side_ix(side)];
            if !ui.panel_bounds.get().contains(&at) {
                continue;
            }
            let list = ui.list_bounds.get();
            if !list.contains(&at) {
                return Some(HitTarget::body(side));
            }
            let scrolled = -f(ui.scroll.0.borrow().base_handle.offset().y);
            let y = f(at.y) - f(list.origin.y) + scrolled;
            let row = (y >= 0.0).then(|| self.store.read(|state| state.panel(side).row_at((y / ROW_PX) as usize))).flatten();
            return Some(match row {
                Some(row) if row.is_up => HitTarget::up(side),
                Some(row) => HitTarget::row(side, row.name(), row.entry.is_dir),
                None => HitTarget::body(side),
            });
        }
        None
    }

    /// A button went down on a row: it may become a drag.
    pub(super) fn drag_press(&mut self, side: Side, index: usize, event: &MouseDownEvent) {
        let name = self.store.read(|state| state.panel(side).row_name(index).map(str::to_string));
        if let Some(name) = name {
            self.ops.drag().press_row(side, &name, f(event.position.x), f(event.position.y), 0, self.overlay_open());
        }
    }

    /// The pointer moved with the button down; true while a press is being tracked.
    pub(super) fn drag_move(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.ops.drag().is_pressed() {
            return false;
        }
        if event.pressed_button != Some(gpui::MouseButton::Left) {
            self.ops.drag().abort();
            cx.notify();
            return true;
        }
        let hit = FixedHit(self.hit_at(event.position));
        {
            let mut drag = self.ops.drag();
            self.store.read(|state| drag.pointer_move(f(event.position.x), f(event.position.y), event.modifiers.shift, state, &hit));
        }
        if self.ops.drag().view().active {
            self.start_autoscroll(window, cx);
        }
        cx.notify();
        true
    }

    /// Shift pressed or released mid-drag: the cue follows.
    pub(super) fn drag_shift(&mut self, shift: bool, window: &Window, cx: &mut Context<Self>) {
        let hit = FixedHit(self.hit_at(window.mouse_position()));
        {
            let mut drag = self.ops.drag();
            self.store.read(|state| drag.shift_changed(shift, state, &hit));
        }
        cx.notify();
    }

    /// The button went up: drop, refuse, or an ordinary click. True when a press was being tracked.
    pub(super) fn drag_release(&mut self, event: &MouseUpEvent, cx: &mut Context<Self>) -> bool {
        if !self.ops.drag().is_pressed() {
            return false;
        }
        let hit = FixedHit(self.hit_at(event.position));
        let release = {
            let mut drag = self.ops.drag();
            self.store.read(|state| drag.pointer_up(f(event.position.x), f(event.position.y), event.modifiers.shift, state, &hit))
        };
        // A click on a marked row among several only selects it now, so the marks survive a drag.
        if let Some((side, index)) = self.pending_click.take() {
            if !release.swallow_click {
                self.store.update(|state| state.select_only(side, index));
            }
        }
        match release.action {
            DropAction::Start { operation, mode } => {
                let flow = self.ops.flow.clone();
                cx.spawn(async move |_, _| flow.start_transfer_of(operation, mode).await).detach();
            }
            DropAction::Refused(message) => self.ops.toast.show(&message, false),
            DropAction::None => {}
        }
        cx.notify();
        true
    }

    /// Esc cancels a drag in progress; true when it did.
    pub(super) fn drag_escape(&mut self, cx: &mut Context<Self>) -> bool {
        let cancelled = self.ops.drag().escape();
        if cancelled {
            self.pending_click = None;
            cx.notify();
        }
        cancelled
    }

    /// Keeps a list scrolling while the pointer rests near its top or bottom edge during a drag.
    fn start_autoscroll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.autoscrolling {
            return;
        }
        self.autoscrolling = true;
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(30)).await;
                if !this.update_in(cx, |view, window, cx| view.autoscroll_step(window, cx)).unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    fn autoscroll_step(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.ops.drag().view().active {
            self.autoscrolling = false;
            return false;
        }
        let at = window.mouse_position();
        let hit = FixedHit(self.hit_at(at));
        let lists = |side: Side| {
            let bounds = self.ui[side_ix(side)].list_bounds.get();
            Some(Edges { top: f(bounds.origin.y), bottom: f(bounds.origin.y + bounds.size.height) })
        };
        let request = self.ops.drag().scroll_request(&hit, &lists);
        if let Some((side, step)) = request {
            let ui = &self.ui[side_ix(side)];
            let handle = ui.scroll.0.borrow().base_handle.clone();
            let rows = self.store.read(|state| state.panel(side).row_count()) as f64;
            let max = (rows * ROW_PX - f(ui.list_bounds.get().size.height)).max(0.0);
            let top = (-f(handle.offset().y) + f64::from(step)).clamp(0.0, max);
            handle.set_offset(point(handle.offset().x, px(-(top as f32))));
            // The row under the pointer changed with the scroll.
            let hit = FixedHit(self.hit_at(at));
            let mut drag = self.ops.drag();
            self.store.read(|state| drag.pointer_move(f(at.x), f(at.y), window.modifiers().shift, state, &hit));
            drop(drag);
            cx.notify();
        }
        true
    }

    // ---- files dragged in from the OS file manager ------------------------------------------------------

    /// While an OS drag moves over the window: cue the panel or folder it would upload to.
    pub(super) fn os_drag_hover(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let hit = self.hit_at(at);
        let hover = self.store.read(|state| os_hover(state, hit.as_ref()));
        if hover != self.os_hover {
            self.os_hover = hover;
            cx.notify();
        }
    }

    /// The OS dropped files at `at` (gpui reports logical pixels, so no scale conversion is left to do).
    pub(super) fn on_os_drop(&mut self, paths: Vec<String>, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.os_hover = None;
        if self.overlay_open() {
            return cx.notify(); // nothing is dropped behind a dialog, the viewer or the presign dialog
        }
        let hit = FixedHit(self.hit_at(at));
        let (flow, toast) = (self.ops.flow.clone(), self.ops.toast.clone());
        cx.spawn(async move |_, _| {
            if let Some(message) = flow.handle_os_drop(paths, LogicPoint { x: f(at.x), y: f(at.y) }, 1.0, &hit).await {
                toast.show(&message, false);
            }
        })
        .detach();
        cx.notify();
    }

    // ---- drawing --------------------------------------------------------------------------------------

    /// What `side` highlights: the in-app drag's target, else the OS drag's.
    pub(super) fn highlight(&self, side: Side) -> DropHighlight {
        let view = self.ops.drag().view().clone();
        if view.active {
            return drop_highlight(&view, side);
        }
        match &self.os_hover {
            Some((hover, cue)) => drop_highlight(&DragView { hover: Some(Hover { side: hover.side, name: hover.name.clone() }), verdict: Some(*cue), ..DragView::default() }, side),
            None => DropHighlight::default(),
        }
    }

    /// `.drag-ghost`: the dragged name (or "N items") and the cue (Copy, Move, or why it is refused) at the pointer.
    pub(super) fn drag_ghost(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let view = self.ops.drag().view().clone();
        if !view.active {
            return None;
        }
        let p = *current(cx);
        let cue = view.verdict;
        let (edge, soft) = cue.map_or((p.accent, p.surface), |cue| cue_colors(cue, &p));
        let ghost = v_flex()
            .id("drag-ghost")
            .debug_selector(|| "drag-ghost".into())
            .gap(px(2.))
            .max_w(px(260.))
            .px(px(scale::SP_2))
            .py(px(4.))
            .bg(color(if cue == Some(DropCue::Refused) { soft } else { p.surface }))
            .border_1()
            .border_color(color(edge))
            .rounded(px(scale::RADIUS))
            .shadow(vec![gpui::BoxShadow { color: shadow_color(cx), offset: point(px(0.), px(8.)), blur_radius: px(24.), spread_radius: px(0.) }])
            .text_size(px(scale::TEXT_SM))
            .font_weight(FontWeight::SEMIBOLD)
            .child(div().overflow_x_hidden().whitespace_nowrap().text_ellipsis().child(view.label.clone()))
            .children(view.cue_text().map(|text| div().text_size(px(scale::TEXT_XS)).font_weight(FontWeight::BOLD).text_color(color(edge)).child(text.to_uppercase())));
        Some(deferred(anchored().position(point(px(view.x as f32 + 14.), px(view.y as f32 + 14.))).child(ghost)).with_priority(30).into_any_element())
    }
}
