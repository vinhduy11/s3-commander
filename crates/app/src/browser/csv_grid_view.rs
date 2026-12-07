//! The CSV Table view of the viewer (`csv_table.tsx`): a virtualised grid (only the visible rows are built,
//! every column of a visible row is drawn: columns are 160 px wide and the grid scrolls sideways), with one
//! cell edit input at a time. Edits go through the CSV model (`viewer::csv`), so only the edited cell's text
//! changes in the file; the new text is handed to `ViewerFlow::set_text`.
//!
//! Keys on the grid: arrows, Home, End, PageUp, PageDown move the active cell; Enter or F2 (or a double click)
//! edits it, a printable key starts an edit with that text. In a cell: Enter commits and moves down, Tab
//! commits and moves right (Shift+Tab left), Esc cancels, leaving the cell commits.

use std::ops::Range;

use gpui::prelude::FluentBuilder;
use gpui::{AnyElement, AppContext, Context, Entity, FocusHandle, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, ParentElement, ScrollStrategy, StatefulInteractiveElement, Styled, UniformListScrollHandle, Window, div, px, uniform_list};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::scroll::Scrollbar;
use gpui_component::{h_flex, v_flex};

use crate::browser::viewer_view::{Head, VCmd, ViewerView};
use crate::theme::{FONT_MONO, color, current, scale};
use crate::viewer::csv::{CsvModel, Delimiter, column_count, delete_column, delete_row, insert_column, insert_row, parse_csv, serialize_csv, set_cell};
use crate::viewer::viewer_store::ViewerMode;

pub const ROW_H: f32 = 26.;
pub const COL_W: f32 = 160.;
pub const GUTTER_W: f32 = 48.;

struct Cache {
    rev: u64,
    delimiter: Delimiter,
    model: CsvModel,
}

struct CellEdit {
    row: usize,
    col: usize,
    input: Entity<InputState>,
    _sub: gpui::Subscription,
}

pub struct CsvGrid {
    cache: Option<Cache>,
    /// The active cell as (model row, column).
    pub(super) active: (usize, usize),
    cell: Option<CellEdit>,
    scroll: UniformListScrollHandle,
    focus: Option<FocusHandle>,
    /// A cell edit ended by key: the keyboard goes back to the grid (its input is gone, and Cmd+S needs a focus inside the viewer).
    refocus: bool,
}

impl Default for CsvGrid {
    fn default() -> Self {
        Self { cache: None, active: (0, 0), cell: None, scroll: UniformListScrollHandle::new(), focus: None, refocus: false }
    }
}

impl CsvGrid {
    #[cfg(test)]
    pub fn scroll_handle(&self) -> UniformListScrollHandle {
        self.scroll.clone()
    }

    pub fn model(&self) -> Option<&CsvModel> {
        self.cache.as_ref().map(|cache| &cache.model)
    }
}

impl ViewerView {
    /// Parses the text again only when this view changed it or the delimiter changed.
    fn grid_model(&mut self, delimiter: Delimiter) -> Option<&CsvModel> {
        let store = self.store.clone();
        let ui = self.ui.as_mut()?;
        let stale = ui.grid.cache.as_ref().is_none_or(|cache| cache.rev != ui.text_rev || cache.delimiter != delimiter);
        if stale {
            let model = store.read(|state| state.session.as_ref().map(|session| parse_csv(&session.text, delimiter)))?;
            ui.grid.cache = Some(Cache { rev: ui.text_rev, delimiter, model });
        }
        ui.grid.cache.as_ref().map(|cache| &cache.model)
    }

    fn clamp(&self, row: i64, col: i64) -> (usize, usize) {
        let model = self.ui.as_ref().and_then(|ui| ui.grid.model());
        let last_row = model.map_or(0, |model| model.rows.len().saturating_sub(1));
        let cols = model.map_or(1, |model| column_count(model).max(1));
        (row.clamp(0, last_row as i64) as usize, col.clamp(0, cols as i64 - 1) as usize)
    }

    fn set_active(&mut self, row: i64, col: i64, cx: &mut Context<Self>) {
        let first = usize::from(self.store.read(|state| state.session.as_ref().is_some_and(|session| session.header_row)));
        let moving_up = row < self.ui.as_ref().map_or(0, |ui| ui.grid.active.0 as i64);
        let at = self.clamp(row, col);
        if let Some(ui) = self.ui.as_mut() {
            ui.grid.active = at;
            if at.0 >= first {
                ui.grid.scroll.scroll_to_item(at.0 - first, if moving_up { ScrollStrategy::Top } else { ScrollStrategy::Bottom });
            }
        }
        cx.notify();
    }

    fn editable(&self) -> bool {
        self.store.read(|state| state.session.as_ref().is_some_and(|session| session.mode == ViewerMode::Edit))
    }

    fn start_cell_edit(&mut self, row: usize, col: usize, initial: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        self.commit_cell_then_move(0, 0, cx);
        let Some(model) = self.ui.as_ref().and_then(|ui| ui.grid.model()) else { return };
        if model.rows.is_empty() {
            return;
        }
        let draft = initial.unwrap_or_else(|| model.rows.get(row).and_then(|cells| cells.get(col)).cloned().unwrap_or_default());
        let input = cx.new(|cx| InputState::new(window, cx).default_value(draft));
        let sub = cx.subscribe_in(&input, window, |this, input, event: &InputEvent, _window, cx| match event {
            InputEvent::PressEnter { .. } => {
                this.commit_cell_then_move(1, 0, cx);
            }
            InputEvent::Blur if this.ui.as_ref().and_then(|ui| ui.grid.cell.as_ref()).is_some_and(|cell| &cell.input == input) => {
                this.commit_cell_then_move(0, 0, cx);
                if let Some(ui) = this.ui.as_mut() {
                    ui.grid.refocus = false; // the focus went somewhere on purpose
                }
            }
            _ => {}
        });
        // after the click: the grid takes the focus on mouse down, after this handler ran
        let focus_input = input.clone();
        window.defer(cx, move |window, cx| focus_input.update(cx, |state, cx| state.focus(window, cx)));
        if let Some(ui) = self.ui.as_mut() {
            ui.grid.active = (row, col);
            ui.grid.cell = Some(CellEdit { row, col, input, _sub: sub });
        }
        cx.notify();
    }

    /// Esc in a cell: the draft is dropped. Returns whether a cell was being edited.
    pub(super) fn cancel_cell(&mut self, cx: &mut Context<Self>) -> bool {
        let editing = self.ui.as_mut().is_some_and(|ui| ui.grid.cell.take().is_some());
        if editing {
            if let Some(ui) = self.ui.as_mut() {
                ui.grid.refocus = true;
            }
            cx.notify();
        }
        editing
    }

    /// Commits the cell being edited (a no-op change keeps the quoting) and moves the active cell by
    /// (`down`, `right`). Returns whether a cell was being edited.
    pub(super) fn commit_cell_then_move(&mut self, down: i64, right: i64, cx: &mut Context<Self>) -> bool {
        let Some(cell) = self.ui.as_mut().and_then(|ui| ui.grid.cell.take()) else { return false };
        if let Some(ui) = self.ui.as_mut() {
            ui.grid.refocus = true;
        }
        let draft = cell.input.read(cx).value().to_string();
        // no copy of the model unless the cell really changed (a 50k row model is several MB)
        let current = self.ui.as_ref().and_then(|ui| ui.grid.model()).and_then(|model| model.rows.get(cell.row)).and_then(|cells| cells.get(cell.col)).cloned().unwrap_or_default();
        if current != draft {
            let next = self.ui.as_ref().and_then(|ui| ui.grid.model()).map(|model| set_cell(model, cell.row, cell.col, &draft));
            if let Some(next) = next {
                self.apply_model(next, cx);
            }
        }
        self.set_active(cell.row as i64 + down, cell.col as i64 + right, cx);
        true
    }

    /// The model became the text: hand it to the flow and remember it, so the next frame does not parse it.
    fn apply_model(&mut self, model: CsvModel, cx: &mut Context<Self>) {
        let text = serialize_csv(&model);
        self.flow.set_text(&text);
        if let Some(ui) = self.ui.as_mut() {
            ui.text_rev += 1;
            ui.editor_stale = true;
            ui.grid.cache = Some(Cache { rev: ui.text_rev, delimiter: model.delimiter, model });
        }
        cx.notify();
    }

    /// Add row / Delete row / Add column / Delete column on the active cell.
    pub(super) fn grid_edit(&mut self, cmd: VCmd, cx: &mut Context<Self>) {
        self.commit_cell_then_move(0, 0, cx);
        let Some(mut model) = self.ui.as_ref().and_then(|ui| ui.grid.model()).cloned() else { return };
        let (row, col) = self.ui.as_ref().map_or((0, 0), |ui| ui.grid.active);
        // an empty file has no cell to be next to: the first row (or column) starts it
        if model.rows.is_empty() && matches!(cmd, VCmd::AddRow | VCmd::AddCol) {
            model = insert_row(&model, 0);
            if cmd == VCmd::AddRow {
                self.apply_model(model, cx);
                return self.set_active(0, 0, cx);
            }
        }
        // the active cell can be past the end after the grid shrank: act on the last one
        let (row, col) = (row.min(model.rows.len().saturating_sub(1)), col.min(column_count(&model).saturating_sub(1)));
        let cols = column_count(&model).max(1);
        let (next, then) = match cmd {
            VCmd::AddRow => (insert_row(&model, row + 1), (row as i64 + 1, col as i64)),
            VCmd::DelRow if !model.rows.is_empty() => (delete_row(&model, row), (row as i64, col as i64)),
            VCmd::AddCol => (insert_column(&model, col + 1), (row as i64, col as i64 + 1)),
            VCmd::DelCol if cols > 1 => (delete_column(&model, col), (row as i64, col as i64)),
            _ => return,
        };
        self.apply_model(next, cx);
        self.set_active(then.0, then.1, cx);
    }

    fn on_grid_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.ui.as_ref().is_some_and(|ui| ui.grid.cell.is_some()) {
            return; // the cell's input owns the keys
        }
        let modifiers = event.keystroke.modifiers;
        if modifiers.secondary() || modifiers.alt {
            return;
        }
        let (row, col) = self.ui.as_ref().map_or((0, 0), |ui| ui.grid.active);
        let (row_i, col_i) = (row as i64, col as i64);
        let cols = self.ui.as_ref().and_then(|ui| ui.grid.model()).map_or(1, |model| column_count(model).max(1)) as i64;
        let moved = match event.keystroke.key.as_str() {
            "down" => Some((row_i + 1, col_i)),
            "up" => Some((row_i - 1, col_i)),
            "right" => Some((row_i, col_i + 1)),
            "left" => Some((row_i, col_i - 1)),
            "home" => Some((row_i, 0)),
            "end" => Some((row_i, cols - 1)),
            "pagedown" => Some((row_i + 10, col_i)),
            "pageup" => Some((row_i - 10, col_i)),
            _ => None,
        };
        if let Some((to_row, to_col)) = moved {
            cx.stop_propagation();
            return self.set_active(to_row, to_col, cx);
        }
        match (event.keystroke.key.as_str(), event.keystroke.key_char.as_deref()) {
            ("enter" | "f2", _) if !event.is_held => {
                cx.stop_propagation();
                self.start_cell_edit(row, col, None, window, cx);
            }
            (_, Some(typed)) if typed.chars().count() == 1 && !typed.chars().all(char::is_control) && typed != " " || typed_space(event) => {
                cx.stop_propagation();
                self.start_cell_edit(row, col, Some(event.keystroke.key_char.clone().unwrap_or_default()), window, cx);
            }
            _ => {}
        }
    }

    fn on_cell_down(&mut self, row: usize, col: usize, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let editing_here = self.ui.as_ref().and_then(|ui| ui.grid.cell.as_ref()).is_some_and(|cell| (cell.row, cell.col) == (row, col));
        if editing_here {
            return;
        }
        self.commit_cell_then_move(0, 0, cx);
        if let Some(ui) = self.ui.as_mut() {
            ui.grid.active = (row, col);
            if let Some(focus) = ui.grid.focus.clone() {
                window.focus(&focus);
            }
        }
        if event.click_count >= 2 {
            self.start_cell_edit(row, col, None, window, cx);
        }
        cx.notify();
    }

    /// One row of the grid (header or body), `row` being the model row.
    fn grid_row(&self, row: usize, model_cols: usize, header: bool, cx: &mut Context<Self>) -> AnyElement {
        let pal = *current(cx);
        let Some(ui) = self.ui.as_ref() else { return div().into_any_element() };
        let Some(model) = ui.grid.model() else { return div().into_any_element() };
        let active = ui.grid.active;
        let width = GUTTER_W + model_cols as f32 * COL_W;
        let mut line = h_flex()
            .id(("grid-row", if header { usize::MAX } else { row }))
            .w(px(width))
            .h(px(ROW_H))
            .flex_none()
            .border_b_1()
            .border_color(color(if header { pal.line } else { pal.line_soft }))
            .when(header, |this| this.bg(color(pal.surface_2)).font_weight(FontWeight::SEMIBOLD))
            .child(div().w(px(GUTTER_W)).h_full().flex_none().flex().items_center().justify_end().px(px(scale::SP_2)).bg(color(pal.surface_2)).border_r_1().border_color(color(pal.line_soft)).text_size(px(scale::TEXT_XS)).text_color(color(pal.muted)).font_family(FONT_MONO).child((row + 1).to_string()));
        for col in 0..model_cols {
            let text = model.rows.get(row).and_then(|cells| cells.get(col)).cloned().unwrap_or_default();
            let selected = active == (row, col);
            let editing = ui.grid.cell.as_ref().filter(|cell| (cell.row, cell.col) == (row, col)).map(|cell| cell.input.clone());
            let mut cell = div()
                .id(("grid-cell", row * 4096 + col))
                .debug_selector(move || format!("cell-{row}-{col}"))
                .w(px(COL_W))
                .h_full()
                .flex_none()
                .flex()
                .items_center()
                .px(px(scale::SP_2))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .border_r_1()
                .border_color(color(pal.line_soft))
                .font_family(FONT_MONO)
                .text_size(px(scale::TEXT_SM))
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, event: &MouseDownEvent, window, cx| this.on_cell_down(row, col, event, window, cx)));
            if selected {
                cell = cell.bg(color(pal.accent_soft)).border_1().border_color(color(pal.accent));
            }
            cell = match editing {
                Some(input) => cell.p_0().child(Input::new(&input).appearance(false).bordered(false).focus_bordered(false).w_full().h_full().text_size(px(scale::TEXT_SM))),
                None => cell.child(text),
            };
            line = line.child(cell);
        }
        line.into_any_element()
    }

    /// The grid under the options row.
    pub(super) fn csv_body(&mut self, head: &Head, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let pal = *current(cx);
        let Some(model) = self.grid_model(head.delimiter).cloned_summary() else { return div().into_any_element() };
        let (row_count, cols) = (model.0, model.1.max(1));
        let first = usize::from(head.header_row);
        let body_rows = row_count.saturating_sub(first);
        let Some(ui) = self.ui.as_mut() else { return div().into_any_element() };
        let focus = ui.grid.focus.get_or_insert_with(|| cx.focus_handle().tab_stop(true)).clone();
        let scroll = ui.grid.scroll.clone();
        let width = GUTTER_W + cols as f32 * COL_W;
        self.stops.push(focus.clone());
        if ui_refocus(self) {
            window.focus(&focus);
        }
        let header = (head.header_row && row_count > 0).then(|| self.grid_row(0, cols, true, cx));
        let list = uniform_list("csv-rows", body_rows, cx.processor(move |this: &mut Self, range: Range<usize>, _window, cx| range.map(|ix| this.grid_row(first + ix, cols, false, cx)).collect::<Vec<_>>()))
            .track_scroll(scroll.clone())
            .w(px(width))
            .flex_1();
        let grid = v_flex()
            .id("csv-grid")
            .debug_selector(|| "csv-grid".into())
            .track_focus(&focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.on_grid_key(event, window, cx)))
            .h_full()
            .w(px(width))
            .flex_none()
            .children(header)
            .child(list)
            .when(row_count == 0, |this| this.child(div().p(px(scale::SP_4)).text_color(color(pal.muted)).child("Empty file.")))
            .border_2()
            .border_color(gpui::transparent_black())
            .focus(move |this| this.border_color(color(pal.accent)));
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .bg(color(pal.surface))
            .child(div().id("csv-scroll").size_full().overflow_x_scroll().child(grid))
            .child(div().absolute().top_0().right_0().bottom_0().w(px(10.)).child(Scrollbar::vertical(&scroll)))
            .into_any_element()
    }
}

fn typed_space(event: &KeyDownEvent) -> bool {
    event.keystroke.key_char.as_deref() == Some(" ")
}

/// (row count, column count) of a model without cloning it.
trait Summary {
    fn cloned_summary(self) -> Option<(usize, usize)>;
}

impl Summary for Option<&CsvModel> {
    fn cloned_summary(self) -> Option<(usize, usize)> {
        self.map(|model| (model.rows.len(), column_count(model)))
    }
}

/// Takes the "go back to the grid" flag.
fn ui_refocus(view: &mut ViewerView) -> bool {
    view.ui.as_mut().is_some_and(|ui| std::mem::take(&mut ui.grid.refocus))
}
