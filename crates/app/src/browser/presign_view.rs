//! The presigned URL dialogs as GPUI (`presign_dialogs.tsx`): options (expiry presets or a custom value and
//! unit, the download file name for one file), the folder confirmation and the result list with Copy, Copy all
//! and Save as text file. Their state is `PresignStore` (the URLs exist only there and in this view's frame);
//! the busy and error dialogs of the flow are ordinary `OpsStore` dialogs. Same focus rules as the operation
//! dialogs: Tab stays inside, Esc cancels, the primary button has the first focus.

use std::sync::Arc;

use gpui::{AnyElement, AppContext, Context, Entity, FocusHandle, Focusable, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Subscription, Window, div, px};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::{h_flex, v_flex};
use s3_commander_core::presign::PresignOutcome;

use crate::browse::navigation::format_date;
use crate::browser::dialog_view::scrim;
use crate::browser::modal_kit::{Handles, modal_box, modal_title, segment_option, trap_tab};
use crate::browser::{DIALOG_CONTEXT, DialogBackTab, DialogTab};
use crate::ops::presign_flow::PresignFlow;
use crate::ops::presign_logic::{DEFAULT_EXPIRY_SECS, EXPIRY_PRESETS, EXPIRY_UNITS, ExpiryUnit, copy_all_message, expiry_choice, generate_label, is_single_file, join_urls, options_intro, options_title, plural, result_title};
use crate::ops::presign_store::{PresignDialog, PresignStore};
use crate::platform::GpuiClipboard;
use crate::theme::{FONT_MONO, color, current, scale};
use crate::ui::{self, Kind, Tone};

#[derive(Debug, Clone, Copy, PartialEq)]
enum PCmd {
    Cancel,
    Generate,
    ConfirmFolder,
    Close,
    CopyAll,
    SaveText,
    CopyOne(usize),
    Preset(u64),
    Custom,
    Unit(ExpiryUnit),
}

/// Widgets and choices of the open dialog; rebuilt when the dialog changes kind.
struct PresignUi {
    kind: &'static str,
    /// The seconds of a preset as text, or "custom".
    choice: String,
    unit: ExpiryUnit,
    custom: Entity<InputState>,
    filename: Entity<InputState>,
    error: String,
    seen_focus: bool,
    _subs: Vec<Subscription>,
}

pub struct PresignView {
    store: PresignStore,
    flow: PresignFlow,
    clipboard: Option<Arc<GpuiClipboard>>,
    ui: Option<PresignUi>,
    handles: Handles,
    stops: Vec<FocusHandle>,
    root: Option<FocusHandle>,
}

fn kind_of(dialog: &PresignDialog) -> &'static str {
    match dialog {
        PresignDialog::Options { .. } => "options",
        PresignDialog::Confirm { .. } => "confirm",
        PresignDialog::Result { .. } => "result",
    }
}

impl PresignView {
    pub fn new(store: PresignStore, flow: PresignFlow, clipboard: Option<Arc<GpuiClipboard>>) -> Self {
        Self { store, flow, clipboard, ui: None, handles: Handles::default(), stops: Vec::new(), root: None }
    }

    /// Lock: the dialog and its URLs are gone from the widgets too.
    pub fn reset(&mut self) {
        self.ui = None;
    }

    fn build_ui(&mut self, kind: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let custom = cx.new(|cx| InputState::new(window, cx).placeholder("1"));
        let filename = cx.new(|cx| InputState::new(window, cx).placeholder("Save the file under this name"));
        let mut subs = Vec::new();
        for input in [&custom, &filename] {
            subs.push(cx.subscribe_in(input, window, |this, _input, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.run(PCmd::Generate, window, cx);
                }
            }));
        }
        self.ui = Some(PresignUi { kind, choice: DEFAULT_EXPIRY_SECS.to_string(), unit: ExpiryUnit::Hours, custom, filename, error: String::new(), seen_focus: false, _subs: subs });
    }

    fn run(&mut self, cmd: PCmd, window: &mut Window, cx: &mut Context<Self>) {
        let flow = self.flow.clone();
        match cmd {
            PCmd::Cancel | PCmd::Close => flow.close(),
            PCmd::Preset(secs) => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.choice = secs.to_string();
                    ui.error.clear();
                }
            }
            PCmd::Custom => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.choice = "custom".into();
                    ui.error.clear();
                    ui.custom.update(cx, |state, cx| state.focus(window, cx));
                }
            }
            PCmd::Unit(unit) => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.unit = unit;
                }
            }
            PCmd::Generate => self.generate(cx),
            PCmd::ConfirmFolder => cx.spawn(async move |_, _| flow.confirm().await).detach(),
            PCmd::CopyOne(ix) => {
                let url = self.store.read(|dialog| match dialog {
                    Some(PresignDialog::Result { items, .. }) => items.get(ix).and_then(|item| item.url.clone()),
                    _ => None,
                });
                if let Some(url) = url {
                    flow.copy_presigned(&url, "Copied");
                    self.flush(cx);
                }
            }
            PCmd::CopyAll => {
                let text_and_message = self.store.read(|dialog| match dialog {
                    Some(PresignDialog::Result { items, .. }) => Some((join_urls(items), copy_all_message(items))),
                    _ => None,
                });
                if let Some((text, message)) = text_and_message {
                    flow.copy_presigned(&text, &message);
                    self.flush(cx);
                }
            }
            PCmd::SaveText => cx.spawn(async move |_, _| flow.save_urls().await).detach(),
        }
        cx.notify();
    }

    /// The flow only queues the text; this puts it on the system clipboard now.
    fn flush(&self, cx: &mut Context<Self>) {
        if let Some(clipboard) = &self.clipboard {
            clipboard.flush(cx);
        }
    }

    fn generate(&mut self, cx: &mut Context<Self>) {
        let Some(PresignDialog::Options { items, .. }) = self.store.dialog() else { return };
        let Some(ui) = self.ui.as_mut() else { return };
        let custom = ui.custom.read(cx).value().to_string();
        match expiry_choice(&custom, ui.unit, &ui.choice) {
            Err(message) => ui.error = message,
            Ok(secs) => {
                let filename = if is_single_file(&items) { ui.filename.read(cx).value().to_string() } else { String::new() };
                let flow = self.flow.clone();
                cx.spawn(async move |_, _| flow.submit_options(secs, &filename).await).detach();
            }
        }
        cx.notify();
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => {
                cx.stop_propagation();
                if !event.is_held {
                    self.run(PCmd::Cancel, window, cx);
                }
            }
            "enter" => {
                cx.stop_propagation();
                // a focused button is pressed on key release, a text field reports Enter itself
                let on_control = self.stops.iter().any(|handle| handle.is_focused(window));
                if event.is_held || on_control {
                    return;
                }
                let default = match self.store.dialog() {
                    Some(PresignDialog::Options { .. }) => Some(PCmd::Generate),
                    Some(PresignDialog::Confirm { .. }) => Some(PCmd::ConfirmFolder),
                    Some(PresignDialog::Result { .. }) => Some(PCmd::Close),
                    None => None,
                };
                if let Some(cmd) = default {
                    self.run(cmd, window, cx);
                }
            }
            _ => {}
        }
    }

    fn button(&mut self, id: &str, label: &str, kind: Kind, cmd: PCmd, cx: &mut Context<Self>) -> AnyElement {
        let handle = self.handles.get(id, cx);
        self.stops.push(handle.clone());
        ui::focus_button(SharedString::from(id.to_string()), label.to_string(), kind, true, &handle, cx).on_click(cx.listener(move |this, _, window, cx| this.run(cmd, window, cx))).into_any_element()
    }

    fn options(&mut self, items_info: (&str, bool, bool, String), cx: &mut Context<Self>) -> (&'static str, Vec<AnyElement>, AnyElement, &'static str) {
        let (_, single, _, intro) = items_info;
        let Some(ui) = self.ui.as_ref() else { return ("", Vec::new(), div().into_any_element(), "") };
        let (choice, unit, error) = (ui.choice.clone(), ui.unit, ui.error.clone());
        let (custom, filename) = (ui.custom.clone(), ui.filename.clone());
        let mut presets = ui::segmented(cx);
        for preset in EXPIRY_PRESETS {
            let id = format!("presign-preset-{}", preset.secs);
            let handle = self.handles.get(&id, cx);
            self.stops.push(handle.clone());
            let secs = preset.secs;
            presets = presets.child(segment_option(SharedString::from(id), preset.label, choice == secs.to_string(), &handle, cx).on_click(cx.listener(move |this, _, window, cx| this.run(PCmd::Preset(secs), window, cx))));
        }
        let custom_handle = self.handles.get("presign-preset-custom", cx);
        self.stops.push(custom_handle.clone());
        presets = presets.child(segment_option("presign-preset-custom", "Custom", choice == "custom", &custom_handle, cx).on_click(cx.listener(|this, _, window, cx| this.run(PCmd::Custom, window, cx))));
        let mut body = v_flex().gap(px(scale::SP_2)).child(intro).child(ui::label("Expires after", cx)).child(presets);
        if choice == "custom" {
            self.stops.push(custom.focus_handle(cx));
            let mut units = ui::segmented(cx);
            for name in EXPIRY_UNITS {
                let id = format!("presign-unit-{}", name.label());
                let handle = self.handles.get(&id, cx);
                self.stops.push(handle.clone());
                units = units.child(segment_option(SharedString::from(id), name.label(), unit == name, &handle, cx).on_click(cx.listener(move |this, _, window, cx| this.run(PCmd::Unit(name), window, cx))));
            }
            body = body.child(h_flex().gap(px(scale::SP_2)).items_center().child(div().w(px(100.)).child(ui::input(&custom, cx))).child(units));
        }
        if single {
            self.stops.push(filename.focus_handle(cx));
            body = body.child(ui::label("Download file name (optional)", cx)).child(ui::input(&filename, cx));
        }
        if !error.is_empty() {
            body = body.child(div().id("presign-error").debug_selector(|| "presign-error".into()).child(ui::message(error, Tone::Alert, cx)));
        }
        body = body.child(ui::message("The link uses the profile endpoint, so it only works where that endpoint can be reached. Anyone who has the link can read the object until it expires.", Tone::Caution, cx));
        let cancel = self.button("presign-cancel", "Cancel", Kind::Secondary, PCmd::Cancel, cx);
        let generate = self.button("presign-generate", "Generate", Kind::Primary, PCmd::Generate, cx);
        (options_title(single), vec![cancel, generate], body.into_any_element(), "presign-generate")
    }

    fn result_row(&mut self, ix: usize, item: &PresignOutcome, cx: &mut Context<Self>) -> AnyElement {
        let pal = *current(cx);
        let mut head = h_flex().gap(px(scale::SP_2)).items_center().child(div().flex_1().min_w_0().font_family(FONT_MONO).text_size(px(scale::TEXT_SM)).overflow_x_hidden().text_ellipsis().child(item.name.clone()));
        if let Some(expires) = item.expires_at {
            head = head.child(div().flex_none().text_size(px(scale::TEXT_SM)).text_color(color(pal.muted)).child(format!("Expires {}", format_date(Some(expires)))));
        }
        if item.url.is_some() {
            head = head.child(self.button(&format!("presign-copy-{ix}"), "Copy", Kind::Secondary, PCmd::CopyOne(ix), cx));
        }
        let detail = match (&item.url, &item.error) {
            (Some(url), _) => div().font_family(FONT_MONO).text_size(px(scale::TEXT_SM)).text_color(color(pal.fg)).child(url.clone()),
            (None, error) => div().text_size(px(scale::TEXT_SM)).text_color(color(pal.danger)).child(error.clone().unwrap_or_default()),
        };
        v_flex().id(("presign-item", ix)).gap(px(2.)).py(px(scale::SP_2)).border_b_1().border_color(color(pal.line_soft)).child(head).child(detail.w_full().whitespace_normal().into_any_element()).into_any_element()
    }

    fn result(&mut self, items: &[PresignOutcome], total: usize, capped: bool, cx: &mut Context<Self>) -> (&'static str, Vec<AnyElement>, AnyElement, &'static str) {
        let pal = *current(cx);
        let many = items.len() > 1;
        let mut body = v_flex().gap(px(scale::SP_2));
        if capped {
            body = body.child(ui::message(format!("Showing only the first {} of {} objects.", items.len(), total), Tone::Alert, cx));
        }
        let mut list = v_flex().id("presign-list").debug_selector(|| "presign-list".into()).px(px(scale::SP_2)).max_h(px(300.)).overflow_y_scroll().bg(color(pal.surface_2)).border_1().border_color(color(pal.line_soft)).rounded(px(scale::RADIUS));
        for (ix, item) in items.iter().enumerate() {
            list = list.child(self.result_row(ix, item, cx));
        }
        body = body.child(list).child(ui::message("Keep these links private: anyone who has a URL can read the object until it expires. A URL uses the profile endpoint, so it must be reachable from where it is opened.", Tone::Caution, cx));
        if many {
            body = body.child(ui::hint("Saving writes live signed URLs to a text file. Delete it when you are done.", scale::TEXT_SM, cx));
        }
        let mut buttons = Vec::new();
        if many {
            buttons.push(self.button("presign-save", "Save as text file", Kind::Secondary, PCmd::SaveText, cx));
            buttons.push(self.button("presign-copy-all", "Copy all", Kind::Secondary, PCmd::CopyAll, cx));
        }
        buttons.push(self.button("presign-close", "Close", if many { Kind::Secondary } else { Kind::Primary }, PCmd::Close, cx));
        let first = if many { "presign-copy-all" } else { "presign-copy-0" };
        (result_title(many), buttons, body.into_any_element(), first)
    }

    fn confirm(&mut self, count: usize, cap: usize, capped: bool, cx: &mut Context<Self>) -> (&'static str, Vec<AnyElement>, AnyElement, &'static str) {
        let mut body = v_flex().gap(px(scale::SP_2)).child(format!("The selection covers {}, one URL each.", plural(count, "object")));
        if capped {
            body = body.child(ui::message(format!("The limit is {cap} URLs per request: only the first {cap} objects will get a URL."), Tone::Alert, cx));
        }
        let cancel = self.button("presign-cancel", "Cancel", Kind::Secondary, PCmd::Cancel, cx);
        let generate = self.button("presign-confirm", &generate_label(count, cap, capped), Kind::Primary, PCmd::ConfirmFolder, cx);
        ("Presign folder contents", vec![cancel, generate], body.into_any_element(), "presign-confirm")
    }
}

impl Render for PresignView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(dialog) = self.store.dialog() else {
            self.ui = None;
            return div().into_any_element();
        };
        let kind = kind_of(&dialog);
        if self.ui.as_ref().is_none_or(|ui| ui.kind != kind) {
            self.build_ui(kind, window, cx);
        }
        self.stops.clear();
        let root = self.root.get_or_insert_with(|| cx.focus_handle()).clone();
        let (title, buttons, body, first) = match &dialog {
            PresignDialog::Options { items, has_folder, .. } => self.options(("", is_single_file(items), *has_folder, options_intro(items, *has_folder)), cx),
            PresignDialog::Confirm { count, cap, capped, .. } => self.confirm(*count, *cap, *capped, cx),
            PresignDialog::Result { items, total, capped } => self.result(items, *total, *capped, cx),
        };
        if self.ui.as_ref().is_some_and(|ui| !ui.seen_focus) {
            if let Some(ui) = self.ui.as_mut() {
                ui.seen_focus = true;
            }
            let handle = self.handles.get(first, cx);
            window.focus(&handle);
        }
        let wide = matches!(dialog, PresignDialog::Result { .. });
        let boxed = modal_box(if wide { 640. } else { 460. }, cx)
            .id("presign-dialog")
            .debug_selector(|| "presign-dialog".into())
            .track_focus(&root)
            .key_context(DIALOG_CONTEXT)
            .on_action(cx.listener(|this, _: &DialogTab, window, cx| this.tab(false, window, cx)))
            .on_action(cx.listener(|this, _: &DialogBackTab, window, cx| this.tab(true, window, cx)))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.on_key(event, window, cx)))
            .child(modal_title(title))
            .child(body)
            .child(h_flex().gap(px(scale::SP_2)).justify_end().flex_wrap().children(buttons));
        div().absolute().top_0().left_0().size_full().child(scrim(cx).child(boxed)).into_any_element()
    }
}

impl PresignView {
    fn tab(&mut self, backwards: bool, window: &mut Window, cx: &mut Context<Self>) {
        trap_tab(&self.stops, backwards, window, cx);
        cx.notify();
    }

    /// Tests: whether any widget exists (it holds what the dialog shows).
    #[cfg(test)]
    pub fn has_widgets(&self) -> bool {
        self.ui.is_some()
    }
}
