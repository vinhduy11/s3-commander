//! Master-key screen: create the vault or unlock it. Shows the unlock wait after failed attempts
//! and disables Unlock meanwhile. The logic lives in `unlock_wait`; this file only draws it.

use std::sync::Arc;
use std::time::Duration;

use gpui::{AppContext, Context, Entity, EventEmitter, FontWeight, InteractiveElement, IntoElement, ParentElement, Render, Styled, Subscription, Window, div, px, relative};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::{Disableable, h_flex, v_flex};
use s3_commander_core::unlock_throttle::{Clock, SystemClock};
use zeroize::Zeroizing;

use crate::backend::Backend;
use crate::theme::scale;
use crate::ui::{self, Kind, Tone};
use crate::unlock_wait::{WaitCountdown, confirm_mismatch, wait_message};

pub enum MasterKeyEvent {
    Done,
}

pub struct MasterKeyView {
    backend: Arc<Backend>,
    exists: bool,
    key: Entity<InputState>,
    confirm: Entity<InputState>,
    error: String,
    busy: bool,
    ticking: bool,
    wait: WaitCountdown,
    _subs: Vec<Subscription>,
}

impl EventEmitter<MasterKeyEvent> for MasterKeyView {}

fn now_ms() -> u64 {
    SystemClock.now_ms()
}

impl MasterKeyView {
    pub fn new(backend: Arc<Backend>, exists: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let key = cx.new(|cx| InputState::new(window, cx).placeholder("Master key").masked(true));
        let confirm = cx.new(|cx| InputState::new(window, cx).placeholder("Confirm master key").masked(true));
        let subs = [&key, &confirm]
            .into_iter()
            .map(|input| {
                cx.subscribe_in(input, window, |this, _input, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. }) {
                        this.submit(window, cx);
                    }
                })
            })
            .collect();
        key.update(cx, |input, cx| input.focus(window, cx));
        let mut view = Self { backend, exists, key, confirm, error: String::new(), busy: false, ticking: false, wait: WaitCountdown::default(), _subs: subs };
        view.refresh_wait(window, cx);
        view
    }

    fn refresh_wait(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.exists {
            return;
        }
        let task = self.backend.blocking(|state| state.unlock_wait_ms());
        cx.spawn_in(window, async move |this, cx| {
            let Ok(ms) = task.await else { return };
            let _ = this.update(cx, |view, cx| {
                view.wait.set(now_ms(), ms);
                view.start_ticker(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Redraws every 250 ms while the countdown runs.
    fn start_ticker(&mut self, cx: &mut Context<Self>) {
        if self.ticking || self.wait.remaining_secs(now_ms()) == 0 {
            return;
        }
        self.ticking = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(250)).await;
                let keep_going = this
                    .update(cx, |view, cx| {
                        let left = view.wait.remaining_secs(now_ms());
                        view.ticking = left > 0;
                        cx.notify();
                        left > 0
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        })
        .detach();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.wait.remaining_secs(now_ms()) > 0 {
            return;
        }
        let master = Zeroizing::new(self.key.read(cx).value().to_string());
        let confirm = Zeroizing::new(self.confirm.read(cx).value().to_string());
        if !self.exists {
            if let Some(message) = confirm_mismatch(&master, &confirm) {
                self.error = message.into();
                cx.notify();
                return;
            }
        }
        self.busy = true;
        self.error.clear();
        cx.notify();
        let exists = self.exists;
        let task = self.backend.blocking(move |state| if exists { state.vault_unlock(&master) } else { state.vault_create(&master) });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |view, window, cx| {
                view.busy = false;
                match result {
                    Ok(Ok(())) => {
                        view.key.update(cx, |input, cx| input.set_value("", window, cx));
                        view.confirm.update(cx, |input, cx| input.set_value("", window, cx));
                        cx.emit(MasterKeyEvent::Done);
                    }
                    Ok(Err(err)) => {
                        view.error = err.to_string();
                        view.refresh_wait(window, cx);
                    }
                    Err(_) => view.error = "The unlock task failed.".into(),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for MasterKeyView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let remaining = self.wait.remaining_secs(now_ms());
        let (title, subtitle, action) = if self.exists {
            ("Unlock", "Enter your master key to open S3 Commander.", "Unlock")
        } else {
            ("Create vault", "Choose a master key that protects your profile secrets.", "Create")
        };
        let brand = h_flex()
            .gap(px(scale::SP_3))
            .items_center()
            .child(ui::brand_mark(44., cx))
            .child(v_flex().child(div().text_size(px(scale::TEXT_XL)).font_weight(FontWeight::BOLD).line_height(relative(1.2)).child(title)).child(ui::hint(subtitle, scale::TEXT_SM, cx)));
        let mut fields = v_flex().gap(px(scale::SP_2)).child(ui::input(&self.key, cx));
        if !self.exists {
            fields = fields.child(ui::input(&self.confirm, cx));
        }
        let submit = ui::button("master-key-submit", if self.busy { "Working..." } else { action }, Kind::Primary, cx)
            .w_full()
            .h(px(34.))
            .mt(px(scale::SP_1))
            .disabled(remaining > 0 || self.busy)
            .debug_selector(|| "master-key-submit".into())
            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx)));
        let mut card = ui::card(cx).w(px(380.)).gap(px(scale::SP_4)).p(px(scale::SP_5)).child(brand).child(fields.child(submit));
        if remaining > 0 {
            card = card.child(ui::message(wait_message(remaining), Tone::Caution, cx));
        }
        if !self.error.is_empty() {
            card = card.child(ui::message(self.error.clone(), Tone::Alert, cx));
        }
        h_flex().size_full().items_center().justify_center().child(card)
    }
}

#[cfg(test)]
#[path = "master_key_view_tests.rs"]
mod tests;
