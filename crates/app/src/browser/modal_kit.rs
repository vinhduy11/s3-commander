//! Pieces the overlay dialogs of phase 5b share (viewer and its questions, presigned URLs, About): the focus
//! trap (Tab and Shift+Tab stay inside), a registry of focus handles by id, the dialog box and toggle and
//! segmented controls that own a focus handle so the keyboard reaches them.

use std::collections::HashMap;

use gpui::prelude::FluentBuilder;
use gpui::{App, Div, FocusHandle, FontWeight, InteractiveElement, ParentElement, SharedString, Stateful, Styled, Window, div, px};
use gpui_component::{h_flex, v_flex};

use crate::icons::{Icon, icon};
use crate::theme::{color, current, scale, shadow_color};
use crate::ui::focus_ring;

/// Focus handles of one overlay's controls, made on first use and kept by id.
#[derive(Default)]
pub struct Handles(HashMap<String, FocusHandle>);

impl Handles {
    pub fn get(&mut self, id: &str, cx: &mut App) -> FocusHandle {
        self.0.entry(id.to_string()).or_insert_with(|| cx.focus_handle().tab_stop(true)).clone()
    }

    #[cfg(test)]
    pub fn get_for_test(&self, id: &str) -> Option<FocusHandle> {
        self.0.get(id).cloned()
    }
}

/// Moves the focus to the next (or previous) of `stops`, wrapping around at both ends; from outside the list
/// it enters at the first (last).
pub fn trap_tab(stops: &[FocusHandle], backwards: bool, window: &mut Window, cx: &App) {
    if stops.is_empty() {
        return;
    }
    let at = stops.iter().position(|handle| handle.contains_focused(window, cx));
    let next = match (at, backwards) {
        (Some(0) | None, true) => stops.len() - 1,
        (Some(at), true) => at - 1,
        (Some(at), false) => (at + 1) % stops.len(),
        (None, false) => 0,
    };
    window.focus(&stops[next]);
}

/// The dialog box (`.modal`): surface, hairline border, 12px radius, modal shadow.
pub fn modal_box(width: f32, cx: &App) -> Div {
    let p = current(cx);
    v_flex()
        .w(px(width))
        .max_w_full()
        .max_h_full()
        .gap(px(scale::SP_3))
        .p(px(scale::SP_4))
        .bg(color(p.surface))
        .border_1()
        .border_color(color(p.line))
        .rounded(px(scale::RADIUS_LG))
        .shadow(vec![gpui::BoxShadow { color: shadow_color(cx), offset: gpui::point(px(0.), px(8.)), blur_radius: px(24.), spread_radius: px(0.) }])
}

pub fn modal_title(text: impl Into<SharedString>) -> Div {
    div().text_size(px(scale::TEXT_LG)).font_weight(FontWeight::SEMIBOLD).child(text.into())
}

/// A check box with a label (`label.check`): a 16px box that fills with the accent when on. The caller adds `on_click`.
pub fn toggle(id: impl Into<gpui::ElementId>, label: impl Into<SharedString>, on: bool, handle: &FocusHandle, cx: &App) -> Stateful<Div> {
    let p = current(cx);
    let id = id.into();
    let selector = id.to_string();
    let mark = h_flex().size(px(16.)).flex_none().items_center().justify_center().rounded(px(4.)).border_1().border_color(color(if on { p.accent } else { p.muted })).bg(color(if on { p.accent } else { p.surface })).when(on, |this| this.child(icon(Icon::Check, 12., color(p.accent_fg))));
    h_flex()
        .id(id)
        .debug_selector(|| selector)
        .track_focus(handle)
        .h(px(scale::CONTROL_H))
        .px(px(scale::SP_1))
        .gap(px(scale::SP_2))
        .items_center()
        .rounded(px(scale::RADIUS))
        .text_size(px(scale::TEXT_SM))
        .text_color(color(p.fg))
        .cursor_pointer()
        .child(mark)
        .child(label.into())
        .focus(move |this| focus_ring(this, *p))
}

/// One option of a segmented group with a focus handle (`ui::segment` has none).
pub fn segment_option(id: impl Into<gpui::ElementId>, label: impl Into<SharedString>, selected: bool, handle: &FocusHandle, cx: &App) -> Stateful<Div> {
    let p = current(cx);
    crate::ui::segment(id, label, selected, cx).flex_none().px(px(scale::SP_2)).track_focus(handle).focus(move |this| focus_ring(this, *p))
}
