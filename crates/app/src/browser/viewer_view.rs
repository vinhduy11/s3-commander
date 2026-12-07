//! The viewer and editor of F3 / F4 as GPUI (`viewer_modal.tsx`, `code_editor.tsx`, `viewer_host.tsx`): a
//! large in-window dialog with a header (source, name, mode, dirty chip, Edit / Save / Save as copy / Close), an
//! options row (CSV view and delimiter, JSON validity, Format, Minify, wrap), the editor or the CSV grid, a
//! status line, and the nested questions (unsaved changes, changed on disk / on the server, invalid JSON,
//! copy name). All rules live in `viewer::*` (state, flow, text and JSON tools); this file draws them.
//!
//! The editor is gpui-component's `InputState::code_editor`. View mode is the same input with `disabled`,
//! which removes every editing action and makes `replace_text_in_range` a no-op (checked by a test: typing,
//! paste, cut, delete and undo change nothing); selection and copy still work. The Input holds the live text;
//! every change is copied into `ViewerStore` through `ViewerFlow::set_text` (a CRLF file keeps CRLF, see
//! `viewer_text::normalize_typed`), so the flow's dirty check and saves never read the widget.

use gpui::prelude::FluentBuilder;
use gpui::{AnyElement, App, AppContext, Context, Div, Entity, FocusHandle, Focusable, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Subscription, Window, div, px};
use gpui_component::input::{Input, InputEvent, InputState, Position};
use gpui_component::{h_flex, v_flex};

use crate::browser::dialog_view::scrim;
use crate::browser::modal_kit::{Handles, modal_box, modal_title, segment_option, toggle, trap_tab};
use crate::browser::{DIALOG_CONTEXT, DialogBackTab, DialogTab};
use crate::icons::{Icon, icon};
use crate::theme::{FONT_MONO, color, current, scale};
use crate::ui::{self, Kind, Tone};
use crate::viewer::csv::{DELIMITERS, Delimiter};
use crate::viewer::json_tools::{JsonError, format_json, minify_json, validate_json};
use crate::viewer::text_kind::{FileKind, LineEnding, copy_name};
use crate::viewer::viewer_flow::ViewerFlow;
use crate::viewer::viewer_store::{ViewerGuard, ViewerMode, ViewerSource, ViewerStore, ViewerView as TextOrTable};
use crate::viewer::viewer_text::{info_line, normalize_typed};

use super::csv_grid_view::CsvGrid;

/// What a button, key or click of the viewer asks for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum VCmd {
    Edit,
    Save,
    SaveAsCopy,
    Close,
    ViewText,
    ViewTable,
    Delim(Delimiter),
    Header,
    Wrap,
    GoToError,
    Format,
    Minify,
    AddRow,
    DelRow,
    AddCol,
    DelCol,
    GuardCancel,
    Discard,
    GuardSave,
    Overwrite,
    SaveAnyway,
    SubmitCopy,
}

/// The parts of the open session the drawing needs (never the text: that can be 5 MiB).
#[derive(Clone)]
pub(super) struct Head {
    pub name: String,
    pub source: ViewerSource,
    pub kind: FileKind,
    pub mode: ViewerMode,
    pub view: TextOrTable,
    pub delimiter: Delimiter,
    pub header_row: bool,
    pub wrap: bool,
    pub saving: bool,
    pub guard: Option<ViewerGuard>,
    pub error: String,
    pub dirty: bool,
    pub line_ending: LineEnding,
    pub bom: bool,
    pub text_bytes: usize,
}

impl ViewerUi {
    #[cfg(test)]
    pub fn grid_scroll(&self) -> gpui::UniformListScrollHandle {
        self.grid.scroll_handle()
    }
}

/// Widgets of the open session; built on the first frame after it opens, dropped when it closes or on Lock.
pub struct ViewerUi {
    pub(super) editor: Entity<InputState>,
    root: FocusHandle,
    /// Counts `set_text` calls made by this view: caches key on it.
    pub(super) text_rev: u64,
    /// The CSV grid changed the text, the editor still shows the old one.
    pub(super) editor_stale: bool,
    wrap_applied: bool,
    json: Option<(u64, Result<(), JsonError>)>,
    guard_seen: Option<ViewerGuard>,
    copy_input: Option<Entity<InputState>>,
    pub(super) grid: CsvGrid,
    editor_sub: Subscription,
    pub(super) subs: Vec<Subscription>,
}

pub struct ViewerView {
    pub(super) store: ViewerStore,
    pub(super) flow: ViewerFlow,
    pub(super) ui: Option<ViewerUi>,
    pub(super) handles: Handles,
    /// The tab stops of the last frame in drawing order.
    pub(super) stops: Vec<FocusHandle>,
    /// The tab stops of the open question, when there is one.
    guard_stops: Vec<FocusHandle>,
}

impl ViewerView {
    pub fn new(store: ViewerStore, flow: ViewerFlow) -> Self {
        Self { store, flow, ui: None, handles: Handles::default(), stops: Vec::new(), guard_stops: Vec::new() }
    }

    /// Lock and close: nothing of the file stays in a widget.
    pub fn reset(&mut self) {
        self.ui = None;
    }

    pub(super) fn head(&self) -> Option<Head> {
        self.store.read(|state| {
            state.session.as_ref().map(|session| Head {
                name: session.name.clone(),
                source: session.source.clone(),
                kind: session.kind,
                mode: session.mode,
                view: session.view,
                delimiter: session.delimiter,
                header_row: session.header_row,
                wrap: session.wrap,
                saving: session.saving,
                guard: session.guard,
                error: session.error.clone(),
                dirty: session.is_dirty(),
                line_ending: session.line_ending,
                bom: session.bom,
                text_bytes: session.text.len(),
            })
        })
    }

    /// The editor text as the flow should hold it (a CRLF file stays CRLF).
    fn sync_text_from_editor(&mut self, cx: &mut Context<Self>) {
        let Some(ui) = self.ui.as_mut() else { return };
        let eol = self.store.read(|state| state.session.as_ref().map(|session| session.line_ending)).unwrap_or(LineEnding::Lf);
        let typed = ui.editor.read(cx).value().to_string();
        self.flow.set_text(&normalize_typed(&typed, eol));
        ui.text_rev += 1;
        cx.notify();
    }

    /// A fresh editor holding `text` (and a fresh undo history) with its change subscription.
    fn make_editor(&mut self, head: &Head, text: String, window: &mut Window, cx: &mut Context<Self>) -> (Entity<InputState>, Subscription) {
        let language = if head.kind == FileKind::Json { "json" } else { "text" };
        let editor = cx.new(|cx| InputState::new(window, cx).code_editor(language).soft_wrap(head.wrap).line_number(true).default_value(text));
        let sub = cx.subscribe_in(&editor, window, |this, _editor, event: &InputEvent, _window, cx| {
            if matches!(event, InputEvent::Change) && this.store.read(|state| state.session.as_ref().is_some_and(|session| session.mode == ViewerMode::Edit)) {
                this.sync_text_from_editor(cx);
            }
        });
        (editor, sub)
    }

    fn build_ui(&mut self, head: &Head, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.store.read(|state| state.session.as_ref().map(|session| session.text.clone())).unwrap_or_default();
        let (editor, editor_sub) = self.make_editor(head, text, window, cx);
        editor.update(cx, |state, cx| state.focus(window, cx));
        self.ui = Some(ViewerUi {
            editor,
            root: cx.focus_handle(),
            text_rev: 0,
            editor_stale: false,
            wrap_applied: head.wrap,
            json: None,
            guard_seen: None,
            copy_input: None,
            grid: CsvGrid::default(),
            editor_sub,
            subs: Vec::new(),
        });
    }

    /// Replaces the whole text by building a new editor: the widget's own `set_value` and `replace` keep the old
    /// undo history, whose offsets no longer fit (measured: undo after a whole-text replace gave new text plus
    /// old text), so Undo never reaches back over Format, Minify or a grid edit.
    pub(super) fn replace_editor_text(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(head) = self.head() else { return };
        let (editor, editor_sub) = self.make_editor(&head, text, window, cx);
        editor.update(cx, |state, cx| state.focus(window, cx));
        if let Some(ui) = self.ui.as_mut() {
            ui.editor = editor;
            ui.editor_sub = editor_sub;
            ui.editor_stale = false;
            ui.text_rev += 1;
        }
        cx.notify();
    }

    // ---- commands

    /// What the widgets hold but the session does not yet: an open cell edit and text still being composed by an
    /// IME (the widget sends no Change event for marked text). Called before anything that reads the session text.
    pub(super) fn flush_pending(&mut self, cx: &mut Context<Self>) {
        self.commit_cell_then_move(0, 0, cx);
        let Some(ui) = self.ui.as_ref() else { return };
        let (table, edit) = self.store.read(|state| state.session.as_ref().map_or((false, false), |s| (s.kind == FileKind::Csv && s.view == TextOrTable::Table, s.mode == ViewerMode::Edit)));
        if table || !edit || ui.editor_stale {
            return;
        }
        let eol = self.store.read(|state| state.session.as_ref().map(|session| session.line_ending)).unwrap_or(LineEnding::Lf);
        let typed = ui.editor.read(cx).value().to_string();
        let live = normalize_typed(&typed, eol).into_owned();
        if !self.store.read(|state| state.session.as_ref().is_some_and(|session| session.text == live)) {
            self.flow.set_text(&live);
            if let Some(ui) = self.ui.as_mut() {
                ui.text_rev += 1;
            }
        }
    }

    pub(super) fn run(&mut self, cmd: VCmd, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(cmd, VCmd::Save | VCmd::GuardSave | VCmd::SaveAsCopy | VCmd::Format | VCmd::Minify | VCmd::Close | VCmd::ViewText | VCmd::GoToError) {
            self.flush_pending(cx);
        }
        let flow = self.flow.clone();
        match cmd {
            VCmd::Edit => {
                flow.switch_to_edit();
                if let Some(ui) = self.ui.as_ref() {
                    ui.editor.update(cx, |state, cx| state.focus(window, cx));
                }
            }
            VCmd::Save | VCmd::GuardSave => cx.spawn(async move |_, _| flow.save().await).detach(),
            VCmd::SaveAsCopy => cx.spawn(async move |_, _| flow.start_save_as_copy().await).detach(),
            VCmd::Close => flow.request_close(),
            VCmd::ViewText => {
                self.cancel_cell(cx);
                flow.set_view(TextOrTable::Text);
                self.resync_editor(window, cx);
            }
            VCmd::ViewTable => flow.set_view(TextOrTable::Table),
            VCmd::Delim(delimiter) => flow.set_delimiter(delimiter),
            VCmd::Header => {
                let on = self.store.read(|state| state.session.as_ref().is_some_and(|session| session.header_row));
                flow.set_header_row(!on);
            }
            VCmd::Wrap => {
                let on = self.store.read(|state| state.session.as_ref().is_some_and(|session| session.wrap));
                flow.set_wrap(!on);
            }
            VCmd::GoToError => self.go_to_error(window, cx),
            VCmd::Format => self.rewrite(true, window, cx),
            VCmd::Minify => self.rewrite(false, window, cx),
            VCmd::AddRow | VCmd::DelRow | VCmd::AddCol | VCmd::DelCol => self.grid_edit(cmd, cx),
            VCmd::GuardCancel => flow.dismiss_guard(),
            VCmd::Discard => flow.discard_and_close(),
            VCmd::Overwrite => cx.spawn(async move |_, _| flow.overwrite_save().await).detach(),
            VCmd::SaveAnyway => cx.spawn(async move |_, _| flow.confirm_invalid_json_save().await).detach(),
            VCmd::SubmitCopy => {
                let name = self.ui.as_ref().and_then(|ui| ui.copy_input.as_ref()).map(|input| input.read(cx).value().to_string()).unwrap_or_default();
                cx.spawn(async move |_, _| flow.submit_copy_name(&name).await).detach();
            }
        }
        cx.notify();
    }

    /// Puts the store's text into the editor after the grid changed it.
    fn resync_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.ui.as_ref().is_some_and(|ui| ui.editor_stale) {
            let text = self.store.read(|state| state.session.as_ref().map(|session| session.text.clone())).unwrap_or_default();
            self.replace_editor_text(text, window, cx);
        }
    }

    fn go_to_error(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ui) = self.ui.as_ref() else { return };
        let Some(Err(error)) = self.store.read(|state| state.session.as_ref().map(|session| validate_json(&session.text))) else { return };
        let position = Position::new(error.line.saturating_sub(1) as u32, error.column.saturating_sub(1) as u32);
        ui.editor.update(cx, |state, cx| state.set_cursor_position(position, window, cx));
    }

    /// Format and Minify put the new text into a new editor (see `replace_editor_text`).
    fn rewrite(&mut self, pretty: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some((text, eol, edit)) = self.store.read(|state| state.session.as_ref().map(|session| (session.text.clone(), session.line_ending, session.mode == ViewerMode::Edit))) else { return };
        if !edit {
            return;
        }
        let Ok(next) = (if pretty { format_json(&text, eol) } else { minify_json(&text, eol) }) else { return };
        self.flow.set_text(&next);
        self.replace_editor_text(next, window, cx);
    }

    // ---- keys

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let secondary = event.keystroke.modifiers.secondary();
        if secondary && key == "s" {
            cx.stop_propagation();
            if !event.is_held && self.head().is_some_and(|head| head.guard.is_none()) {
                self.run(VCmd::Save, window, cx);
            }
        } else if key == "escape" {
            cx.stop_propagation();
            if event.is_held || self.cancel_cell(cx) {
                return;
            }
            match self.head().and_then(|head| head.guard) {
                Some(_) => self.run(VCmd::GuardCancel, window, cx),
                None => self.run(VCmd::Close, window, cx),
            }
        }
    }

    fn on_tab(&mut self, backwards: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.commit_cell_then_move(0, if backwards { -1 } else { 1 }, cx) {
            return;
        }
        let stops = if self.guard_stops.is_empty() { self.stops.clone() } else { self.guard_stops.clone() };
        trap_tab(&stops, backwards, window, cx);
        cx.notify();
    }

    // ---- drawing

    /// A button of the viewer that owns a focus handle; clicks and Enter / Space run `cmd`.
    fn button(&mut self, id: &str, label: &str, kind: Kind, enabled: bool, cmd: VCmd, in_guard: bool, cx: &mut Context<Self>) -> AnyElement {
        let handle = self.handles.get(id, cx);
        if enabled {
            if in_guard { self.guard_stops.push(handle.clone()) } else { self.stops.push(handle.clone()) }
        }
        let element = ui::focus_button(SharedString::from(id.to_string()), label.to_string(), kind, enabled, &handle, cx);
        if enabled { element.on_click(cx.listener(move |this, _, window, cx| this.run(cmd, window, cx))).into_any_element() } else { element.into_any_element() }
    }

    fn chip(&self, text: &str, warn: bool, cx: &App) -> Div {
        let pal = current(cx);
        let (fg, border, fill) = if warn { (pal.warn, pal.warn, pal.warn_soft) } else { (pal.muted, pal.line, pal.surface_2) };
        div().px(px(scale::SP_2)).py(px(1.)).rounded_full().border_1().border_color(color(border)).bg(color(fill)).text_size(px(scale::TEXT_XS)).text_color(color(fg)).whitespace_nowrap().child(text.to_string())
    }

    fn header(&mut self, head: &Head, cx: &mut Context<Self>) -> AnyElement {
        let pal = *current(cx);
        let (tag, tag_color, glyph) = match &head.source {
            ViewerSource::Local { .. } => ("LOCAL", pal.ok, Icon::Disk),
            ViewerSource::Bucket { .. } => ("SERVER", pal.accent, Icon::Server),
        };
        let editable = head.mode == ViewerMode::Edit;
        let tag = h_flex()
            .gap(px(4.))
            .px(px(5.))
            .py(px(3.))
            .flex_none()
            .items_center()
            .rounded(px(scale::RADIUS))
            .border_1()
            .border_color(color(tag_color))
            .text_color(color(tag_color))
            .text_size(px(10.))
            .font_weight(FontWeight::BOLD)
            .child(icon(glyph, 11., color(tag_color)))
            .child(tag);
        let mut bar = h_flex()
            .gap(px(scale::SP_2))
            .px(px(scale::SP_3))
            .py(px(scale::SP_2))
            .items_center()
            .bg(color(pal.surface_2))
            .border_b_1()
            .border_color(color(pal.line_soft))
            .child(tag)
            .child(
                div()
                    .id("viewer-title")
                    .debug_selector(|| "viewer-title".into())
                    .min_w_0()
                    .overflow_x_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(scale::TEXT_LG))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(head.name.clone()),
            )
            .child(self.chip(if editable { "Editing" } else { "Read only" }, false, cx));
        if head.dirty {
            bar = bar.child(
                h_flex()
                    .id("viewer-dirty")
                    .debug_selector(|| "viewer-dirty".into())
                    .gap(px(6.))
                    .items_center()
                    .child(div().size(px(8.)).rounded_full().bg(color(pal.warn)))
                    .child(self.chip("Unsaved changes", true, cx)),
            );
        }
        bar = bar.child(div().flex_1());
        if !editable {
            bar = bar.child(self.button("viewer-edit", "Edit", Kind::Secondary, true, VCmd::Edit, false, cx));
        } else {
            bar = bar.child(self.button("viewer-save-copy", "Save as copy", Kind::Secondary, !head.saving, VCmd::SaveAsCopy, false, cx));
            bar = bar.child(self.button("viewer-save", if head.saving { "Saving..." } else { "Save" }, Kind::Primary, head.dirty && !head.saving, VCmd::Save, false, cx));
        }
        let close_handle = self.handles.get("viewer-close", cx);
        self.stops.push(close_handle.clone());
        let close = h_flex()
            .id("viewer-close")
            .debug_selector(|| "viewer-close".into())
            .track_focus(&close_handle)
            .size(px(scale::CONTROL_H))
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(px(scale::RADIUS))
            .border_1()
            .border_color(color(pal.line))
            .bg(color(pal.surface))
            .cursor_pointer()
            .hover(move |this| this.bg(color(pal.surface_3)))
            .focus(move |this| ui::focus_ring(this, pal))
            .child(icon(Icon::Close, 12., color(pal.fg)))
            .on_click(cx.listener(|this, _, window, cx| this.run(VCmd::Close, window, cx)));
        bar.child(close).into_any_element()
    }

    fn json_state(&mut self, head: &Head) -> Option<Result<(), JsonError>> {
        if head.kind != FileKind::Json {
            return None;
        }
        let ui = self.ui.as_mut()?;
        if ui.json.as_ref().map(|(rev, _)| *rev) != Some(ui.text_rev) {
            let result = self.store.read(|state| state.session.as_ref().map(|session| validate_json(&session.text)))?;
            ui.json = Some((ui.text_rev, result));
        }
        ui.json.as_ref().map(|(_, result)| result.clone())
    }

    fn tools(&mut self, head: &Head, cx: &mut Context<Self>) -> AnyElement {
        let pal = *current(cx);
        let editable = head.mode == ViewerMode::Edit;
        let table = head.kind == FileKind::Csv && head.view == TextOrTable::Table;
        let mut bar = h_flex().gap(px(scale::SP_2)).flex_wrap().px(px(scale::SP_3)).py(px(scale::SP_2)).items_center().border_b_1().border_color(color(pal.line_soft)).text_size(px(scale::TEXT_SM));
        if head.kind == FileKind::Csv {
            let (text_handle, table_handle) = (self.handles.get("viewer-view-text", cx), self.handles.get("viewer-view-table", cx));
            self.stops.extend([text_handle.clone(), table_handle.clone()]);
            bar = bar.child(
                ui::segmented(cx)
                    .child(segment_option("viewer-view-text", "Text", !table, &text_handle, cx).on_click(cx.listener(|this, _, window, cx| this.run(VCmd::ViewText, window, cx))))
                    .child(segment_option("viewer-view-table", "Table", table, &table_handle, cx).on_click(cx.listener(|this, _, window, cx| this.run(VCmd::ViewTable, window, cx)))),
            );
            let mut delimiters = ui::segmented(cx);
            for delimiter in DELIMITERS {
                let id = format!("viewer-delim-{}", delimiter_name(delimiter));
                let handle = self.handles.get(&id, cx);
                self.stops.push(handle.clone());
                delimiters = delimiters.child(
                    segment_option(SharedString::from(id), delimiter_label(delimiter), head.delimiter == delimiter, &handle, cx).on_click(cx.listener(move |this, _, window, cx| this.run(VCmd::Delim(delimiter), window, cx))),
                );
            }
            bar = bar.child(ui::hint("Delimiter", scale::TEXT_SM, cx)).child(delimiters);
            if table {
                let handle = self.handles.get("viewer-header-row", cx);
                self.stops.push(handle.clone());
                bar = bar.child(toggle("viewer-header-row", "First row is a header", head.header_row, &handle, cx).on_click(cx.listener(|this, _, window, cx| this.run(VCmd::Header, window, cx))));
            }
        }
        if let Some(state) = self.json_state(head) {
            let (text, tone) = match &state {
                Ok(()) => ("Valid JSON".to_string(), pal.ok),
                Err(error) => (format!("Invalid JSON: line {}, column {}", error.line, error.column), pal.danger),
            };
            bar = bar.child(div().id("json-state").debug_selector(|| "json-state".into()).font_weight(FontWeight::SEMIBOLD).text_color(color(tone)).child(text));
            if state.is_err() {
                bar = bar.child(self.button("viewer-go-error", "Go to error", Kind::Secondary, true, VCmd::GoToError, false, cx));
            }
            let valid = state.is_ok();
            bar = bar.child(self.button("viewer-format", "Format", Kind::Secondary, editable && valid, VCmd::Format, false, cx));
            bar = bar.child(self.button("viewer-minify", "Minify", Kind::Secondary, editable && valid, VCmd::Minify, false, cx));
        }
        if table && editable {
            bar = bar
                .child(self.button("viewer-add-row", "Add row", Kind::Secondary, true, VCmd::AddRow, false, cx))
                .child(self.button("viewer-del-row", "Delete row", Kind::Secondary, true, VCmd::DelRow, false, cx))
                .child(self.button("viewer-add-col", "Add column", Kind::Secondary, true, VCmd::AddCol, false, cx))
                .child(self.button("viewer-del-col", "Delete column", Kind::Secondary, true, VCmd::DelCol, false, cx));
        }
        bar = bar.child(div().flex_1());
        if !table {
            let handle = self.handles.get("viewer-wrap", cx);
            self.stops.push(handle.clone());
            bar = bar.child(toggle("viewer-wrap", "Wrap lines", head.wrap, &handle, cx).on_click(cx.listener(|this, _, window, cx| this.run(VCmd::Wrap, window, cx))));
        }
        bar.into_any_element()
    }

    fn footer(&self, head: &Head, cx: &App) -> AnyElement {
        let pal = current(cx);
        let left: AnyElement = if !head.error.is_empty() && head.guard.is_none() {
            div().id("viewer-error").debug_selector(|| "viewer-error".into()).text_color(color(pal.danger)).font_weight(FontWeight::MEDIUM).child(head.error.clone()).into_any_element()
        } else {
            div().id("viewer-info").debug_selector(|| "viewer-info".into()).text_color(color(pal.muted)).child(info_line(head.bom, head.line_ending, head.text_bytes)).into_any_element()
        };
        let hint = if head.mode == ViewerMode::Edit { "Cmd/Ctrl+S saves, Esc closes" } else { "Esc closes" };
        h_flex()
            .justify_between()
            .gap(px(scale::SP_3))
            .px(px(scale::SP_3))
            .py(px(scale::SP_1))
            .bg(color(pal.surface_2))
            .border_t_1()
            .border_color(color(pal.line_soft))
            .text_size(px(scale::TEXT_XS))
            .child(left)
            .child(div().text_color(color(pal.muted)).child(hint))
            .into_any_element()
    }

    fn editor_body(&mut self, head: &Head, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let pal = *current(cx);
        let Some(ui) = self.ui.as_mut() else { return div().into_any_element() };
        if ui.wrap_applied != head.wrap {
            ui.wrap_applied = head.wrap;
            ui.editor.update(cx, |state, cx| state.set_soft_wrap(head.wrap, window, cx));
        }
        let editor = ui.editor.clone();
        self.stops.push(editor.focus_handle(cx));
        let editable = head.mode == ViewerMode::Edit;
        div()
            .id("viewer-editor")
            .debug_selector(|| "viewer-editor".into())
            .flex_1()
            .min_h_0()
            .bg(color(pal.surface))
            .child(div().id("viewer-editor-ring").debug_selector(|| "viewer-editor-ring".into()).size_full().child(Input::new(&editor).bordered(true).focus_bordered(true).disabled(!editable).h_full().font_family(FONT_MONO).text_size(px(scale::TEXT_SM))))
            .into_any_element()
    }

    fn guard_dialog(&mut self, head: &Head, guard: ViewerGuard, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let bucket = matches!(head.source, ViewerSource::Bucket { .. });
        let mut body = v_flex().gap(px(scale::SP_3));
        let (title, buttons, first): (&str, Vec<AnyElement>, &str) = match guard {
            ViewerGuard::Close => {
                body = body.child("This file has changes that are not saved yet.");
                let cancel = self.button("guard-cancel", "Cancel", Kind::Secondary, true, VCmd::GuardCancel, true, cx);
                let discard = self.button("guard-discard", "Discard", Kind::Danger, true, VCmd::Discard, true, cx);
                let save = self.button("guard-save", "Save", Kind::Primary, !head.saving, VCmd::GuardSave, true, cx);
                ("Unsaved changes", vec![cancel, discard, save], "guard-cancel")
            }
            ViewerGuard::Conflict => {
                let text = if bucket {
                    "This object was changed on the server after you opened it. Saving over it would lose that change."
                } else {
                    "This file was changed on disk after you opened it. Saving over it would lose that change."
                };
                body = body.child(ui::message(text, Tone::Caution, cx));
                if !head.error.is_empty() {
                    body = body.child(ui::message(head.error.clone(), Tone::Alert, cx));
                }
                let overwrite = self.button("guard-overwrite", "Overwrite", Kind::Danger, !head.saving, VCmd::Overwrite, true, cx);
                let copy = self.button("guard-save-copy", "Save as copy", Kind::Secondary, !head.saving, VCmd::SaveAsCopy, true, cx);
                let cancel = self.button("guard-cancel", "Cancel", Kind::Secondary, true, VCmd::GuardCancel, true, cx);
                (if bucket { "Object changed on the server" } else { "File changed on disk" }, vec![overwrite, copy, cancel], "guard-cancel")
            }
            ViewerGuard::InvalidJson => {
                body = body.child(ui::message("The text is not valid JSON. You can still save it, for example while you are in the middle of an edit.", Tone::Caution, cx));
                let cancel = self.button("guard-cancel", "Cancel", Kind::Secondary, true, VCmd::GuardCancel, true, cx);
                let anyway = self.button("guard-save-anyway", "Save anyway", Kind::Primary, !head.saving, VCmd::SaveAnyway, true, cx);
                ("Save invalid JSON?", vec![cancel, anyway], "guard-cancel")
            }
            ViewerGuard::CopyName => {
                body = body.child("Name of the new object, next to the original:");
                if let Some(input) = self.copy_input(&head.name, window, cx) {
                    self.guard_stops.push(input.focus_handle(cx));
                    body = body.child(ui::input(&input, cx));
                }
                if !head.error.is_empty() {
                    body = body.child(ui::message(head.error.clone(), Tone::Alert, cx));
                }
                let cancel = self.button("guard-cancel", "Cancel", Kind::Secondary, true, VCmd::GuardCancel, true, cx);
                let save = self.button("guard-submit-copy", "Save copy", Kind::Primary, !head.saving, VCmd::SubmitCopy, true, cx);
                ("Save as copy", vec![cancel, save], "")
            }
        };
        if self.ui.as_ref().is_some_and(|ui| ui.guard_seen != Some(guard)) {
            if let Some(ui) = self.ui.as_mut() {
                ui.guard_seen = Some(guard);
            }
            match (guard, self.ui.as_ref().and_then(|ui| ui.copy_input.clone())) {
                (ViewerGuard::CopyName, Some(input)) => input.update(cx, |state, cx| state.focus(window, cx)),
                _ => {
                    let handle = self.handles.get(first, cx);
                    window.focus(&handle);
                }
            }
        }
        let boxed = modal_box(460., cx).id("viewer-guard").debug_selector(|| "viewer-guard".into()).child(modal_title(title)).child(body).child(h_flex().gap(px(scale::SP_2)).justify_end().flex_wrap().children(buttons));
        scrim(cx).child(boxed).into_any_element()
    }

    fn copy_input(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) -> Option<Entity<InputState>> {
        let ui = self.ui.as_mut()?;
        if ui.copy_input.is_none() {
            let initial = copy_name(name);
            let input = cx.new(|cx| InputState::new(window, cx).default_value(initial));
            let sub = cx.subscribe_in(&input, window, |this, _input, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.run(VCmd::SubmitCopy, window, cx);
                }
            });
            ui.copy_input = Some(input);
            ui.subs.push(sub);
        }
        ui.copy_input.clone()
    }

    #[cfg(test)]
    pub fn ui_editor(&self) -> Option<Entity<InputState>> {
        self.ui.as_ref().map(|ui| ui.editor.clone())
    }

    #[cfg(test)]
    pub fn set_active_for_test(&mut self, row: usize, col: usize) {
        if let Some(ui) = self.ui.as_mut() {
            ui.grid.active = (row, col);
        }
    }

    /// Tests: whether any widget exists (it holds the file text).
    #[cfg(test)]
    pub fn has_widgets(&self) -> bool {
        self.ui.is_some()
    }

    /// Tests: what the editor widget holds right now.
    #[cfg(test)]
    pub fn editor_text(&self, cx: &App) -> Option<String> {
        self.ui.as_ref().map(|ui| ui.editor.read(cx).value().to_string())
    }
}

fn delimiter_name(delimiter: Delimiter) -> &'static str {
    match delimiter {
        Delimiter::Comma => "comma",
        Delimiter::Semicolon => "semicolon",
        Delimiter::Tab => "tab",
        Delimiter::Pipe => "pipe",
    }
}

fn delimiter_label(delimiter: Delimiter) -> &'static str {
    match delimiter {
        Delimiter::Comma => "Comma ,",
        Delimiter::Semicolon => "Semicolon ;",
        Delimiter::Tab => "Tab",
        Delimiter::Pipe => "Pipe |",
    }
}

impl Render for ViewerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(head) = self.head() else {
            self.ui = None;
            return div().into_any_element();
        };
        if self.ui.is_none() {
            self.build_ui(&head, window, cx);
        }
        if head.guard.is_none() && self.ui.as_ref().is_some_and(|ui| ui.guard_seen.is_some()) {
            // the question went away: the keyboard goes back to the editor
            if let Some(ui) = self.ui.as_mut() {
                ui.guard_seen = None;
                ui.editor.update(cx, |state, cx| state.focus(window, cx));
            }
        }
        self.stops.clear();
        self.guard_stops.clear();
        let pal = *current(cx);
        let header = self.header(&head, cx);
        let tools = self.tools(&head, cx);
        let table = head.kind == FileKind::Csv && head.view == TextOrTable::Table;
        let body = if table { self.csv_body(&head, window, cx) } else { self.editor_body(&head, window, cx) };
        let footer = self.footer(&head, cx);
        let root = self.ui.as_ref().map(|ui| ui.root.clone());
        let viewer = v_flex()
            .id("viewer")
            .debug_selector(|| "viewer".into())
            .w_full()
            .max_w(px(1200.))
            .h_full()
            .overflow_hidden()
            .bg(color(pal.surface))
            .border_1()
            .border_color(color(pal.line))
            .rounded(px(scale::RADIUS_LG))
            .shadow(vec![gpui::BoxShadow { color: crate::theme::shadow_color(cx), offset: gpui::point(px(0.), px(8.)), blur_radius: px(24.), spread_radius: px(0.) }])
            .child(header)
            .child(tools)
            .child(body)
            .child(footer);
        // the keys sit on the layer that holds the viewer and its question, so a focused question button reaches them
        let mut layer = div()
            .id("viewer-layer")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .when_some(root, |this, root| this.track_focus(&root))
            .key_context(DIALOG_CONTEXT)
            .on_action(cx.listener(|this, _: &DialogTab, window, cx| this.on_tab(false, window, cx)))
            .on_action(cx.listener(|this, _: &DialogBackTab, window, cx| this.on_tab(true, window, cx)))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.on_key(event, window, cx)))
            .child(scrim(cx).child(viewer));
        if let Some(guard) = head.guard {
            layer = layer.child(self.guard_dialog(&head, guard, window, cx));
        }
        layer.into_any_element()
    }
}
