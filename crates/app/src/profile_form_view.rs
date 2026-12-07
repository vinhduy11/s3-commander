//! Profile form: inline per-field errors, Save disabled while invalid, http warning, collapsible
//! Transfer settings, Import from AWS CLI. All rules live in `ProfileFormModel`; this file draws it.

use std::sync::Arc;

use gpui::{AnyElement, AppContext, Context, Entity, EventEmitter, FontWeight, InteractiveElement, IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Subscription, Window, div, px};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::{Disableable, h_flex, v_flex};
use s3_commander_core::vault::ProfileInput;

use crate::backend::Backend;
use crate::icons::{Icon, icon};
use crate::profile_form_model::ProfileFormModel;
use crate::theme::{self, color, scale};
use crate::ui::{self, Kind};

pub enum ProfileFormEvent {
    Submit(ProfileInput),
    Cancel,
}

/// (field, label, placeholder, masked)
const MAIN_FIELDS: [(&str, &str, &str, bool); 5] = [
    ("name", "Name", "Name", false),
    ("region", "Region", "Region", false),
    ("endpoint", "Endpoint URL", "Endpoint URL", false),
    ("access_key", "Access key", "Access key", false),
    ("secret_key", "Secret key", "Secret key", true),
];

/// (field, label, default shown as placeholder, hint)
const TRANSFER_FIELDS: [(&str, &str, &str, &str); 3] = [
    ("multipart_threshold", "Multipart threshold", "8MB", "Objects this size or larger upload in parts."),
    ("multipart_chunksize", "Multipart chunk size", "8MB", "Part size, at least 5 MB."),
    ("max_concurrent_requests", "Max concurrent requests", "10", "Parallel parts and items, 1 to 256."),
];

const STYLES: [&str; 3] = ["path", "virtual", "auto"];

pub struct ProfileFormView {
    backend: Arc<Backend>,
    model: ProfileFormModel,
    inputs: Vec<(&'static str, Entity<InputState>)>,
    aws_names: Option<Vec<String>>,
    aws_message: String,
    aws_notice: String,
    _subs: Vec<Subscription>,
}

impl EventEmitter<ProfileFormEvent> for ProfileFormView {}

impl ProfileFormView {
    pub fn new(backend: Arc<Backend>, initial: ProfileInput, others: Vec<String>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let model = ProfileFormModel::new(initial, others);
        let mut inputs = Vec::new();
        let mut subs = Vec::new();
        let specs = MAIN_FIELDS.iter().map(|(name, _, placeholder, masked)| (*name, *placeholder, *masked)).chain(TRANSFER_FIELDS.iter().map(|(name, _, placeholder, _)| (*name, *placeholder, false)));
        for (name, placeholder, masked) in specs {
            let value = SharedString::from(model.get(name).to_string());
            let placeholder = if name == "secret_key" && !model.is_new() { "Secret key (blank keeps current)" } else { placeholder };
            let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder).masked(masked).default_value(value));
            subs.push(cx.subscribe_in(&input, window, move |this, state, event: &InputEvent, _window, cx| {
                match event {
                    InputEvent::Change => {
                        let value = state.read(cx).value().to_string();
                        // An import sets the input to what the model already holds: nothing to touch.
                        if value != this.model.get(name) {
                            this.model.change(name, &value);
                        }
                    }
                    InputEvent::Blur => this.model.touch(name),
                    _ => {}
                }
                cx.notify();
            }));
            inputs.push((name, input));
        }
        Self { backend, model, inputs, aws_names: None, aws_message: String::new(), aws_notice: String::new(), _subs: subs }
    }

    /// Per-field errors core returned for the last save.
    pub fn apply_server_errors(&mut self, fields: Vec<(&'static str, String)>, cx: &mut Context<Self>) {
        self.model.apply_server_errors(fields);
        cx.notify();
    }

    pub fn touch(&mut self, field: &'static str, cx: &mut Context<Self>) {
        self.model.touch(field);
        cx.notify();
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        if let Some(input) = self.model.submit() {
            cx.emit(ProfileFormEvent::Submit(input));
        }
    }

    fn toggle_import(&mut self, cx: &mut Context<Self>) {
        if self.aws_names.is_some() || !self.aws_message.is_empty() {
            self.aws_names = None;
            self.aws_message.clear();
            self.aws_notice.clear();
            cx.notify();
            return;
        }
        let task = self.backend.blocking(|state| state.aws_profiles());
        cx.spawn(async move |this, cx| {
            let Ok(result) = task.await else { return };
            let _ = this.update(cx, |view, cx| {
                match result {
                    Ok(names) => view.aws_names = Some(names),
                    Err(err) => view.aws_message = err.to_string(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn import_profile(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let wanted = name.clone();
        let task = self.backend.blocking(move |state| state.aws_profile(&wanted));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(result) = task.await else { return };
            let _ = this.update_in(cx, |view, window, cx| {
                match result {
                    Ok(found) => {
                        let changed = view.model.import(&found);
                        for (field, input) in view.inputs.iter().filter(|(field, _)| changed.contains(field)) {
                            let value = view.model.get(field).to_string();
                            input.update(cx, |input, cx| input.set_value(value, window, cx));
                        }
                        view.aws_names = None;
                        view.aws_message.clear();
                        view.aws_notice = format!("Imported \"{name}\". Review the values, then save.");
                    }
                    Err(err) => view.aws_message = err.to_string(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn field_row(&self, name: &'static str, label: &'static str, input: &Entity<InputState>, hint: Option<&'static str>, cx: &mut Context<Self>) -> AnyElement {
        let label = if name == "secret_key" { self.model.secret_label() } else { label };
        let mut row = v_flex().flex_1().min_w_0().gap(px(scale::SP_1)).child(ui::label(label, cx)).child(ui::input(input, cx));
        if let Some(message) = self.model.shown(name) {
            row = row.child(ui::field_error(message, cx));
        } else if let Some(warning) = self.model.endpoint_warning().filter(|_| name == "endpoint") {
            row = row.child(ui::field_warning(warning, cx));
        } else if let Some(hint) = hint {
            row = row.child(ui::hint(hint, scale::TEXT_XS, cx));
        }
        row.into_any_element()
    }
}

impl Render for ProfileFormView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = *theme::current(cx);
        let inputs = self.inputs.clone();
        let input_of = |name: &str| inputs.iter().find(|(field, _)| *field == name).map(|(_, input)| input.clone()).expect("input exists");
        let main = |this: &Self, name: &'static str, cx: &mut Context<Self>| {
            let label = MAIN_FIELDS.iter().find(|(field, ..)| *field == name).map(|(_, label, ..)| *label).unwrap_or(name);
            this.field_row(name, label, &input_of(name), None, cx)
        };
        let two = |left: AnyElement, right: AnyElement| h_flex().gap(px(scale::SP_3)).items_start().child(left).child(right);
        let mut form = ui::panel(cx).w_full().p(px(scale::SP_4)).gap(px(scale::SP_2));
        form = form
            .child(two(main(self, "name", cx), main(self, "region", cx)))
            .child(main(self, "endpoint", cx))
            .child(two(main(self, "access_key", cx), main(self, "secret_key", cx)));

        let open = self.model.transfer_open();
        let toggle = h_flex()
            .id("transfer-toggle")
            .gap(px(scale::SP_1))
            .items_center()
            .cursor_pointer()
            .py(px(2.))
            .child(icon(if open { Icon::ChevronDown } else { Icon::ChevronRight }, 14., color(p.muted)))
            .child(div().font_weight(FontWeight::SEMIBOLD).child("Transfer settings"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.model.toggle_transfer();
                cx.notify();
            }));
        let mut transfer = v_flex().gap(px(scale::SP_2)).mt(px(scale::SP_1)).pt(px(scale::SP_2)).border_t_1().border_color(color(p.line_soft)).child(toggle);
        if open {
            let [(a, al, _, ah), (b, bl, _, bh), (c, cl, _, ch)] = TRANSFER_FIELDS;
            let style = self.model.get("addressing_style").to_string();
            let mut choices = ui::segmented(cx).child(ui::segment("style-default", "Default (path)", style.is_empty(), cx).on_click(cx.listener(|this, _, _, cx| {
                this.model.change("addressing_style", "");
                cx.notify();
            })));
            for (index, choice) in STYLES.iter().enumerate() {
                choices = choices.child(ui::segment(("style", index), *choice, style == *choice, cx).on_click(cx.listener(move |this, _, _, cx| {
                    this.model.change("addressing_style", choice);
                    cx.notify();
                })));
            }
            let mut addressing = v_flex().flex_1().min_w_0().gap(px(scale::SP_1)).child(ui::label("Addressing style", cx)).child(choices);
            addressing = match self.model.shown("addressing_style") {
                Some(message) => addressing.child(ui::field_error(message, cx)),
                None => addressing.child(ui::hint("path suits MinIO; virtual and auto use bucket.host.", scale::TEXT_XS, cx)),
            };
            transfer = transfer
                .child(two(self.field_row(a, al, &input_of(a), Some(ah), cx), self.field_row(b, bl, &input_of(b), Some(bh), cx)))
                .child(two(self.field_row(c, cl, &input_of(c), Some(ch), cx), addressing.into_any_element()));
        }
        form = form.child(transfer);

        let message = |text: SharedString, cx: &mut Context<Self>| ui::hint(text, scale::TEXT_XS, cx);
        let mut import = v_flex().gap(px(scale::SP_2)).p(px(scale::SP_2)).px(px(scale::SP_3)).bg(color(p.surface_2)).border_1().border_color(color(p.line_soft)).rounded(px(scale::RADIUS));
        let mut show_import = false;
        if !self.aws_notice.is_empty() {
            show_import = true;
            import = import.child(message(self.aws_notice.clone().into(), cx));
        }
        if !self.aws_message.is_empty() {
            show_import = true;
            import = import.child(ui::field_error(self.aws_message.clone(), cx));
        }
        if let Some(names) = &self.aws_names {
            show_import = true;
            if names.is_empty() {
                import = import.child(message("No profiles found in the AWS config file.".into(), cx));
            } else {
                let mut list = h_flex().gap(px(scale::SP_2)).flex_wrap();
                for (index, name) in names.iter().enumerate() {
                    let name = name.clone();
                    list = list.child(ui::button(("aws-profile", index), name.clone(), Kind::Secondary, cx).on_click(cx.listener(move |this, _, window, cx| this.import_profile(name.clone(), window, cx))));
                }
                import = import.child(message("Choose a profile to fill the form. Only region, endpoint and transfer settings are read, never keys.".into(), cx)).child(list);
            }
        }
        if show_import {
            form = form.child(import);
        }

        form.child(
            h_flex()
                .gap(px(scale::SP_2))
                .child(ui::button("aws-import", "Import from AWS CLI", Kind::Secondary, cx).on_click(cx.listener(|this, _, _, cx| this.toggle_import(cx))))
                .child(div().flex_1())
                .child(ui::button("form-cancel", "Cancel", Kind::Secondary, cx).on_click(cx.listener(|_, _, _, cx| cx.emit(ProfileFormEvent::Cancel))))
                .child(ui::button("form-save", "Save", Kind::Primary, cx).disabled(self.model.blocked()).on_click(cx.listener(|this, _, _, cx| this.submit(cx)))),
        )
    }
}

#[cfg(test)]
#[path = "profile_form_view_tests.rs"]
mod tests;
