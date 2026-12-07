//! Drawing of one panel: header (source selector, path field, reload), sortable column headers with
//! resizers, the virtualised row list, the empty/loading/error states and the footer.

use std::ops::Range;
use std::time::Duration;

use gpui::prelude::FluentBuilder;
use gpui::{Animation, AnimationExt, AnyElement, Context, Div, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, ParentElement, StatefulInteractiveElement, Styled, Transformation, Window, deferred, anchored, div, percentage, point, px, uniform_list};
use gpui_component::scroll::Scrollbar;
use gpui_component::{Sizable, h_flex, v_flex};

use crate::browse::navigation::{format_date, format_size, split_name};
use crate::browse::panel_columns::{COLUMN_KEYS, ColumnKey, ColumnWidths, HIDE_DATE_PX, fit_widths};
use crate::browse::sort::{SortDir, SortKey, SortState};
use crate::browse::types::{PanelSource, Row, Side};
use crate::browser::browser_view::{BrowserView, Drag, side_ix};
use crate::browser::geometry::ROW_PX;
use crate::browser::panel_text::{footer_text, shown_path, source_label};
use crate::browser::popup::{self, ItemKind, chip, track};
use crate::icons::{Icon, file_icon, icon};
use crate::theme::{FONT_MONO, Palette, color, current, scale};

const HEADERS: [(SortKey, &str); 4] = [(SortKey::Name, "NAME"), (SortKey::Ext, "EXT"), (SortKey::Size, "SIZE"), (SortKey::Date, "DATE")];
const LOAD_ALL_CAP: usize = 20_000;

fn file_color(p: &Palette, kind: Icon) -> u32 {
    match kind {
        Icon::FileImage => p.icon_image,
        Icon::FileArchive => p.icon_archive,
        Icon::FileCode => p.icon_code,
        Icon::FileMedia => p.icon_media,
        Icon::FileDoc => p.icon_doc,
        _ => p.icon_file,
    }
}

fn column_ix(col: ColumnKey) -> usize {
    COLUMN_KEYS.iter().position(|key| *key == col).unwrap_or(0)
}

impl BrowserView {
    fn widths_of(&self, side: Side) -> (ColumnWidths, bool) {
        let panel_px = f32::from(self.ui[side_ix(side)].panel_bounds.get().size.width) as f64;
        let widths = self.store.read(|state| *state.column_widths.side(side));
        (fit_widths(widths, panel_px), !(panel_px > 0.0 && panel_px <= HIDE_DATE_PX))
    }

    /// `weight`: this panel's share of the free width (the splitter ratio, or its complement).
    pub(super) fn panel(&mut self, side: Side, weight: f64, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = *current(cx);
        let ix = side_ix(side);
        let (active, source, sort, row_count, loading, error, token, footer) = self.store.read(|state| {
            let panel = state.panel(side);
            (state.active == side, panel.source.clone(), panel.sort, panel.row_count(), panel.loading, !panel.error.is_empty(), panel.next_token.is_some(), footer_text(panel))
        });
        let (widths, show_date) = self.widths_of(side);
        let rows_view = uniform_list(("rows", ix), row_count, cx.processor(move |this: &mut Self, range: Range<usize>, _window, cx| this.rows_for(side, range, cx)))
            .track_scroll(self.ui[ix].scroll.clone())
            .size_full();
        let list = div()
            .id(("list", ix))
            .debug_selector(|| format!("list-{ix}"))
            .relative()
            .flex_1()
            .min_h_0()
            .child(track(&self.ui[ix].list_bounds))
            .child(rows_view)
            .child(div().absolute().top_0().right_0().bottom_0().w(px(10.)).child(Scrollbar::vertical(&self.ui[ix].scroll)))
            .when(row_count == 0, |this| this.child(self.empty_state(&source, loading, error, &p)))
            .when_some(self.band_overlay(side, cx), |this, rect| this.child(rect))
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, event: &MouseDownEvent, window, cx| this.on_list_down(side, event, window, cx)))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &MouseDownEvent, window, cx| this.on_list_down(side, event, window, cx)));
        let mut root = v_flex()
            .id(("panel", ix))
            .track_focus(&self.ui[ix].focus)
            .key_context(crate::browser::PANEL_CONTEXT)
            .on_action(cx.listener(move |this, _: &crate::browser::SwitchPanel, window, cx| this.on_switch_panel(side, window, cx)))
            .relative()
            .min_w(px(240.))
            .min_h_0()
            .h_full()
            .bg(color(p.surface))
            .border_1()
            .border_color(color(if active { p.accent } else { p.line }))
            .rounded(px(scale::RADIUS_LG))
            .overflow_hidden()
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| this.on_panel_key(side, event, window, cx)))
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                this.store.update(|state| state.set_active(side));
                cx.notify();
            }))
            .child(track(&self.ui[ix].panel_bounds))
            .child(self.panel_head(side, active, &source, loading, window, cx))
            .child(self.column_heads(side, sort, &widths, show_date, cx))
            .child(list)
            .child(self.panel_foot(side, &footer, error, loading, token, &source, cx));
        let drop_cue = self.highlight(side).panel_cue;
        if let Some(cue) = drop_cue {
            // The panel an in-app or OS drag would drop on: a 2px ring in the cue colour.
            root = root.border_color(color(crate::browser::drag_view::cue_colors(cue, &p).0)).shadow(vec![gpui::BoxShadow { color: color(crate::browser::drag_view::cue_colors(cue, &p).0), offset: point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: px(2.) }]);
        } else if active {
            root = root.shadow(vec![gpui::BoxShadow { color: color(p.accent), offset: point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: px(1.) }]);
        }
        root.flex_basis(px(0.)).map(|mut this| {
            this.style().flex_grow = Some((weight * 1000.0) as f32);
            this
        })
        .into_any_element()
    }

    fn empty_state(&self, source: &Option<PanelSource>, loading: bool, error: bool, p: &Palette) -> Div {
        let text = match (source, loading, error) {
            (None, ..) => "Choose a source above",
            (_, true, _) => "Loading...",
            (_, _, true) => "Could not list this location",
            _ => "This folder is empty",
        };
        div().absolute().top_0().left_0().size_full().flex().items_center().justify_center().text_size(px(scale::TEXT_MD)).text_color(color(p.muted)).child(text)
    }

    fn panel_head(&mut self, side: Side, active: bool, source: &Option<PanelSource>, loading: bool, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = *current(cx);
        let ix = side_ix(side);
        let local = matches!(source, Some(PanelSource::Local));
        let tag_color = color(if local { p.ok } else { p.accent });
        let tag = h_flex()
            .flex_none()
            .gap(px(4.))
            .items_center()
            .px(px(5.))
            .py(px(3.))
            .rounded(px(scale::RADIUS))
            .border_1()
            .border_color(tag_color)
            .text_color(tag_color)
            .text_size(px(10.))
            .font_weight(FontWeight::BOLD)
            .child(icon(if local { Icon::Disk } else { Icon::Server }, 12., tag_color))
            .child(if local { "LOCAL" } else { "SERVER" });
        let source_btn = h_flex()
            .id(("source", ix))
            .debug_selector(|| format!("source-{ix}"))
            .focusable()
            .tab_stop(true)
            .focus(move |this| crate::ui::focus_ring(this, p))
            .relative()
            .flex_none()
            .max_w(gpui::relative(0.45))
            .h(px(24.))
            .px(px(8.))
            .gap(px(4.))
            .items_center()
            .rounded(px(scale::RADIUS))
            .border_1()
            .border_color(color(p.line))
            .bg(color(p.surface))
            .text_size(px(scale::TEXT_SM))
            .cursor_pointer()
            .hover(move |this| this.bg(color(p.surface_3)))
            .child(track(&self.ui[ix].source_bounds))
            .child(div().overflow_x_hidden().whitespace_nowrap().text_ellipsis().child(source_label(source.as_ref())))
            .child(icon(Icon::ChevronDown, 10., color(p.muted)))
            .on_click(cx.listener(move |this, _, window, cx| this.toggle_source_popup(side, window, cx)));
        let path_field: AnyElement = match &self.ui[ix].path {
            Some(edit) => div().flex_1().min_w_0().font_family(FONT_MONO).text_size(px(scale::TEXT_SM)).child(crate::ui::input(&edit.input, cx).small()).into_any_element(),
            None => {
                let shown = self.store.read(|state| shown_path(state.panel(side)));
                div()
                    .id(("path", ix))
                    .debug_selector(|| format!("path-{ix}"))
                    .flex_1()
                    .min_w_0()
                    .px(px(4.))
                    .py(px(2.))
                    .rounded(px(scale::RADIUS))
                    .font_family(FONT_MONO)
                    .text_size(px(scale::TEXT_SM))
                    .overflow_x_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .cursor_text()
                    .hover(move |this| this.bg(color(p.accent_soft)))
                    .on_click(cx.listener(move |this, _, window, cx| this.start_path_edit(side, window, cx)))
                    .child(shown)
                    .into_any_element()
            }
        };
        let has_source = source.is_some();
        let spin = icon(Icon::Refresh, 14., color(p.muted));
        let reload_icon: AnyElement = if loading { spin.with_animation(("spin", ix), Animation::new(Duration::from_millis(800)).repeat(), |svg, delta| svg.with_transformation(Transformation::rotate(percentage(delta)))).into_any_element() } else { spin.into_any_element() };
        let reload = h_flex()
            .id(("reload", ix))
            .debug_selector(|| format!("reload-{ix}"))
            .flex_none()
            .size(px(24.))
            .items_center()
            .justify_center()
            .rounded(px(scale::RADIUS))
            .when(has_source, |this| this.focusable().tab_stop(true).focus(move |this| crate::ui::focus_ring(this, p)).cursor_pointer().hover(move |this| this.bg(color(p.accent_soft))))
            .when(!has_source, |this| this.opacity(0.4))
            .child(reload_icon)
            .when(has_source, |this| {
                this.on_click(cx.listener(move |this, _, window, cx| {
                    let store = this.store.clone();
                    cx.spawn(async move |_, _| store.reload_panel(side, false).await).detach();
                    window.focus(&this.ui[side_ix(side)].focus);
                }))
            });
        h_flex().relative().gap(px(scale::SP_2)).px(px(scale::SP_2)).py(px(6.)).items_center().min_w_0().bg(color(if active { p.surface } else { p.surface_2 })).border_b_1().border_color(color(p.line)).child(tag).child(source_btn).child(path_field).child(reload)
    }

    fn column_heads(&mut self, side: Side, sort: SortState, widths: &ColumnWidths, show_date: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let p = *current(cx);
        let ix = side_ix(side);
        let mut row = h_flex().px(px(13.)).py(px(4.)).gap(px(scale::SP_2)).items_center().bg(color(p.surface)).border_b_1().border_color(color(p.line)).text_size(px(scale::TEXT_XS)).font_weight(FontWeight::SEMIBOLD);
        for (key, label) in HEADERS {
            let col = match key {
                SortKey::Name => None,
                SortKey::Ext => Some(ColumnKey::Ext),
                SortKey::Size => Some(ColumnKey::Size),
                SortKey::Date => Some(ColumnKey::Date),
            };
            if col == Some(ColumnKey::Date) && !show_date {
                continue;
            }
            let active = sort.key == key;
            let arrow = if active { Some(if sort.dir == SortDir::Asc { "\u{25b2}" } else { "\u{25bc}" }) } else { None };
            let button = h_flex()
                .id(("sort", ix * 8 + HEADERS.iter().position(|(k, _)| *k == key).unwrap_or(0)))
                .debug_selector(|| format!("sort-{ix}-{label}"))
                .focusable()
                .tab_stop(true)
                .focus(move |this| crate::ui::focus_ring(this, p))
                .gap(px(3.))
                .items_center()
                .rounded(px(2.))
                .text_color(color(if active { p.fg } else { p.muted }))
                .cursor_pointer()
                .hover(move |this| this.text_color(color(p.fg)))
                .child(label)
                .when_some(arrow, |this, arrow| this.child(div().text_size(px(8.)).text_color(color(p.accent)).child(arrow)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.store.update(|state| state.sort_by(side, key));
                    cx.notify();
                }));
            let cell = match col {
                None => div().flex_1().min_w_0().flex().child(button),
                Some(col) => {
                    let mut cell = div().relative().flex_none().w(px(widths.get(col) as f32)).flex();
                    if col == ColumnKey::Size {
                        cell = cell.justify_end();
                    }
                    cell.child(button).child(self.resizer(side, col, cx))
                }
            };
            row = row.child(cell);
        }
        row
    }

    /// The border on a header cell's left edge: drag it, or focus it and use the arrow keys (Home resets).
    fn resizer(&mut self, side: Side, col: ColumnKey, cx: &mut Context<Self>) -> impl IntoElement {
        let p = *current(cx);
        let ix = side_ix(side);
        let col_ix = column_ix(col);
        let dragging = matches!(self.drag, Drag::Col { side: s, col: c, .. } if s == side && c == col);
        let handle = self.ui[ix].col_focus[col_ix].clone();
        div()
            .id(("col-resizer", ix * 4 + col_ix))
            .debug_selector(|| format!("col-resizer-{ix}-{col_ix}"))
            .track_focus(&handle)
            .absolute()
            .top(px(-4.))
            .bottom(px(-4.))
            .left(px(-6.))
            .w(px(8.))
            .cursor_col_resize()
            .flex()
            .justify_center()
            .child(div().h_full().w(px(if dragging { 2. } else { 1. })).bg(color(if dragging { p.accent } else { p.line_soft })))
            .focus(move |this| crate::ui::focus_ring(this.bg(color(p.accent_soft)), p))
            .hover(move |this| this.bg(color(p.accent_soft)))
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, event: &MouseDownEvent, window, cx| this.on_col_down(side, col, col_ix, event, window, cx)))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| this.on_col_key(side, col, event, cx)))
    }

    fn panel_foot(&mut self, side: Side, footer: &str, error: bool, loading: bool, token: bool, source: &Option<PanelSource>, cx: &mut Context<Self>) -> impl IntoElement {
        let p = *current(cx);
        let (fg, bg) = if error { (p.danger, p.danger_soft) } else { (p.muted, p.surface_2) };
        let show_all = token && !error && matches!(source, Some(PanelSource::Bucket(_)));
        h_flex()
            .px(px(scale::SP_2))
            .py(px(5.))
            .gap(px(6.))
            .items_center()
            .border_t_1()
            .border_color(color(p.line))
            .bg(color(bg))
            .text_size(px(scale::TEXT_SM))
            .text_color(color(fg))
            .child(div().overflow_x_hidden().whitespace_nowrap().text_ellipsis().child(footer.to_string()))
            .when(show_all, |this| {
                this.child(div().flex_1()).child(div().text_size(px(scale::TEXT_XS)).child("sorted over loaded items")).child(chip(("load-all", side_ix(side)), "Load all", !loading, cx).on_click(cx.listener(move |this, _, _, cx| {
                    let store = this.store.clone();
                    cx.spawn(async move |_, _| store.load_all(side, LOAD_ALL_CAP).await).detach();
                })))
            })
    }

    /// The rows of `range` for the virtualised list.
    pub(super) fn rows_for(&mut self, side: Side, range: Range<usize>, cx: &mut Context<Self>) -> Vec<Div> {
        let p = *current(cx);
        let ix = side_ix(side);
        let (widths, show_date) = self.widths_of(side);
        let highlight = self.highlight(side);
        let rows: Vec<(usize, Row, bool, bool, bool)> = self.store.read(|state| {
            let panel = state.panel(side);
            range.filter_map(|index| panel.row_at(index).map(|row| (index, row.clone(), index == panel.cursor, panel.marked.contains(row.name()), state.active == side))).collect()
        });
        rows.into_iter()
            .map(|(index, row, cursor, marked, active)| {
                let is_dir = row.entry.is_dir || row.is_up;
                let (base, ext) = if is_dir { (row.name().to_string(), String::new()) } else { split_name(row.name()) };
                let (glyph, glyph_color) = if row.is_up {
                    (Icon::Up, p.muted)
                } else if row.entry.is_dir {
                    (Icon::Folder, p.icon_dir)
                } else {
                    let kind = file_icon(&ext);
                    (kind, file_color(&p, kind))
                };
                let text = if marked { p.mark } else { p.fg };
                let weight = if marked { FontWeight::BOLD } else if row.entry.is_dir { FontWeight::SEMIBOLD } else { FontWeight::NORMAL };
                let cell = |w: f64| div().flex_none().w(px(w as f32)).overflow_hidden().whitespace_nowrap().text_ellipsis();
                let mut line = h_flex()
                    .id(("row", ix * 1_000_000 + index))
                    .debug_selector(|| format!("row-{ix}-{index}"))
                    .w_full()
                    .h(px(ROW_PX as f32))
                    .px(px(8.))
                    .gap(px(scale::SP_2))
                    .items_center()
                    .rounded(px(scale::RADIUS))
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .font_family(FONT_MONO)
                    .text_size(px(scale::TEXT_SM))
                    .text_color(color(text))
                    .font_weight(weight)
                    .whitespace_nowrap()
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, event: &MouseDownEvent, window, cx| this.on_row_down(side, index, event, window, cx)))
                    .on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &MouseDownEvent, window, cx| this.on_row_down(side, index, event, window, cx)))
                    .child(h_flex().flex_1().min_w_0().gap(px(6.)).items_center().child(icon(glyph, 14., color(if marked { p.mark } else { glyph_color }))).child(div().overflow_x_hidden().text_ellipsis().child(if row.is_up { "..".to_string() } else { base })))
                    .child(cell(widths.ext).child(if row.entry.is_dir && !row.is_up { "<DIR>".to_string() } else { ext }))
                    .child(cell(widths.size).text_right().child(if is_dir { String::new() } else { format_size(row.entry.size) }));
                if show_date {
                    line = line.child(cell(widths.date).child(if is_dir { String::new() } else { format_date(row.entry.modified) }));
                }
                let drop_row = highlight.row_cue.filter(|_| highlight.row_name.as_deref() == Some(row.name()));
                let line = match (cursor, active, marked) {
                    (true, true, _) => line.bg(color(p.accent_soft)).border_color(color(p.accent)),
                    (true, false, _) => line.bg(color(p.cursor_off)),
                    (false, _, true) => line.bg(color(p.mark).opacity(0.14)),
                    _ => line.hover(move |this| this.bg(color(p.surface_2))),
                };
                let line = match drop_row {
                    Some(cue) => {
                        let (edge, soft) = crate::browser::drag_view::cue_colors(cue, &p);
                        line.bg(color(soft)).border_color(color(edge))
                    }
                    None => line,
                };
                div().w_full().px(px(4.)).child(line)
            })
            .collect()
    }

    /// The rubber band rectangle over the list of `side`, in list-local coordinates.
    pub(super) fn band_overlay(&self, side: Side, cx: &gpui::App) -> Option<Div> {
        let Drag::Band { side: band_side, start, cur, moved: true, .. } = &self.drag else { return None };
        if *band_side != side {
            return None;
        }
        let p = current(cx);
        let ui = &self.ui[side_ix(side)];
        let list = ui.list_bounds.get();
        let scroll_top = -(f32::from(ui.scroll.0.borrow().base_handle.offset().y) as f64);
        let (left, right) = (start.0.min(cur.0) - f32::from(list.origin.x) as f64, start.0.max(cur.0) - f32::from(list.origin.x) as f64);
        let (top, bottom) = (start.1.min(cur.1) - scroll_top, start.1.max(cur.1) - scroll_top);
        let (left, right) = (left.max(0.0), right.min(f32::from(list.size.width) as f64));
        let (top, bottom) = (top.max(0.0), bottom.min(f32::from(list.size.height) as f64));
        Some(div().absolute().left(px(left as f32)).top(px(top as f32)).w(px((right - left).max(0.0) as f32)).h(px((bottom - top).max(0.0) as f32)).border_1().border_color(color(p.mark)).bg(color(p.mark).opacity(0.12)).rounded(px(2.)))
    }

    pub(super) fn source_popup_view(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let side = self.source_popup?;
        let anchor = self.ui[side_ix(side)].source_bounds.get();
        let current_source = self.store.read(|state| state.panel(side).source.clone());
        let mut list = popup::surface(cx)
            .min_w(px(180.))
            .max_h(px(320.))
            .overflow_y_hidden()
            .track_focus(&self.source_focus)
            .key_context(crate::browser::SOURCE_CONTEXT)
            .on_action(cx.listener(|this, _: &crate::browser::CloseSource, window, cx| this.close_source(window, cx)))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.on_source_key(event, window, cx)));
        for (n, (label, source)) in self.source_options().into_iter().enumerate() {
            let selected = source == current_source;
            list = list.child(popup::item(("source-opt", side_ix(side) * 1000 + n), label, None, ItemKind::Normal, selected, self.source_active == n, cx).on_click(cx.listener(move |this, _, window, cx| this.pick_source(side, source.clone(), window, cx))));
        }
        let list = list.occlude().on_mouse_down_out(cx.listener(|this, _, _, cx| this.close_popups(cx)));
        Some(deferred(anchored().position(point(anchor.origin.x, anchor.origin.y + anchor.size.height + px(2.))).snap_to_window_with_margin(px(4.)).child(list)).with_priority(10).into_any_element())
    }

    pub(super) fn path_popup_view(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let side = Side::BOTH.into_iter().find(|side| self.ui[side_ix(*side)].path.is_some())?;
        let ix = side_ix(side);
        let panel = self.ui[ix].panel_bounds.get();
        let edit = self.ui[ix].path.as_ref()?;
        let p = *current(cx);
        let mut stack = v_flex().gap(px(2.)).w(panel.size.width - px(16.));
        if !edit.error.is_empty() {
            stack = stack.child(div().px(px(scale::SP_2)).py(px(4.)).rounded(px(scale::RADIUS)).border_1().border_color(color(p.danger)).bg(color(p.danger_soft)).text_color(color(p.danger)).text_size(px(scale::TEXT_SM)).child(edit.error.clone()));
        }
        if !edit.recents.is_empty() {
            let mut list = popup::surface(cx).max_h(px(220.)).overflow_y_hidden().occlude().font_family(FONT_MONO).child(div().px(px(scale::SP_2)).text_size(px(scale::TEXT_XS)).text_color(color(p.muted)).child("Recent locations"));
            for (n, recent) in edit.recents.iter().enumerate() {
                list = list.child(popup::item(("recent", ix * 1000 + n), recent.clone(), None, ItemKind::Normal, false, edit.highlight == Some(n), cx).text_size(px(scale::TEXT_SM)).on_click(cx.listener(move |this, _, window, cx| this.submit_path(side, Some(n), window, cx))));
            }
            stack = stack.child(list);
        }
        Some(deferred(anchored().position(point(panel.origin.x + px(8.), panel.origin.y + px(40.))).child(stack)).with_priority(10).into_any_element())
    }
}
