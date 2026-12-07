//! Drawing around the panels: the splitter, the F-key bar, the hint line, the context menu and the toast.

use gpui::prelude::FluentBuilder;
use gpui::{AnyElement, Context, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, ParentElement, StatefulInteractiveElement, Styled, Window, anchored, deferred, div, point, px};
use gpui_component::{h_flex, v_flex};

use crate::browser::browser_ops::FKEYS;
use crate::browser::browser_view::{BrowserView, Drag};
use crate::browser::popup::{self, ItemKind, track};
use crate::theme::{FONT_MONO, color, current, scale, shadow_color};

impl BrowserView {
    /// The 8px divider between the panels: drag it, or focus it and use Left/Right (Shift: bigger step, Home: reset).
    pub(super) fn splitter(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = *current(cx);
        let dragging = matches!(self.drag, Drag::Split { .. });
        let handle = self.split_focus.clone();
        div()
            .id("panel-splitter")
            .debug_selector(|| "panel-splitter".into())
            .track_focus(&handle)
            .relative()
            .flex_none()
            .w(px(8.))
            .h_full()
            .cursor_col_resize()
            .flex()
            .justify_center()
            .child(track(&self.split_bounds))
            .child(div().h_full().w(px(2.)).rounded(px(1.)).bg(color(if dragging { p.accent } else { p.line })))
            .hover(move |this| this.bg(color(p.accent_soft)))
            .focus(move |this| crate::ui::focus_ring(this.bg(color(p.accent_soft)), p))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, event: &MouseDownEvent, window, cx| this.on_split_down(event, window, cx)))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| this.on_split_key(event, cx)))
            .into_any_element()
    }

    pub(super) fn fkey_bar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = *current(cx);
        let can_presign = self.can_presign();
        let mut bar = h_flex().gap(px(scale::SP_1));
        for (n, fkey) in FKEYS.iter().enumerate() {
            let enabled = fkey.key != "F9" || can_presign;
            let op = fkey.op;
            let button = h_flex()
                .id(("fkey", n))
                .debug_selector(|| format!("fkey-{n}"))
                .flex_1()
                .h(px(28.))
                .gap(px(6.))
                .items_center()
                .justify_center()
                .rounded(px(scale::RADIUS))
                .border_1()
                .border_color(color(p.line))
                .bg(color(p.surface_2))
                .text_size(px(scale::TEXT_SM))
                .child(div().font_family(FONT_MONO).text_size(px(scale::TEXT_XS)).font_weight(FontWeight::BOLD).text_color(color(p.accent)).child(fkey.key))
                .child(fkey.label);
            let button = if enabled {
                button.cursor_pointer().hover(move |this| this.bg(color(p.surface_3))).on_click(cx.listener(move |this, _, window, cx| {
                    this.run_op(op, cx);
                    this.focus_active(window, cx);
                }))
            } else {
                button.opacity(0.5).cursor_not_allowed()
            };
            bar = bar.child(button);
        }
        bar.into_any_element()
    }

    pub(super) fn hint_line(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = current(cx);
        div().text_size(px(scale::TEXT_XS)).text_color(color(p.muted)).child("Keys: Tab switches panel, Up/Down/PageUp/PageDown/Home/End move, Enter opens, Backspace goes up, Space marks, + and - select by pattern, F2 renames, F3 views, F4 edits, F5 copies, F6 moves, F7 creates a folder, F8 deletes, F9 presigns a URL. Right-click for actions.").into_any_element()
    }

    pub(super) fn menu_view(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.menu.as_ref()?;
        let mut list = popup::surface(cx)
            .w(px(crate::browser::geometry::MENU_WIDTH_PX as f32))
            .track_focus(&menu.focus)
            .key_context(crate::browser::MENU_CONTEXT)
            .on_action(cx.listener(|this, _: &crate::browser::CloseMenu, window, cx| this.close_menu(window, cx)))
            .occlude()
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.on_menu_key(event, window, cx)))
            .on_mouse_down_out(cx.listener(|this, _, window, cx| this.close_menu(window, cx)));
        let p = *current(cx);
        for (index, item) in menu.items.iter().enumerate() {
            let kind = if !item.enabled { ItemKind::Disabled } else if item.id == "delete" { ItemKind::Danger } else { ItemKind::Normal };
            let separated = matches!(item.id.as_str(), "new-folder" | "sort-name");
            let row = popup::item(("menu-item", index), item.label.clone(), item.shortcut.clone().map(Into::into), kind, item.checked == Some(true), menu.active == Some(index), cx).when(item.enabled, |this| this.on_click(cx.listener(move |this, _, window, cx| this.run_menu_item(index, window, cx))));
            list = list.child(div().when(separated, |this| this.mt(px(scale::SP_1)).pt(px(2.)).border_t_1().border_color(color(p.line_soft))).child(row));
        }
        let (x, y) = menu.pos;
        Some(deferred(anchored().position(point(px(x), px(y))).child(list)).with_priority(20).into_any_element())
    }

    pub(super) fn toast_view(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let toast = self.ops.toast.current()?;
        let p = current(cx);
        let shadow = shadow_color(cx);
        Some(
            div()
                .absolute()
                .bottom(px(scale::SP_6))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(v_flex().px(px(scale::SP_3)).py(px(scale::SP_2)).max_w(px(480.)).bg(color(p.surface)).border_1().border_color(color(if toast.ok { p.ok } else { p.danger })).rounded(px(scale::RADIUS_LG)).shadow(vec![gpui::BoxShadow { color: shadow, offset: point(px(0.), px(8.)), blur_radius: px(24.), spread_radius: px(0.) }]).text_size(px(scale::TEXT_MD)).id("toast").child(toast.message.clone()))
                .into_any_element(),
        )
    }
}
