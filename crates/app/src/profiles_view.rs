//! Profiles screen: list, add, edit, delete, test connection, duplicate, and core's per-field
//! save errors shown in the form. The form's rules are in `ProfileFormModel`.

use std::sync::Arc;

use gpui::{AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Subscription, Window, div, px};
use gpui_component::{h_flex, v_flex};
use s3_commander_core::vault::{ProfileInput, ProfileSummary};

use crate::backend::Backend;
use crate::icons::{Icon, icon};
use crate::profile_form_view::{ProfileFormEvent, ProfileFormView};
use crate::theme::{self, FONT_MONO, color, scale};
use crate::ui::{self, Kind, Tone};

pub struct ProfilesView {
    backend: Arc<Backend>,
    profiles: Vec<ProfileSummary>,
    form: Option<Entity<ProfileFormView>>,
    form_sub: Option<Subscription>,
    error: String,
    notice: String,
    saved_id: String,
}

fn blank_input() -> ProfileInput {
    ProfileInput {
        id: String::new(),
        name: String::new(),
        endpoint: String::new(),
        access_key: String::new(),
        secret_key: String::new(),
        region: "us-east-1".into(),
        transfer: Default::default(),
    }
}

impl ProfilesView {
    pub fn new(backend: Arc<Backend>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut view = Self { backend, profiles: Vec::new(), form: None, form_sub: None, error: String::new(), notice: String::new(), saved_id: String::new() };
        view.reload(window, cx);
        view
    }

    fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let task = self.backend.blocking(|state| state.profile_list());
        cx.spawn_in(window, async move |this, cx| {
            let Ok(result) = task.await else { return };
            let _ = this.update(cx, |view, cx| {
                match result {
                    Ok(list) => view.profiles = list,
                    Err(err) => view.error = err.to_string(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Screenshot helper: a blank form with an http endpoint and the name touched.
    pub fn open_demo_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut input = blank_input();
        input.endpoint = "http://localhost:9000".into();
        self.open_form(input, window, cx);
        if let Some(form) = &self.form {
            form.update(cx, |form, cx| form.touch("name", cx));
        }
    }

    fn open_form(&mut self, initial: ProfileInput, window: &mut Window, cx: &mut Context<Self>) {
        self.error.clear();
        self.notice.clear();
        self.saved_id.clear();
        let others: Vec<String> = self.profiles.iter().filter(|profile| profile.id != initial.id).map(|profile| profile.name.clone()).collect();
        let backend = self.backend.clone();
        let form = cx.new(|cx| ProfileFormView::new(backend, initial, others, window, cx));
        self.form_sub = Some(cx.subscribe_in(&form, window, |this, _form, event: &ProfileFormEvent, window, cx| match event {
            ProfileFormEvent::Cancel => {
                this.form = None;
                cx.notify();
            }
            ProfileFormEvent::Submit(input) => this.save(input.clone(), window, cx),
        }));
        self.form = Some(form);
        cx.notify();
    }

    fn save(&mut self, input: ProfileInput, window: &mut Window, cx: &mut Context<Self>) {
        let task = self.backend.blocking(move |state| state.profile_save(input));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(result) = task.await else { return };
            let _ = this.update_in(cx, |view, window, cx| {
                match result {
                    Ok(saved) => {
                        view.form = None;
                        view.form_sub = None;
                        view.error.clear();
                        view.notice = format!("Saved \"{}\".", saved.name);
                        view.saved_id = saved.id;
                        view.reload(window, cx);
                    }
                    Err(failure) => {
                        view.error = if failure.fields.is_empty() { failure.message.clone() } else { String::new() };
                        let fields: Vec<(&'static str, String)> = failure.fields.into_iter().map(|error| (error.field, error.message)).collect();
                        if let Some(form) = &view.form {
                            form.update(cx, |form, cx| form.apply_server_errors(fields, cx));
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn remove(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let task = self.backend.blocking(move |state| state.profile_delete(&id));
        self.after_blocking(task, window, cx);
    }

    fn duplicate(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let task = self.backend.blocking(move |state| state.profile_duplicate(&id).map(|_| ()));
        self.after_blocking(task, window, cx);
    }

    /// Shows the error of a profile command, or reloads the list when it worked.
    fn after_blocking(&mut self, task: tokio::task::JoinHandle<Result<(), s3_commander_core::vault::VaultError>>, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            let Ok(result) = task.await else { return };
            let _ = this.update_in(cx, |view, window, cx| {
                match result {
                    Ok(()) => view.reload(window, cx),
                    Err(err) => view.error = err.to_string(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn test(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.saved_id.clear();
        self.notice = "Testing...".into();
        self.error.clear();
        cx.notify();
        let task = self.backend.run(move |state| async move { state.profile_test(&id).await });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(result) = task.await else { return };
            let _ = this.update(cx, |view, cx| {
                match result {
                    Ok(count) => view.notice = format!("Connection works ({count} bucket(s))"),
                    Err(err) => {
                        view.notice.clear();
                        view.error = err.to_string();
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for ProfilesView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = *theme::current(cx);
        let head = h_flex()
            .gap(px(scale::SP_2))
            .items_center()
            .child(div().flex_1().text_size(px(scale::TEXT_LG)).font_weight(FontWeight::BOLD).child("Profiles"))
            .child(ui::button("add-profile", "Add profile", Kind::Primary, cx).on_click(cx.listener(|this, _, window, cx| this.open_form(blank_input(), window, cx))));
        let mut column = v_flex().w_full().max_w(px(880.)).gap(px(scale::SP_3)).child(head);
        if !self.notice.is_empty() {
            let mut row = ui::message(self.notice.clone(), Tone::Notice, cx).flex().flex_row().items_center().gap(px(scale::SP_3));
            if !self.saved_id.is_empty() {
                let id = self.saved_id.clone();
                row = row.child(ui::button("test-saved", "Test connection", Kind::Secondary, cx).on_click(cx.listener(move |this, _, window, cx| this.test(id.clone(), window, cx))));
            }
            column = column.child(row);
        }
        if !self.error.is_empty() {
            column = column.child(ui::message(self.error.clone(), Tone::Alert, cx));
        }
        if self.profiles.is_empty() && self.form.is_none() {
            column = column.child(div().p(px(scale::SP_6)).flex().justify_center().child(ui::hint("No profiles yet. Add one to connect to a MinIO server.", scale::TEXT_MD, cx)));
        }
        if !self.profiles.is_empty() {
            let last = self.profiles.len() - 1;
            let mut list = v_flex().bg(color(p.surface)).border_1().border_color(color(p.line)).rounded(px(scale::RADIUS_LG)).overflow_hidden();
            for (index, profile) in self.profiles.iter().enumerate() {
                let key = |action: &str| SharedString::from(format!("{action}-{}", profile.id));
                let (test_id, copy_id, delete_id) = (profile.id.clone(), profile.id.clone(), profile.id.clone());
                let edit_values = ProfileInput {
                    id: profile.id.clone(),
                    name: profile.name.clone(),
                    endpoint: profile.endpoint.clone(),
                    access_key: profile.access_key.clone(),
                    secret_key: String::new(),
                    region: profile.region.clone(),
                    transfer: profile.transfer.clone(),
                };
                let mut item = h_flex()
                    .id(key("profile"))
                    .gap(px(scale::SP_3))
                    .p(px(scale::SP_3))
                    .items_center()
                    .hover(|this| this.bg(color(p.surface_2)))
                    .child(h_flex().size(px(32.)).flex_none().items_center().justify_center().rounded(px(scale::RADIUS)).bg(color(p.accent_soft)).child(icon(Icon::Server, 16., color(p.accent))))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(div().font_weight(FontWeight::SEMIBOLD).child(profile.name.clone()))
                            .child(div().font_family(FONT_MONO).text_size(px(scale::TEXT_SM)).text_color(color(p.muted)).child(format!("{} ({}, {})", profile.endpoint, profile.access_key, profile.region))),
                    )
                    .child(
                        h_flex()
                            .gap(px(scale::SP_1))
                            .child(ui::button(key("edit"), "Edit", Kind::Secondary, cx).on_click(cx.listener(move |this, _, window, cx| this.open_form(edit_values.clone(), window, cx))))
                            .child(ui::button(key("test"), "Test", Kind::Secondary, cx).on_click(cx.listener(move |this, _, window, cx| this.test(test_id.clone(), window, cx))))
                            .child(ui::button(key("copy"), "Duplicate", Kind::Secondary, cx).on_click(cx.listener(move |this, _, window, cx| this.duplicate(copy_id.clone(), window, cx))))
                            .child(ui::button(key("delete"), "Delete", Kind::Danger, cx).on_click(cx.listener(move |this, _, window, cx| this.remove(delete_id.clone(), window, cx)))),
                    );
                if index != last {
                    item = item.border_b_1().border_color(color(p.line_soft));
                }
                list = list.child(item);
            }
            column = column.child(list);
        }
        if let Some(form) = &self.form {
            column = column.child(form.clone());
        }
        h_flex().id("profiles-page").size_full().overflow_y_scroll().items_start().justify_center().px(px(scale::SP_4)).py(px(scale::SP_3)).child(column)
    }
}
