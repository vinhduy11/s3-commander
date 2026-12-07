//! Small shared pieces that give every screen the same look as the former React frontend: buttons (secondary, primary,
//! danger, ghost), alert / notice / caution boxes, field text, card and brand mark. Colours come
//! from `theme::current`, so they follow light and dark.

use gpui::{App, Div, FontWeight, InteractiveElement, ParentElement, SharedString, Stateful, Styled, div, linear_color_stop, linear_gradient, px};
use gpui_component::input::{Input, InputState};
use gpui::Entity;
use gpui_component::button::{Button, ButtonCustomVariant, ButtonVariants};
use gpui_component::{Sizable, h_flex, v_flex};

use crate::icons::{Icon, icon};
use crate::theme::{color, current, scale, shadow_color};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Secondary,
    Primary,
    Danger,
    /// `button.danger-fill`: filled red, for a destructive confirm (permanent delete).
    DangerFill,
    #[allow(dead_code)]
    Ghost,
}

/// A button in one of the original variants: 28px high, 6px radius, hairline border.
pub fn button(id: impl Into<gpui::ElementId>, label: impl Into<SharedString>, kind: Kind, cx: &App) -> Button {
    let p = current(cx);
    let id = id.into();
    let selector = id.to_string();
    let base = Button::new(id).label(label).small().debug_selector(|| selector);
    match kind {
        Kind::Primary => base.primary(),
        Kind::Secondary => base.custom(ButtonCustomVariant::new(cx).color(color(p.surface)).foreground(color(p.fg)).border(color(p.line)).hover(color(p.surface_3)).active(color(p.line))),
        Kind::Danger => base.custom(ButtonCustomVariant::new(cx).color(color(p.surface)).foreground(color(p.danger)).border(color(p.line)).hover(color(p.danger_soft)).active(color(p.line))),
        Kind::DangerFill => base.custom(ButtonCustomVariant::new(cx).color(color(p.danger)).foreground(color(p.accent_fg)).border(color(p.danger)).hover(color(p.danger)).active(color(p.danger))),
        Kind::Ghost => base.ghost(),
    }
}

#[derive(Clone, Copy)]
pub enum Tone {
    /// `.alert`: danger text on danger-soft.
    Alert,
    /// `.notice`: ok text on surface.
    Notice,
    /// `.caution`: warn text on warn-soft.
    Caution,
}

/// Boxed message (`.alert`, `.notice`, `.caution`).
pub fn message(text: impl Into<SharedString>, tone: Tone, cx: &App) -> Div {
    let p = current(cx);
    let (fg, bg) = match tone {
        Tone::Alert => (p.danger, p.danger_soft),
        Tone::Notice => (p.ok, p.surface),
        Tone::Caution => (p.warn, p.warn_soft),
    };
    div().px(px(scale::SP_3)).py(px(scale::SP_2)).rounded(px(scale::RADIUS)).border_1().border_color(color(fg)).bg(color(bg)).text_color(color(fg)).text_size(px(scale::TEXT_SM)).child(text.into())
}

/// `.field-error`.
pub fn field_error(text: impl Into<SharedString>, cx: &App) -> Div {
    div().text_size(px(scale::TEXT_SM)).text_color(color(current(cx).danger)).child(text.into())
}

/// `.field-warning`: warn text on warn-soft.
pub fn field_warning(text: impl Into<SharedString>, cx: &App) -> Div {
    let p = current(cx);
    div().px(px(scale::SP_2)).py(px(scale::SP_1)).rounded(px(scale::RADIUS)).bg(color(p.warn_soft)).text_size(px(scale::TEXT_SM)).text_color(color(p.warn)).child(text.into())
}

/// `.field-hint` / `.muted` small text.
pub fn hint(text: impl Into<SharedString>, size: f32, cx: &App) -> Div {
    div().text_size(px(size)).text_color(color(current(cx).muted)).child(text.into())
}

/// Field label (`.transfer-grid label`).
pub fn label(text: impl Into<SharedString>, cx: &App) -> Div {
    div().text_size(px(scale::TEXT_SM)).font_weight(gpui::FontWeight::MEDIUM).text_color(color(current(cx).muted)).child(text.into())
}

/// `.form`, `.profile-list`: the same surface without the shadow.
pub fn panel(cx: &App) -> Div {
    let p = current(cx);
    v_flex().bg(color(p.surface)).border_1().border_color(color(p.line)).rounded(px(scale::RADIUS_LG))
}

/// The keyboard focus ring: a 2px accent outline, drawn as a spread-only shadow so it takes no layout space.
pub fn focus_ring(style: gpui::StyleRefinement, p: crate::theme::Palette) -> gpui::StyleRefinement {
    style.shadow(vec![gpui::BoxShadow { color: color(p.accent), offset: gpui::point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: px(2.) }])
}

/// `.card` / popover surface: surface fill, hairline border, 12px radius, soft shadow.
pub fn card(cx: &App) -> Div {
    let p = current(cx);
    v_flex().bg(color(p.surface)).border_1().border_color(color(p.line)).rounded(px(scale::RADIUS_LG)).shadow(vec![gpui::BoxShadow { color: shadow_color(cx), offset: gpui::point(px(0.), px(10.)), blur_radius: px(30.), spread_radius: px(0.) }])
}

/// `.brand-mark`: accent gradient rounded square with a white key.
pub fn brand_mark(size: f32, cx: &App) -> Div {
    let p = current(cx);
    // color-mix(in srgb, accent 70%, black)
    let darker = |shift: u32| (((p.accent >> shift) & 0xff) as f32 * 0.7) as u32;
    let (from, to) = (color(p.accent), color(darker(16) << 16 | darker(8) << 8 | darker(0)));
    h_flex()
        .size(px(size))
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(size * 0.27))
        .bg(linear_gradient(145., linear_color_stop(from, 0.), linear_color_stop(to, 1.)))
        .child(icon(Icon::Key, size * 0.64, color(p.accent_fg)))
}

/// Text input on a surface (gpui-component fills inputs with the page background).
pub fn input(state: &Entity<InputState>, cx: &App) -> Input {
    Input::new(state).bg(color(current(cx).surface))
}

/// Adds a tintable icon to a button (settings gear, lock, chevrons).
pub fn with_icon(button: Button, icon: Icon) -> Button {
    button.icon(gpui_component::Icon::empty().path(icon.path()))
}

/// `.segmented`: a pill group on surface-2 holding `segment`s.
pub fn segmented(cx: &App) -> Div {
    let p = current(cx);
    h_flex().gap(px(1.)).p(px(2.)).bg(color(p.surface_2)).border_1().border_color(color(p.line_soft)).rounded(px(scale::RADIUS))
}

/// One option of a `segmented` group; the selected one is lifted with an accent ring. The caller adds `on_click`.
pub fn segment(id: impl Into<gpui::ElementId>, text: impl Into<SharedString>, selected: bool, cx: &App) -> Stateful<Div> {
    let p = current(cx);
    let id = id.into();
    let selector = id.to_string();
    let base = div()
        .id(id)
        .debug_selector(|| selector)
        .flex_1()
        .h(px(26.))
        .px(px(scale::SP_1))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(scale::RADIUS))
        .text_size(px(scale::TEXT_SM))
        .whitespace_nowrap()
        .cursor_pointer()
        .child(text.into());
    if selected {
        base.bg(color(p.surface)).border_1().border_color(color(p.accent)).text_color(color(p.accent)).font_weight(FontWeight::SEMIBOLD)
    } else {
        base.font_weight(FontWeight::MEDIUM).text_color(color(p.fg)).hover(|this| this.bg(color(p.surface_3)))
    }
}

/// A button that owns a focus handle (so a dialog can keep Tab inside itself): the same look as `button`
/// (28px, 6px radius, hairline border), a 2px accent ring while focused. The caller adds `on_click`; with
/// `enabled` false it is dimmed and takes no click or focus.
pub fn focus_button(id: impl Into<gpui::ElementId>, label: impl Into<SharedString>, kind: Kind, enabled: bool, handle: &gpui::FocusHandle, cx: &App) -> Stateful<Div> {
    let p = current(cx);
    let id = id.into();
    let selector = id.to_string();
    let (bg, fg, border, hover) = match kind {
        Kind::Primary => (p.accent, p.accent_fg, p.accent, p.accent),
        Kind::DangerFill => (p.danger, p.accent_fg, p.danger, p.danger),
        Kind::Danger => (p.surface, p.danger, p.line, p.danger_soft),
        Kind::Secondary | Kind::Ghost => (p.surface, p.fg, p.line, p.surface_3),
    };
    let base = div()
        .id(id)
        .debug_selector(|| selector)
        .h(px(scale::CONTROL_H))
        .px(px(scale::SP_3))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(scale::RADIUS))
        .border_1()
        .border_color(color(border))
        .bg(color(bg))
        .text_color(color(fg))
        .text_size(px(scale::TEXT_MD))
        .font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap()
        .child(label.into());
    if !enabled {
        return base.opacity(0.5).cursor_not_allowed();
    }
    let hover_bg = if matches!(kind, Kind::Primary | Kind::DangerFill) { color(hover).opacity(0.88) } else { color(hover) };
    base.track_focus(handle).cursor_pointer().hover(move |this| this.bg(hover_bg)).focus(move |this| focus_ring(this, *p).border_color(color(p.accent)))
}
