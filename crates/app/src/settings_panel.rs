//! Settings popover: auto-lock time and "Remember on this device". State lives in core
//! (`settings.json`, the keychain); this view only reads and writes it through `AppState`.

use std::sync::Arc;

use gpui::{Context, EventEmitter, FontWeight, IntoElement, ParentElement, Render, StatefulInteractiveElement, Styled, Window, div, px};
use gpui_component::checkbox::Checkbox;
use gpui_component::{Disableable, h_flex};
use s3_commander_core::remember::RememberStatus;
use s3_commander_core::settings::{AUTO_LOCK_CHOICES, AppSettings};
use s3_commander_core::update_check::{GithubSource, ReleaseSource, check_for_update};
use s3_commander_core::update_logic::{LaunchGate, UpdateEvent, UpdatePhase, UpdateState, reduce, status_line};

use crate::about::about_logic::{APP_VERSION, REPO_URL};
use crate::backend::Backend;
use crate::idle_timer::auto_lock_label;
use crate::theme::{self, color, scale};
use crate::ui::{self, Kind};

pub enum SettingsEvent {
    AutoLockChanged(u32),
}

pub struct SettingsPanel {
    backend: Arc<Backend>,
    settings: AppSettings,
    remember: RememberStatus,
    error: String,
    update: UpdateState,
    launch_gate: LaunchGate,
    source: Arc<dyn ReleaseSource>,
}

impl EventEmitter<SettingsEvent> for SettingsPanel {}

impl SettingsPanel {
    /// Starts with the defaults and loads the file and the keychain state off the UI thread.
    pub fn new(backend: Arc<Backend>, cx: &mut Context<Self>) -> Self {
        let mut panel = Self { backend, settings: AppSettings::default(), remember: RememberStatus { available: false, enabled: false }, error: String::new(), update: UpdateState::default(), launch_gate: LaunchGate::new(cfg!(debug_assertions)), source: Arc::new(GithubSource::new(REPO_URL)) };
        panel.reload(cx);
        panel
    }

    /// Re-reads the file and the keychain (when the popover opens or the vault unlocks). Emits
    /// `AutoLockChanged` with the loaded value so the idle timer follows the file.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let task = self.backend.blocking(|state| (state.settings_get(), state.remember_status()));
        cx.spawn(async move |this, cx| {
            let Ok((settings, remember)) = task.await else { return };
            let _ = this.update(cx, |panel, cx| {
                let enabled = settings.check_updates_at_launch;
                panel.settings = settings;
                panel.remember = remember;
                if panel.launch_gate.settings_loaded(enabled) {
                    panel.check_updates(true, cx);
                }
                panel.error.clear();
                cx.emit(SettingsEvent::AutoLockChanged(panel.settings.auto_lock_minutes));
                cx.notify();
            });
        })
        .detach();
    }

    /// The version of an update found by a check, for the toolbar hint.
    pub fn update_available(&self) -> Option<&str> {
        self.update.release.as_ref().filter(|_| self.update.phase == UpdatePhase::Available).map(|release| release.version.as_str())
    }

    /// Test hook: replaces GitHub with a fake.
    #[cfg(test)]
    pub fn set_source(&mut self, source: Arc<dyn ReleaseSource>) {
        self.source = source;
    }

    /// Test hook: a release-like build (the tests themselves are debug builds).
    #[cfg(test)]
    pub fn set_dev(&mut self, dev: bool) {
        self.launch_gate = LaunchGate::new(dev);
    }

    /// The quiet check a few seconds after the vault opens: release builds only, when the setting is on, once per
    /// launch. When the settings file has not been read yet it waits for the load (see `LaunchGate`).
    pub fn launch_check(&mut self, cx: &mut Context<Self>) {
        if self.launch_gate.request() {
            self.check_updates(true, cx);
        }
    }

    /// Asks the release source off the UI thread. A manual check shows its failure; the launch check stays silent.
    fn check_updates(&mut self, silent: bool, cx: &mut Context<Self>) {
        if self.update.phase == UpdatePhase::Checking {
            return;
        }
        self.update = reduce(std::mem::take(&mut self.update), UpdateEvent::CheckStarted);
        let source = self.source.clone();
        let task = self.backend.run(move |_| async move { check_for_update(source.as_ref(), APP_VERSION, std::env::consts::OS, std::env::consts::ARCH, REPO_URL).await });
        cx.spawn(async move |this, cx| {
            let result = task.await.unwrap_or_else(|_| Err("The update check stopped unexpectedly.".to_string()));
            let _ = this.update(cx, |panel, cx| {
                let event = match result {
                    Ok(found) => UpdateEvent::CheckFinished(found),
                    Err(message) => UpdateEvent::CheckFailed { message, silent },
                };
                panel.update = reduce(std::mem::take(&mut panel.update), event);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn set_check_at_launch(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let mut next = self.settings.clone();
        next.check_updates_at_launch = enabled;
        self.save(next, cx);
    }

    fn set_auto_lock(&mut self, minutes: u32, cx: &mut Context<Self>) {
        let mut next = self.settings.clone();
        next.auto_lock_minutes = minutes;
        self.save(next, cx);
    }

    fn save(&mut self, next: AppSettings, cx: &mut Context<Self>) {
        let task = self.backend.blocking(move |state| state.settings_set(next));
        cx.spawn(async move |this, cx| {
            let Ok(result) = task.await else { return };
            let _ = this.update(cx, |panel, cx| {
                match result {
                    Ok(saved) => {
                        panel.launch_gate.settings_loaded(saved.check_updates_at_launch);
                        panel.settings = saved;
                        panel.error.clear();
                        cx.emit(SettingsEvent::AutoLockChanged(panel.settings.auto_lock_minutes));
                    }
                    Err(message) => panel.error = message,
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The keychain call runs on a helper thread, never on the UI thread.
    fn set_remember(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let task = self.backend.blocking(move |state| state.remember_set(enabled));
        cx.spawn(async move |this, cx| {
            let Ok(result) = task.await else { return };
            let _ = this.update(cx, |panel, cx| {
                match result {
                    Ok(status) => {
                        panel.remember = status;
                        panel.error.clear();
                    }
                    Err(message) => panel.error = message,
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for SettingsPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = *theme::current(cx);
        let minutes = self.settings.auto_lock_minutes;
        let mut choices = ui::segmented(cx);
        for choice in AUTO_LOCK_CHOICES.iter().copied() {
            choices = choices.child(ui::segment(("auto-lock", choice as usize), auto_lock_label(choice), choice == minutes, cx).on_click(cx.listener(move |this, _, _, cx| this.set_auto_lock(choice, cx))));
        }
        let note = |text: &'static str| ui::hint(text, scale::TEXT_SM, cx);
        let mut remember_row = h_flex().gap(px(scale::SP_2)).items_center().justify_between().mt(px(scale::SP_2)).pt(px(scale::SP_3)).border_t_1().border_color(color(p.line_soft)).child(
            Checkbox::new("remember-on-device")
                .label("Remember on this device")
                .checked(self.remember.enabled)
                .disabled(!self.remember.available)
                .on_click(cx.listener(|this, checked: &bool, _, cx| this.set_remember(*checked, cx))),
        );
        if self.remember.available && self.remember.enabled {
            remember_row = remember_row.child(ui::button("remember-forget", "Forget", Kind::Secondary, cx).on_click(cx.listener(|this, _, _, cx| this.set_remember(false, cx))));
        }
        let checking = self.update.phase == UpdatePhase::Checking;
        let mut update_row = h_flex().gap(px(scale::SP_2)).items_center().child(ui::button("update-check", if checking { "Checking..." } else { "Check for updates" }, Kind::Secondary, cx).disabled(checking).on_click(cx.listener(|this, _, _, cx| this.check_updates(false, cx))));
        if let (UpdatePhase::Available, Some(release)) = (self.update.phase, self.update.release.clone()) {
            // The file for this platform when the release has one, else the release page. Nothing is downloaded or installed by the app.
            let target = release.asset_url.clone().unwrap_or_else(|| release.page_url.clone());
            update_row = update_row.child(ui::button("update-download", "Download", Kind::Primary, cx).disabled(target.is_empty()).on_click(cx.listener(move |_, _, _, cx| cx.open_url(&target))));
            if !release.page_url.is_empty() {
                let page = release.page_url;
                update_row = update_row.child(ui::button("update-notes", "Release notes", Kind::Secondary, cx).on_click(cx.listener(move |_, _, _, cx| cx.open_url(&page))));
            }
        }
        let update_status = status_line(&self.update);
        let mut panel = ui::card(cx)
            .w(px(380.))
            .gap(px(scale::SP_2))
            .p(px(scale::SP_4))
            .child(div().text_size(px(scale::TEXT_MD)).font_weight(FontWeight::SEMIBOLD).child("Settings"))
            .child(ui::hint("Lock after being idle for", scale::TEXT_SM, cx))
            .child(choices)
            .child(note("Locking cancels running transfers and returns to the master key screen. Any unsaved edits in an open file are kept and come back after you unlock."))
            .child(remember_row)
            .child(note(if self.remember.available {
                "Keeps a key in the system keychain and opens the vault with it only when the app starts. Lock and auto-lock still ask for the master key."
            } else {
                "Not available on this system."
            }));
        panel = panel
            .child(
                h_flex().mt(px(scale::SP_2)).pt(px(scale::SP_3)).border_t_1().border_color(color(p.line_soft)).child(
                    Checkbox::new("check-updates-at-launch")
                        .label("Check for updates at launch")
                        .checked(self.settings.check_updates_at_launch)
                        .on_click(cx.listener(|this, checked: &bool, _, cx| this.set_check_at_launch(*checked, cx))),
                ),
            )
            .child(update_row);
        if !update_status.is_empty() {
            panel = panel.child(if self.update.phase == UpdatePhase::Error { ui::field_error(update_status, cx) } else { ui::hint(update_status, scale::TEXT_SM, cx) });
        }
        panel = panel.child(note("Asks GitHub for the latest release and nothing else. Updating means downloading the new version yourself; the app never replaces itself."));
        if !self.error.is_empty() {
            panel = panel.child(ui::field_error(self.error.clone(), cx));
        }
        panel
    }
}
