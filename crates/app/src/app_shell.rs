//! The window's root view: launch unlock, then master key -> profiles / browser placeholder, and
//! Lock back to the master key. Owns the idle timer (auto-lock) and consumes the job-event channel.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::prelude::FluentBuilder;
use gpui::{AppContext, Context, Entity, FocusHandle, FontWeight, InteractiveElement, IntoElement, ParentElement, Render, StatefulInteractiveElement, Styled, Window, div, px};
use gpui_component::{ActiveTheme, h_flex, v_flex};
use s3_commander_core::channel_sink::JobEvent;
use s3_commander_core::unlock_throttle::{Clock, SystemClock};
use tokio::sync::mpsc::UnboundedReceiver;

use crate::about::about_api::{AppStateAboutApi, SystemFileManager};
use crate::about::about_flow::{AboutFlow, AboutStore};
use crate::about::about_view::{About, AboutView};
use crate::backend::Backend;
use crate::platform::GpuiClipboard;
use crate::browser::browser_view::BrowserView;
use crate::browser::popup::{self, BoundsCell, ItemKind};
use crate::event_batch::{EventBatch, JobEventConsumer};
use crate::idle_timer::{IdleTimer, Poll};
use crate::master_key_view::{MasterKeyEvent, MasterKeyView};
use crate::profiles_view::ProfilesView;
use crate::settings_panel::{SettingsEvent, SettingsPanel};
use crate::icons::Icon;
use crate::theme::scale;
use crate::ui::{self, Kind};

/// Sandbox-only launch script for screenshots (see `main`).
pub struct DevAutopilot {
    pub master_key: Option<String>,
    pub view: Option<String>,
    /// `left;right` folders for the `browser*` views (a sandbox tempdir), so no real folder is listed.
    pub dirs: Option<String>,
}

enum Phase {
    /// Trying the remembered key at launch.
    Launching,
    Locked(Entity<MasterKeyView>),
    Unlocked(View),
}

#[derive(Clone)]
enum View {
    Browser,
    Profiles(Entity<ProfilesView>),
}

pub struct AppShell {
    backend: Arc<Backend>,
    phase: Phase,
    settings: Entity<SettingsPanel>,
    settings_open: bool,
    data_dir: PathBuf,
    /// Created on the first unlock and kept, so the panels survive Manage profiles and back.
    browser: Option<Entity<BrowserView>>,
    profile_menu: bool,
    profile_bounds: BoundsCell,
    idle: IdleTimer,
    /// The idle timer's clock; a test swaps in a manual one.
    clock: Rc<dyn Clock>,
    locking: bool,
    job_events: usize,
    /// Phase 4 hook: receives every coalesced batch of job events (the queue UI). `None` until then.
    job_consumer: Option<Box<dyn JobEventConsumer>>,
    focus: FocusHandle,
    /// The About dialog (toolbar button and the macOS app menu); it is hosted here so it also opens on the lock screen.
    about_store: AboutStore,
    about_flow: AboutFlow,
    about: Entity<AboutView>,
    /// Its toast: the shell has no browser on the lock screen, so a failure to open the folder shows in the About flow's own store only.
    _subs: Vec<gpui::Subscription>,
}

/// Keeps the UI from redrawing for every progress tick.
const EVENT_COALESCE: Duration = Duration::from_millis(50);
const UPDATE_CHECK_DELAY: Duration = Duration::from_secs(5);

impl AppShell {
    pub fn new(backend: Arc<Backend>, data_dir: PathBuf, mut events: UnboundedReceiver<JobEvent>, dev: Option<DevAutopilot>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let settings = cx.new(|cx| SettingsPanel::new(backend.clone(), cx));
        // An update found by a check shows as a toolbar button, so the shell redraws with the panel.
        cx.observe(&settings, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&settings, |this, _panel, event: &SettingsEvent, _cx| match event {
            SettingsEvent::AutoLockChanged(minutes) => this.idle.set_minutes(*minutes, this.clock.now_ms()),
        })
        .detach();

        cx.spawn(async move |this, cx| {
            let mut batch = EventBatch::default();
            while let Some(first) = events.recv().await {
                batch.push(first);
                cx.background_executor().timer(EVENT_COALESCE).await;
                while let Ok(next) = events.try_recv() {
                    batch.push(next);
                }
                let taken = batch.take();
                if this.update(cx, |view, cx| {
                    view.job_events += taken.len();
                    // Events that arrive after the lock (a stopped job's last words) must not refill the queue.
                    if let (Some(consumer), Phase::Unlocked(_)) = (view.job_consumer.as_mut(), &view.phase) {
                        consumer.consume(taken);
                    }
                    cx.notify();
                }).is_err()
                {
                    break;
                }
            }
        })
        .detach();

        let about_store = AboutStore::default();
        let clipboard = Arc::new(GpuiClipboard::default());
        let toast = crate::ops::toast::ToastStore::new(Arc::new(SystemClock));
        let about_flow = AboutFlow::new(about_store.clone(), Arc::new(AppStateAboutApi::new(backend.clone(), Arc::new(SystemFileManager))), clipboard.clone(), toast);
        let about = {
            let (store, flow) = (about_store.clone(), about_flow.clone());
            cx.new(|_| AboutView::new(store, flow, Some(clipboard)))
        };
        let (about_tx, mut about_rx) = tokio::sync::mpsc::unbounded_channel::<()>();
        about_store.set_listener(Arc::new(move || {
            let _ = about_tx.send(());
        }));
        cx.spawn(async move |this, cx| {
            while about_rx.recv().await.is_some() {
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        })
        .detach();
        let shell_handle = cx.entity().downgrade();
        gpui::App::on_action(std::ops::DerefMut::deref_mut(cx), move |_: &About, app: &mut gpui::App| {
            let _ = shell_handle.update(app, |shell, cx| shell.open_about(cx));
        });
        let status = backend.state.vault_status();
        let phase = if status.exists { Phase::Launching } else { Phase::Locked(Self::master_key_view(&backend, false, window, cx)) };
        let mut shell = Self { backend, phase, settings, settings_open: false, data_dir, browser: None, profile_menu: false, profile_bounds: Default::default(), idle: IdleTimer::new(0, SystemClock.now_ms()), clock: Rc::new(SystemClock), locking: false, job_events: 0, job_consumer: None, focus: cx.focus_handle(), about_store, about_flow, about, _subs: Vec::new() };
        // Window-level observers: text typed into an Input is handled by the input's own handler, so
        // key listeners on the root div may not see it; keystroke observers see every dispatched keystroke.
        shell._subs.push(cx.observe_keystrokes(|this, event, window, cx| {
            this.idle.activity(this.clock.now_ms());
            if event.keystroke.key == "escape" && this.settings_open {
                this.close_settings(window, cx);
            }
            if event.keystroke.key == "escape" && this.profile_menu {
                this.profile_menu = false;
                cx.notify();
            }
        }));
        shell._subs.push(cx.observe_window_activation(window, |this, _window, _cx| this.idle.activity(this.clock.now_ms())));
        let dirs = dev.as_ref().and_then(|dev| dev.dirs.clone());
        match dev.and_then(|dev| dev.master_key.map(|key| (key, dev.view))) {
            Some((key, view)) if status.exists => shell.dev_unlock(key, view, dirs, window, cx),
            _ if status.exists => shell.launch_unlock(window, cx),
            _ => {}
        }
        shell.start_idle_tick(window, cx);
        shell
    }

    /// The toolbar button and the app menu item.
    pub fn open_about(&mut self, cx: &mut Context<Self>) {
        let flow = self.about_flow.clone();
        cx.spawn(async move |_, _| flow.open().await).detach();
    }

    /// Tests: a manual clock for the idle timer.
    #[cfg(test)]
    pub fn set_clock(&mut self, clock: Rc<dyn Clock>) {
        self.idle = IdleTimer::new(0, clock.now_ms());
        self.clock = clock;
    }

    /// The queue that consumes the job events (`Ops::job_consumer`).
    pub fn set_job_consumer(&mut self, consumer: Box<dyn JobEventConsumer>) {
        self.job_consumer = Some(consumer);
    }

    fn master_key_view(backend: &Arc<Backend>, exists: bool, window: &mut Window, cx: &mut Context<Self>) -> Entity<MasterKeyView> {
        let backend = backend.clone();
        let view = cx.new(|cx| MasterKeyView::new(backend, exists, window, cx));
        cx.subscribe_in(&view, window, |this, _view, _event: &MasterKeyEvent, window, cx| this.on_unlocked(true, window, cx)).detach();
        view
    }

    /// Once per run: open with the remembered key when there is one, otherwise the master key screen.
    fn launch_unlock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let task = self.backend.blocking(|state| state.vault_unlock_remembered());
        cx.spawn_in(window, async move |this, cx| {
            let opened = task.await.unwrap_or(false);
            let _ = this.update_in(cx, |shell, window, cx| {
                if opened {
                    shell.on_unlocked(true, window, cx);
                } else {
                    shell.phase = Phase::Locked(Self::master_key_view(&shell.backend, true, window, cx));
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn dev_unlock(&mut self, key: String, view: Option<String>, dirs: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let task = self.backend.blocking(move |state| state.vault_unlock(&key).is_ok());
        cx.spawn_in(window, async move |this, cx| {
            let opened = task.await.unwrap_or(false);
            let _ = this.update_in(cx, |shell, window, cx| {
                if !opened {
                    return;
                }
                // A browser run with sandbox folders opens them instead of restoring (the first run would list the home directory).
                let scripted = view.as_deref().is_some_and(|view| view.starts_with("browser") || view.starts_with("ops-") || view.starts_with("viewer-") || view.starts_with("presign-")) && dirs.is_some();
                shell.on_unlocked(!scripted, window, cx);
                if scripted {
                    let (left, right) = dirs.as_deref().and_then(|dirs| dirs.split_once(';')).map(|(l, r)| (l.to_string(), r.to_string())).unwrap_or_default();
                    if let Some(browser) = &shell.browser {
                        let script = view.clone().unwrap_or_default();
                        browser.update(cx, |browser, cx| browser.dev_setup(left, right, script, window, cx));
                    }
                } else if view.as_deref() == Some("about") {
                    shell.open_about(cx);
                } else if let Some(view) = view {
                    shell.show_profiles(window, cx);
                    if view == "settings" {
                        shell.settings_open = true;
                    }
                    if view == "form" {
                        if let Phase::Unlocked(View::Profiles(profiles)) = &shell.phase {
                            profiles.update(cx, |profiles, cx| profiles.open_demo_form(window, cx));
                        }
                    }
                }
            });
        })
        .detach();
    }

    fn on_unlocked(&mut self, restore: bool, window: &mut Window, cx: &mut Context<Self>) {
        // The timer starts on Never and follows the settings once the (off-thread) load reports them.
        self.idle = IdleTimer::new(0, self.clock.now_ms());
        self.settings.update(cx, |panel, cx| panel.reload(cx));
        // One quiet update check per launch, a few seconds after the vault opens (never on the master key screen).
        let settings = self.settings.clone();
        cx.spawn(async move |_, cx| {
            cx.background_executor().timer(UPDATE_CHECK_DELAY).await;
            let _ = settings.update(cx, |panel, cx| panel.launch_check(cx));
        })
        .detach();
        self.settings_open = false;
        self.phase = Phase::Unlocked(View::Browser);
        let browser = match &self.browser {
            Some(browser) => browser.clone(),
            None => {
                let (backend, data_dir) = (self.backend.clone(), self.data_dir.clone());
                let browser = cx.new(|cx| BrowserView::new(backend, data_dir, window, cx));
                let consumer = browser.read(cx).ops.job_consumer();
                self.set_job_consumer(consumer);
                self.browser = Some(browser.clone());
                browser
            }
        };
        browser.update(cx, |browser, cx| {
            browser.start(restore, window, cx);
            browser.attach_ops(cx);
            browser.focus_active(window, cx);
        });
        cx.notify();
    }

    /// Manual Lock and the idle auto-lock: stop transfers, drop the client, lock, show the master key screen.
    fn lock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.locking || !matches!(self.phase, Phase::Unlocked(_)) {
            return;
        }
        self.locking = true;
        self.profile_menu = false;
        if let Some(browser) = &self.browser {
            browser.update(cx, |browser, cx| browser.on_lock(cx));
        }
        self.idle.stop();
        let task = self.backend.run(|state| async move { state.vault_lock().await });
        cx.spawn_in(window, async move |this, cx| {
            let _ = task.await;
            let _ = this.update_in(cx, |shell, window, cx| {
                shell.locking = false;
                shell.settings_open = false;
                // After the vault lock: the stopped jobs' events are in, so the queue can be forgotten for good.
                if let Some(browser) = &shell.browser {
                    browser.update(cx, |browser, cx| browser.after_lock(cx));
                }
                shell.phase = Phase::Locked(Self::master_key_view(&shell.backend, true, window, cx));
                cx.notify();
            });
        })
        .detach();
    }

    /// Checks the idle timer once a second; it locks through the same path as the Lock button.
    fn start_idle_tick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let alive = this
                    .update_in(cx, |shell, window, cx| {
                        if matches!(shell.phase, Phase::Unlocked(_)) && shell.idle.poll(shell.clock.now_ms()) == Poll::Fired {
                            shell.lock(window, cx);
                        }
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        })
        .detach();
    }

    fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_open = false;
        window.focus(&self.focus);
        cx.notify();
    }

    fn show_profiles(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let backend = self.backend.clone();
        let view = cx.new(|cx| ProfilesView::new(backend, window, cx));
        self.phase = Phase::Unlocked(View::Profiles(view));
        cx.notify();
    }

    fn profile_popup(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let anchor = self.profile_bounds.get();
        let (profiles, current) = match &self.browser {
            Some(browser) => {
                let browser = browser.read(cx);
                (browser.profiles.iter().map(|profile| (profile.id.clone(), profile.name.clone())).collect::<Vec<_>>(), browser.store.read(|state| state.profile_id.clone()))
            }
            None => (Vec::new(), None),
        };
        let mut list = popup::surface(cx).min_w(px(180.));
        if profiles.is_empty() {
            list = list.child(popup::item("profile-none", "(no profiles)", None, ItemKind::Disabled, false, false, cx));
        }
        for (n, (id, name)) in profiles.into_iter().enumerate() {
            let selected = Some(&id) == current.as_ref();
            list = list.child(popup::item(("profile-opt", n), name, None, ItemKind::Normal, selected, false, cx).on_click(cx.listener(move |this, _, _, cx| {
                this.profile_menu = false;
                if let Some(browser) = &this.browser {
                    browser.update(cx, |browser, cx| browser.select_profile(&id, cx));
                }
                cx.notify();
            })));
        }
        let list = list.occlude().on_mouse_down_out(cx.listener(|this, _, _, cx| {
            this.profile_menu = false;
            cx.notify();
        }));
        gpui::deferred(gpui::anchored().position(gpui::point(anchor.origin.x, anchor.origin.y + anchor.size.height + px(2.))).snap_to_window_with_margin(px(4.)).child(list)).with_priority(10).into_any_element()
    }

    fn top_bar(&self, view: &View, cx: &mut Context<Self>) -> impl IntoElement {
        let switch = match view {
            View::Browser => ui::button("to-profiles", "Manage profiles", Kind::Secondary, cx).on_click(cx.listener(|this, _, window, cx| this.show_profiles(window, cx))),
            View::Profiles(_) => ui::button("back", "Back", Kind::Secondary, cx).on_click(cx.listener(|this, _, window, cx| {
                this.phase = Phase::Unlocked(View::Browser);
                // The profile list may have changed: reload it and the buckets.
                if let Some(browser) = &this.browser {
                    browser.update(cx, |browser, cx| {
                        browser.start(true, window, cx);
                        browser.focus_active(window, cx);
                    });
                }
                cx.notify();
            })),
        };
        let settings = ui::with_icon(ui::button("settings", "Settings", Kind::Secondary, cx), Icon::Gear).on_click(cx.listener(|this, _, window, cx| {
            if this.settings_open {
                return this.close_settings(window, cx);
            }
            this.settings_open = true;
            // Focus leaves any form input so Escape reaches the shell.
            window.focus(&this.focus);
            this.settings.update(cx, |panel, cx| panel.reload(cx));
            cx.notify();
        }));
        let about = ui::with_icon(ui::button("about", "About", Kind::Secondary, cx), Icon::Info).on_click(cx.listener(|this, _, _, cx| this.open_about(cx)));
        let lock = ui::with_icon(ui::button("lock", "Lock", Kind::Secondary, cx), Icon::Lock).on_click(cx.listener(|this, _, window, cx| this.lock(window, cx)));
        let p = *crate::theme::current(cx);
        let mut bar = h_flex()
            .gap(px(scale::SP_2))
            .px(px(scale::SP_4))
            .py(px(scale::SP_2))
            .items_center()
            .child(ui::brand_mark(24., cx))
            .child(div().text_size(px(scale::TEXT_MD)).font_weight(FontWeight::BOLD).child("S3 Commander"))
            .child(div().flex_1());
        if let (View::Browser, Some(browser)) = (view, &self.browser) {
            let browser = browser.read(cx);
            if !browser.top_error.is_empty() {
                bar = bar.child(div().text_size(px(scale::TEXT_SM)).text_color(crate::theme::color(p.danger)).child(browser.top_error.clone()));
            }
            let current = browser.store.read(|state| state.profile_id.clone());
            let name = browser.profiles.iter().find(|profile| Some(&profile.id) == current.as_ref()).map(|profile| profile.name.clone()).unwrap_or_else(|| "(no profiles)".to_string());
            let switcher = h_flex()
                .id("profile-switcher")
                .relative()
                .h(px(scale::CONTROL_H))
                .px(px(scale::SP_2))
                .gap(px(scale::SP_1))
                .items_center()
                .rounded(px(scale::RADIUS))
                .border_1()
                .border_color(crate::theme::color(p.line))
                .bg(crate::theme::color(p.surface))
                .text_size(px(scale::TEXT_MD))
                .cursor_pointer()
                .hover(move |this| this.bg(crate::theme::color(p.surface_3)))
                .child(popup::track(&self.profile_bounds))
                .child(name)
                .child(crate::icons::icon(Icon::ChevronDown, 10., crate::theme::color(p.muted)))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.profile_menu = !this.profile_menu;
                    cx.notify();
                }));
            bar = bar.child(ui::hint("Profile", scale::TEXT_SM, cx)).child(switcher);
        }
        if let Some(version) = self.settings.read(cx).update_available().map(str::to_string) {
            bar = bar.child(ui::button("update-available", format!("Update {version} available"), Kind::Primary, cx).on_click(cx.listener(|this, _, window, cx| {
                this.settings_open = true;
                window.focus(&this.focus);
                cx.notify();
            })));
        }
        bar
            .child(switch)
            .child(settings)
            .child(about)
            .child(lock)
    }
}

impl Render for AppShell {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match &self.phase {
            Phase::Launching => h_flex()
                .size_full()
                .items_center()
                .justify_center()
                .child(ui::card(cx).w(px(380.)).p(px(scale::SP_5)).child(h_flex().gap(px(scale::SP_3)).items_center().child(ui::brand_mark(44., cx)).child(div().text_size(px(scale::TEXT_XL)).font_weight(FontWeight::BOLD).child("Unlocking..."))))
                .into_any_element(),
            Phase::Locked(view) => view.clone().into_any_element(),
            Phase::Unlocked(view) => {
                let content = match view {
                    View::Browser => match &self.browser {
                        Some(browser) => browser.clone().into_any_element(),
                        None => div().into_any_element(),
                    },
                    View::Profiles(profiles) => profiles.clone().into_any_element(),
                };
                let mut column = v_flex().size_full().child(self.top_bar(view, cx)).child(div().flex_1().min_h_0().child(content));
                if self.settings_open {
                    // Click-away layer under the popover.
                    column = column
                        .child(div().absolute().top(px(46.)).left_0().right_0().bottom_0().occlude().on_mouse_down(gpui::MouseButton::Left, cx.listener(|this, _, window, cx| this.close_settings(window, cx))))
                        .child(div().absolute().top(px(46.)).right(px(scale::SP_4)).occlude().child(self.settings.clone()));
                }
                if matches!(view, View::Browser) && self.browser.as_ref().is_some_and(|browser| browser.read(cx).modal_open()) {
                    // The dialog's scrim covers the browser only; dim the top bar too and keep its buttons out of reach.
                    column = column.child(div().absolute().top_0().left_0().right_0().h(px(46.)).occlude().bg(cx.theme().overlay));
                }
                if self.profile_menu && matches!(view, View::Browser) {
                    column = column.child(self.profile_popup(cx));
                }
                column.into_any_element()
            }
        };
        let about_open = self.about_store.is_open();
        // Any pointer, key or wheel input counts as activity for the auto-lock.
        div()
            .relative()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .font_family(cx.theme().font_family.clone())
            .text_size(px(scale::TEXT_MD))
            .on_mouse_move(cx.listener(|this, _, _, _| this.idle.activity(this.clock.now_ms())))
            .track_focus(&self.focus)
            .capture_any_mouse_down(cx.listener(|this, _, _, _| this.idle.activity(this.clock.now_ms())))
            .on_scroll_wheel(cx.listener(|this, _, _, _| this.idle.activity(this.clock.now_ms())))
            .child(body)
            .when(about_open, |this| this.child(self.about.clone()))
    }
}

#[cfg(test)]
#[path = "app_shell_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "app_shell_update_tests.rs"]
mod update_tests;
