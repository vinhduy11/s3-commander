//! Shared popup pieces: the surface of a menu / list popover, its items, a small chip button and the
//! bounds tracker that tells a view where an element ended up (popups are placed in window coordinates).

use std::cell::Cell;
use std::rc::Rc;

use gpui::{App, Bounds, Div, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement, Pixels, SharedString, Stateful, Styled, canvas, div, px};
use gpui_component::{h_flex, v_flex};

use crate::theme::{FONT_MONO, color, current, scale, shadow_color};

pub type BoundsCell = Rc<Cell<Bounds<Pixels>>>;

/// An absolutely positioned, invisible child that records the bounds of its (relative) parent every frame.
pub fn track(cell: &BoundsCell) -> impl IntoElement {
    let cell = cell.clone();
    canvas(move |bounds, _, _| cell.set(bounds), |_, _, _, _| {}).absolute().size_full()
}

/// `.ctx-menu` / `.path-recents`: surface, hairline border, 12px radius, modal shadow.
pub fn surface(cx: &App) -> Div {
    let p = current(cx);
    v_flex().gap(px(1.)).p(px(scale::SP_1)).bg(color(p.surface)).border_1().border_color(color(p.line)).rounded(px(scale::RADIUS_LG)).shadow(vec![gpui::BoxShadow { color: shadow_color(cx), offset: gpui::point(px(0.), px(8.)), blur_radius: px(24.), spread_radius: px(0.) }])
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ItemKind {
    Normal,
    Danger,
    Disabled,
}

/// One row of a popup. `selected`: the current choice (semibold); `active`: the keyboard highlight.
/// The caller adds the click handler (not for a disabled item).
pub fn item(id: impl Into<ElementId>, label: impl Into<SharedString>, key: Option<SharedString>, kind: ItemKind, selected: bool, active: bool, cx: &App) -> Stateful<Div> {
    let p = current(cx);
    let text = match kind {
        ItemKind::Danger => p.danger,
        ItemKind::Disabled => p.muted,
        ItemKind::Normal => p.fg,
    };
    let id = id.into();
    let selector = id.to_string();
    let mut row = h_flex()
        .id(id)
        .debug_selector(|| selector)
        .w_full()
        .min_h(px(26.))
        .px(px(scale::SP_2))
        .gap(px(scale::SP_4))
        .items_center()
        .justify_between()
        .rounded(px(scale::RADIUS))
        .text_size(px(scale::TEXT_MD))
        .text_color(color(text))
        .child(div().overflow_x_hidden().whitespace_nowrap().text_ellipsis().font_weight(if selected { FontWeight::SEMIBOLD } else { FontWeight::NORMAL }).child(label.into()));
    if let Some(key) = key {
        row = row.child(div().flex_none().font_family(FONT_MONO).text_size(px(scale::TEXT_XS)).font_weight(FontWeight::SEMIBOLD).text_color(color(p.muted)).child(key));
    }
    if kind == ItemKind::Disabled {
        return row.opacity(0.55).cursor_not_allowed();
    }
    let row = row.cursor_pointer().hover(move |this| this.bg(color(p.accent_soft)));
    if active { row.bg(color(p.accent_soft)) } else { row }
}

/// `.sort-hint button`: a 20px chip button (Load all). The caller adds the click handler.
pub fn chip(id: impl Into<ElementId>, label: impl Into<SharedString>, enabled: bool, cx: &App) -> Stateful<Div> {
    let p = current(cx);
    let base = h_flex().id(id).h(px(20.)).px(px(6.)).items_center().rounded(px(scale::RADIUS)).border_1().border_color(color(p.line)).bg(color(p.surface)).text_size(px(scale::TEXT_XS)).text_color(color(p.fg)).child(label.into());
    if enabled { base.cursor_pointer().hover(move |this| this.bg(color(p.surface_3))) } else { base.opacity(0.5) }
}
