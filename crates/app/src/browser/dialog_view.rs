//! The operation dialogs as GPUI (`modal.tsx`, `ops_dialogs.tsx`, `pattern_dialog.tsx`): one scrim and box
//! shell, a focus trap (Tab and Shift+Tab stay inside, the first control gets the focus when the dialog
//! opens, the active panel gets it back when it closes), Esc cancels, Enter confirms. What each dialog
//! offers is decided in `dialog_spec`; this file draws it and runs the `DialogCmd` a button or key asks for.

use std::time::Duration;

use gpui::prelude::FluentBuilder;
use gpui::{Animation, AnimationExt, AnyElement, AppContext, Context, Div, Entity, SharedString, FocusHandle, Focusable, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, ParentElement, StatefulInteractiveElement, Styled, Subscription, Transformation, Window, div, percentage, px};
use gpui_component::input::{InputEvent, InputState, SelectAll};
use gpui_component::theme::Theme;
use gpui_component::{h_flex, v_flex};
use s3_commander_core::transfer_plan::Location;

use crate::browse::navigation::{format_date, format_size};
use crate::browser::browser_view::BrowserView;
use crate::browser::dialog_spec::{BtnSpec, DialogCmd, Spec, dialog_key, spec};
use crate::browser::{DIALOG_CONTEXT, DialogBackTab, DialogTab};
use crate::icons::{Icon, icon};
use crate::ops::ops_store::Dialog;
use crate::theme::{FONT_MONO, color, current, scale, shadow_color};
use crate::ui::{self, Tone};

const MAX_LISTED_ITEMS: usize = 5;

/// Focus and text field of the open dialog; rebuilt whenever `dialog_key` changes.
pub struct DialogUi {
    key: String,
    pub(super) spec: Spec,
    root: FocusHandle,
    /// One per button of `spec.buttons()`, in the same order.
    pub(super) buttons: Vec<FocusHandle>,
    input: Option<Entity<InputState>>,
    /// Frames drawn so far with a text to select (the field is in the dispatch tree from the second one on).
    select_frames: Option<u8>,
    _subs: Vec<Subscription>,
}

fn location_label(location: &Location) -> String {
    match location {
        Location::Local { path } => path.clone(),
        Location::Bucket { bucket, prefix } => format!("{bucket}/{prefix}"),
    }
}

fn size_and_date(size: Option<u64>, modified: Option<i64>) -> String {
    let size = size.map_or_else(|| "unknown size".to_string(), format_size);
    let date = format_date(modified);
    if date.is_empty() { size } else { format!("{size}  {date}") }
}

impl BrowserView {
    pub fn modal_open(&self) -> bool {
        self.overlay_open()
    }

    /// Called every frame: a new (or changed) dialog gets its focus and text field, a closed one gives the focus back.
    pub(super) fn sync_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dialog = self.ops.store.dialog();
        let key = dialog.as_ref().map(dialog_key);
        if key.as_deref() == self.dialog_ui.as_ref().map(|ui| ui.key.as_str()) {
            return;
        }
        match dialog {
            None => {
                self.dialog_ui = None;
                let side = self.store.read(|state| state.active);
                window.focus(&self.ui[crate::browser::browser_view::side_ix(side)].focus);
            }
            Some(dialog) => self.dialog_ui = Some(self.build_dialog_ui(&dialog, key.unwrap_or_default(), window, cx)),
        }
    }

    fn build_dialog_ui(&mut self, dialog: &Dialog, key: String, window: &mut Window, cx: &mut Context<Self>) -> DialogUi {
        let spec = spec(dialog, true);
        let root = cx.focus_handle();
        let buttons: Vec<FocusHandle> = spec.buttons().map(|_| cx.focus_handle().tab_stop(true)).collect();
        let mut subs = Vec::new();
        let input = spec.has_input.then(|| {
            let (initial, placeholder) = match dialog {
                Dialog::Name { initial, .. } => (initial.clone(), ""),
                _ => (String::new(), "*.csv  report-??.txt"),
            };
            let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder).default_value(initial));
            subs.push(cx.subscribe_in(&input, window, |this, _input, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => {
                    if let Some(cmd) = this.dialog_ui.as_ref().and_then(|ui| ui.spec.enter) {
                        this.run_dialog_cmd(cmd, window, cx);
                    }
                }
                InputEvent::Change => cx.notify(),
                _ => {}
            }));
            input
        });
        match &input {
            Some(input) => {
                input.update(cx, |state, cx| state.focus(window, cx));
            }
            None => {
                let first = spec.buttons().position(|button| button.autofocus).and_then(|ix| buttons.get(ix));
                window.focus(first.unwrap_or(&root));
            }
        }
        let select_frames = matches!(dialog, Dialog::Name { initial, .. } if !initial.is_empty()).then_some(0);
        DialogUi { key, spec, root, buttons, input, select_frames, _subs: subs }
    }

    /// Rename starts with the old name selected, so typing replaces it. The text field only exists in the
    /// dispatch tree after it was drawn once, so the selection is asked for during the second frame.
    fn select_name_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(frames) = self.dialog_ui.as_mut().and_then(|ui| ui.select_frames.as_mut()) else { return };
        *frames += 1;
        if *frames < 2 {
            cx.notify();
            return;
        }
        if let Some(ui) = self.dialog_ui.as_mut() {
            ui.select_frames = None;
        }
        window.defer(cx, |window, cx| window.dispatch_action(Box::new(SelectAll), cx));
    }

    pub(super) fn pattern_text(&self, cx: &gpui::App) -> String {
        self.dialog_ui.as_ref().and_then(|ui| ui.input.as_ref()).map(|input| input.read(cx).value().to_string()).unwrap_or_default()
    }

    /// Runs what a dialog button or key asks for. Flows that wait for the backend run as GPUI tasks.
    pub(super) fn run_dialog_cmd(&mut self, cmd: DialogCmd, _window: &mut Window, cx: &mut Context<Self>) {
        let flow = self.ops.flow.clone();
        let text = self.pattern_text(cx);
        match cmd {
            DialogCmd::Cancel => flow.cancel_dialog(),
            DialogCmd::ConfirmDelete => cx.spawn(async move |_, _| flow.confirm_delete().await).detach(),
            DialogCmd::ConfirmPlan => cx.spawn(async move |_, _| flow.confirm_plan().await).detach(),
            DialogCmd::Resolve(policy) => cx.spawn(async move |_, _| flow.resolve_conflict(policy).await).detach(),
            DialogCmd::ResolveAll(policy) => cx.spawn(async move |_, _| flow.resolve_all_conflicts(policy).await).detach(),
            DialogCmd::SubmitName => cx.spawn(async move |_, _| flow.submit_name(&text).await).detach(),
            DialogCmd::ApplyPattern => {
                flow.apply_pattern(&text);
            }
        }
        cx.notify();
    }

    fn focused_button(&self, window: &Window) -> Option<DialogCmd> {
        let ui = self.dialog_ui.as_ref()?;
        let ix = ui.buttons.iter().position(|handle| handle.is_focused(window))?;
        ui.spec.buttons().nth(ix).filter(|button| button.enabled).map(|button| button.cmd)
    }

    /// Esc and Enter. Every key stays inside the dialog (`event.stopPropagation()` in `Modal`).
    pub(super) fn on_dialog_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // Typed text must reach the text field, so only the keys handled here stop; the browser's root
        // handler stops every other command key while a dialog is open.
        let Some(ui) = self.dialog_ui.as_ref() else { return };
        match event.keystroke.key.as_str() {
            "escape" if ui.spec.esc => {
                cx.stop_propagation();
                self.run_dialog_cmd(DialogCmd::Cancel, window, cx)
            }
            "enter" => {
                cx.stop_propagation();
                if event.is_held {
                    return; // a held Enter never confirms
                }
                // A text field reports Enter itself (`InputEvent::PressEnter`).
                if ui.input.as_ref().is_some_and(|input| input.focus_handle(cx).is_focused(window)) {
                    return;
                }
                let cmd = self.focused_button(window).or(ui.spec.enter);
                if let Some(cmd) = cmd {
                    self.run_dialog_cmd(cmd, window, cx);
                }
            }
            _ => {}
        }
    }

    /// Tab and Shift+Tab walk the dialog's controls and wrap around at both ends.
    pub(super) fn dialog_tab(&mut self, backwards: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ui) = self.dialog_ui.as_ref() else { return };
        let mut stops: Vec<FocusHandle> = ui.input.iter().map(|input| input.focus_handle(cx)).collect();
        stops.extend(ui.spec.buttons().zip(&ui.buttons).filter(|(button, _)| button.enabled).map(|(_, handle)| handle.clone()));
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
        cx.notify();
    }

    fn dialog_button(&self, ix: usize, button: &BtnSpec, cx: &mut Context<Self>) -> AnyElement {
        let Some(ui) = self.dialog_ui.as_ref() else { return div().into_any_element() };
        let cmd = button.cmd;
        let element = ui::focus_button(SharedString::from(format!("dialog-{}", button.label.to_lowercase().replace(' ', "-"))), button.label.clone(), button.kind, button.enabled, &ui.buttons[ix], cx);
        if button.enabled {
            element.on_click(cx.listener(move |this, _, window, cx| this.run_dialog_cmd(cmd, window, cx))).into_any_element()
        } else {
            element.into_any_element()
        }
    }

    /// The scrim with the dialog box, or nothing while no dialog is open.
    pub(super) fn dialog_view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.sync_dialog(window, cx);
        self.select_name_text(window, cx);
        let dialog = self.ops.store.dialog()?;
        let p = *current(cx);
        let count = self.ops.flow.pattern_preview(&self.pattern_text(cx));
        let can_apply = count.is_none_or(|count| count.can_apply());
        // The pattern button follows the live count, which the stored spec cannot know.
        let spec = spec(&dialog, can_apply);
        self.dialog_ui.as_mut()?.spec = spec.clone();
        let ui = self.dialog_ui.as_ref()?;
        let root = ui.root.clone();
        let body = self.dialog_body(&dialog, count.map(|count| count.text()), cx);
        let mut ix = 0;
        let mut rows = Vec::new();
        for row in &spec.rows {
            let mut line = h_flex().gap(px(scale::SP_2)).justify_end().flex_wrap();
            for button in row {
                line = line.child(self.dialog_button(ix, button, cx));
                ix += 1;
            }
            rows.push(line);
        }
        let shadow = shadow_color(cx);
        let boxed = v_flex()
            .id("dialog")
            .debug_selector(|| "dialog".into())
            .track_focus(&root)
            .key_context(DIALOG_CONTEXT)
            .on_action(cx.listener(|this, _: &DialogTab, window, cx| this.dialog_tab(false, window, cx)))
            .on_action(cx.listener(|this, _: &DialogBackTab, window, cx| this.dialog_tab(true, window, cx)))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.on_dialog_key(event, window, cx)))
            .w(px(460.))
            .max_w_full()
            .max_h_full()
            .overflow_y_scroll()
            .gap(px(scale::SP_3))
            .p(px(scale::SP_4))
            .bg(color(p.surface))
            .border_1()
            .border_color(color(p.line))
            .rounded(px(scale::RADIUS_LG))
            .shadow(vec![gpui::BoxShadow { color: shadow, offset: gpui::point(px(0.), px(8.)), blur_radius: px(24.), spread_radius: px(0.) }])
            .child(div().id("dialog-title").text_size(px(scale::TEXT_LG)).font_weight(FontWeight::SEMIBOLD).child(spec.title.clone()))
            .child(body)
            .children(rows);
        Some(scrim(cx).child(boxed).into_any_element())
    }

    fn dialog_body(&self, dialog: &Dialog, count: Option<String>, cx: &mut Context<Self>) -> gpui::AnyElement {
        let p = *current(cx);
        let input = || self.dialog_ui.as_ref().and_then(|ui| ui.input.clone());
        let body: Div = match dialog {
            Dialog::Delete { items, location, permanent, .. } => {
                let mut list = v_flex().gap(px(2.)).p(px(scale::SP_2)).font_family(FONT_MONO).text_size(px(scale::TEXT_SM)).bg(color(p.surface_2)).border_1().border_color(color(p.line_soft)).rounded(px(scale::RADIUS)).max_h(px(220.));
                for item in items.iter().take(MAX_LISTED_ITEMS) {
                    list = list.child(div().child(format!("{}{}", item.name, if item.is_dir { "/" } else { "" })));
                }
                if items.len() > MAX_LISTED_ITEMS {
                    list = list.child(div().text_color(color(p.muted)).child(format!("and {} more", items.len() - MAX_LISTED_ITEMS)));
                }
                let (text, tone) = if *permanent { ("Permanent: the objects are deleted from the server and cannot be restored.", Tone::Alert) } else { ("Local items are moved to the Trash.", Tone::Notice) };
                v_flex().gap(px(scale::SP_3)).child(format!("Delete {} item(s) from {}?", items.len(), location_label(location))).child(list).child(ui::message(text, tone, cx))
            }
            Dialog::Name { error, .. } => {
                let mut body = v_flex().gap(px(scale::SP_2));
                if let Some(input) = input() {
                    body = body.child(ui::input(&input, cx));
                }
                body.when(!error.is_empty(), |this| this.child(ui::message(error.clone(), Tone::Alert, cx)))
            }
            Dialog::Plan { summary, request, .. } => {
                let verb = crate::browser::dialog_spec::action_name(summary.direction, request.mode);
                let mut facts = vec![("Files", summary.files.to_string())];
                if summary.dirs > 0 {
                    facts.push(("Empty folders", summary.dirs.to_string()));
                }
                facts.push(("Total size", format_size(summary.total_bytes)));
                facts.push(("Already exist", summary.conflict_count.to_string()));
                v_flex()
                    .gap(px(scale::SP_3))
                    .child(div().child(format!("{verb} {} selected item(s) to ", request.items.len())).child(div().font_family(FONT_MONO).text_size(px(scale::TEXT_SM)).child(location_label(&request.dest))))
                    .child(facts_grid(facts, cx))
                    .when(summary.conflict_count > 0, |this| this.child(ui::hint("You will choose what to do with each existing item next.", scale::TEXT_MD, cx)))
                    .when(request.mode == s3_commander_core::transfer_plan::Mode::Move, |this| this.child(ui::hint("Each source is deleted only after its copy is verified.", scale::TEXT_MD, cx)))
            }
            Dialog::Conflicts { summary, index, .. } => {
                let Some(conflict) = summary.conflicts.get(*index) else { return div().into_any_element() };
                v_flex().gap(px(scale::SP_3)).child(div().font_family(FONT_MONO).text_size(px(scale::TEXT_SM)).child(conflict.dest.clone())).child(facts_grid(
                    vec![("Existing", size_and_date(conflict.existing_size, conflict.existing_modified)), ("Incoming", size_and_date(Some(conflict.incoming_size), conflict.incoming_modified))],
                    cx,
                ))
            }
            Dialog::Busy { label } => {
                let spin = icon(Icon::Refresh, 14., color(p.accent)).with_animation("dialog-spin", Animation::new(Duration::from_millis(800)).repeat(), |svg, delta| svg.with_transformation(Transformation::rotate(percentage(delta))));
                h_flex().gap(px(scale::SP_2)).items_center().child(spin).child(label.clone())
            }
            Dialog::Result { lines, failed, .. } => {
                let mut body = v_flex().gap(px(scale::SP_2));
                for line in lines {
                    body = body.child(div().child(line.clone()));
                }
                if !failed.is_empty() {
                    let mut list = v_flex().id("dialog-failures").p(px(scale::SP_2)).bg(color(p.surface_2)).border_1().border_color(color(p.line_soft)).rounded(px(scale::RADIUS)).max_h(px(220.)).overflow_y_scroll().text_size(px(scale::TEXT_SM));
                    for failure in failed {
                        list = list.child(v_flex().py(px(3.)).border_b_1().border_color(color(p.line_soft)).child(div().font_family(FONT_MONO).child(failure.name.clone())).child(div().text_color(color(p.muted)).child(failure.message.clone())));
                    }
                    body = body.child(list);
                }
                body
            }
            Dialog::SelectPattern { .. } => {
                let mut body = v_flex().gap(px(scale::SP_2));
                if let Some(input) = input() {
                    body = body.child(ui::input(&input, cx));
                }
                body.child(div().id("pattern-count").text_size(px(scale::TEXT_SM)).text_color(color(p.muted)).child(count.unwrap_or_default()))
            }
        };
        body.into_any_element()
    }
}

/// `dl.modal-facts`: label and value columns.
fn facts_grid(facts: Vec<(&'static str, String)>, cx: &gpui::App) -> Div {
    let p = current(cx);
    let mut grid = v_flex().gap(px(scale::SP_1)).text_size(px(scale::TEXT_SM));
    for (label, value) in facts {
        grid = grid.child(h_flex().gap(px(scale::SP_4)).child(div().w(px(96.)).flex_none().text_color(color(p.muted)).child(label)).child(div().child(value)));
    }
    grid
}

/// The dimmed layer over the browser that holds a dialog in the middle; it takes every pointer event.
pub fn scrim(cx: &gpui::App) -> Div {
    h_flex()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .items_center()
        .justify_center()
        .p(px(scale::SP_4))
        .bg(cx.global::<Theme>().colors.overlay)
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}
