#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]
mod browse;
mod browser;
mod about;
mod platform;
mod ops;
mod queue;
mod viewer;
mod icons;
mod theme;
mod ui;
mod profile_form_model;
mod unlock_wait;
mod data_dir;
mod event_batch;
mod app_shell;
mod backend;
mod idle_timer;
mod master_key_view;
mod profile_form_view;
mod profiles_view;
mod settings_panel;
mod status_text;
#[cfg(test)]
mod test_support;

use std::sync::Arc;

use gpui::{App, AppContext, Application, Bounds, WindowBounds, WindowOptions, px, size};
use gpui_component::Root;
use s3_commander_core::app_state::AppState;
use s3_commander_core::channel_sink::channel_sink;
use s3_commander_core::key_store::{KeyStore, SystemKeyStore};

use crate::app_shell::AppShell;
use crate::backend::Backend;

/// Debug builds only: `S3C_DATA_DIR` runs against a sandbox folder (and an in-memory key store), and
/// with it `S3C_DEV_MASTER_KEY` / `S3C_DEV_VIEW` (profiles | form | browser | browser-marks | browser-menu | browser-path | browser-source | ops-delete | ops-conflicts | ops-queue | ops-drag, with `S3C_DEV_DIRS=left;right` sandbox folders) script a screenshot run. Release
/// builds ignore all three, so they always use the real folder and the OS keychain.
#[cfg(debug_assertions)]
fn sandbox() -> Option<(std::path::PathBuf, Box<dyn KeyStore>, Option<app_shell::DevAutopilot>)> {
    let dir = std::env::var(data_dir::OVERRIDE_VAR).ok().filter(|dir| !dir.is_empty())?;
    let dir = std::path::PathBuf::from(dir);
    if let Err(message) = data_dir::refuse_real_dir(&dir, dirs::data_dir().as_deref()) {
        eprintln!("{message}");
        std::process::exit(2);
    }
    let dev = app_shell::DevAutopilot { master_key: std::env::var("S3C_DEV_MASTER_KEY").ok(), view: std::env::var("S3C_DEV_VIEW").ok(), dirs: std::env::var("S3C_DEV_DIRS").ok() };
    Some((dir, Box::new(s3_commander_core::key_store::memory::MemoryKeyStore::new()), Some(dev)))
}

#[cfg(not(debug_assertions))]
fn sandbox() -> Option<(std::path::PathBuf, Box<dyn KeyStore>, Option<app_shell::DevAutopilot>)> {
    None
}

fn main() {
    let (data_dir, store, dev) = match sandbox() {
        Some(sandboxed) => sandboxed,
        None => (data_dir::resolve(None, dirs::data_dir()).expect("no data dir"), Box::new(SystemKeyStore::new()) as Box<dyn KeyStore>, None),
    };
    let (sink, events) = channel_sink();
    let backend = Arc::new(Backend::new(Arc::new(AppState::new(&data_dir, Arc::new(sink), store))));

    Application::new().with_assets(icons::Assets).run(move |cx: &mut App| {
        gpui_component::init(cx);
        browser::init(cx);
        // The macOS app menu (other platforms have no menu bar: the toolbar About button covers them).
        cx.on_action(|_: &about::about_view::Quit, cx| browser::quit(cx));
        // one window: closing it ends the app on every platform (macOS would otherwise keep a window-less app running)
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        cx.bind_keys([gpui::KeyBinding::new("cmd-q", about::about_view::Quit, None)]);
        cx.set_menus(vec![gpui::Menu {
            name: "S3 Commander".into(),
            items: vec![gpui::MenuItem::action("About S3 Commander", about::about_view::About), gpui::MenuItem::separator(), gpui::MenuItem::action("Quit S3 Commander", about::about_view::Quit)],
        }]);
        let mut options = WindowOptions::default();
        options.titlebar = Some(gpui::TitlebarOptions { title: Some("S3 Commander".into()), ..Default::default() });
        options.window_bounds = Some(WindowBounds::Windowed(Bounds::centered(None, size(px(1000.), px(720.)), cx)));
        cx.open_window(options, |window, cx| {
            // Debug sandbox runs only: `S3C_DEV_THEME=dark|light` pins a theme for screenshots instead of following the OS.
            #[cfg(debug_assertions)]
            let forced = std::env::var("S3C_DEV_THEME").ok();
            #[cfg(not(debug_assertions))]
            let forced: Option<String> = None;
            match forced {
                Some(forced) => theme::apply(if forced == "dark" { gpui_component::theme::ThemeMode::Dark } else { gpui_component::theme::ThemeMode::Light }, Some(window), cx),
                None => theme::follow_system(window, cx),
            }
            let view = cx.new(|cx| AppShell::new(backend, data_dir.clone(), events, dev, window, cx));
            cx.new(|cx| Root::new(view, window, cx))
        })
        .expect("open window");
        cx.activate(true);
    });
}
