//! The About dialog as GPUI: icon, name and version, build, a one-line description,
//! platform, runtime, the configuration folder, links (folder, GitHub, issues), licence, and a copy button.
//! Esc and Close dismiss it; Close has the first focus; Tab stays inside. It is hosted by the window's root view,
//! so the macOS app menu item can open it on the lock screen too.

use std::sync::Arc;

use gpui::{AnyElement, Context, FocusHandle, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window, div, px};
use gpui_component::{h_flex, v_flex};

use super::about_flow::{AboutFlow, AboutStore};
use super::about_logic::{APP_NAME, REPO_URL, build_line, issues_url, runtime_line};
use crate::browser::dialog_view::scrim;
use crate::browser::modal_kit::{Handles, modal_box, modal_title, trap_tab};
use crate::browser::{DIALOG_CONTEXT, DialogBackTab, DialogTab};
use crate::icons::{Icon, icon};
use crate::platform::GpuiClipboard;
use crate::theme::{color, current, scale};
use crate::ui::{self, Kind};

gpui::actions!(app, [About, Quit]);

#[derive(Debug, Clone, Copy, PartialEq)]
enum ACmd {
    Close,
    Folder,
    GitHub,
    Issues,
    Copy,
}

pub struct AboutView {
    store: AboutStore,
    flow: AboutFlow,
    clipboard: Option<Arc<GpuiClipboard>>,
    handles: Handles,
    stops: Vec<FocusHandle>,
    root: Option<FocusHandle>,
    focused: bool,
    /// What had the keyboard when the dialog opened (a viewer's editor, a panel): it gets it back on close.
    previous_focus: Option<FocusHandle>,
}

impl AboutView {
    pub fn new(store: AboutStore, flow: AboutFlow, clipboard: Option<Arc<GpuiClipboard>>) -> Self {
        Self { store, flow, clipboard, handles: Handles::default(), stops: Vec::new(), root: None, focused: false, previous_focus: None }
    }

    fn run(&mut self, cmd: ACmd, window: &mut Window, cx: &mut Context<Self>) {
        let flow = self.flow.clone();
        match cmd {
            ACmd::Close => {
                flow.close();
                if let Some(previous) = self.previous_focus.take() {
                    window.focus(&previous);
                }
            }
            ACmd::Folder => cx.spawn(async move |_, _| flow.open_config_dir().await).detach(),
            ACmd::GitHub => cx.open_url(REPO_URL),
            ACmd::Issues => cx.open_url(&issues_url()),
            ACmd::Copy => {
                flow.copy_details();
                if let Some(clipboard) = &self.clipboard {
                    clipboard.flush(cx);
                }
            }
        }
        cx.notify();
    }

    fn link(&mut self, id: &str, label: &str, cmd: ACmd, cx: &mut Context<Self>) -> AnyElement {
        let handle = self.handles.get(id, cx);
        self.stops.push(handle.clone());
        let pal = *current(cx);
        div()
            .id(SharedString::from(id.to_string()))
            .debug_selector({
                let selector = id.to_string();
                move || selector.clone()
            })
            .track_focus(&handle)
            .px(px(scale::SP_1))
            .rounded(px(scale::RADIUS))
            .text_color(color(pal.accent))
            .text_size(px(scale::TEXT_MD))
            .cursor_pointer()
            .hover(|this| this.underline())
            .focus(move |this| ui::focus_ring(this, pal))
            .child(label.to_string())
            .on_click(cx.listener(move |this, _, window, cx| this.run(cmd, window, cx)))
            .into_any_element()
    }
}

impl Render for AboutView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(info) = self.store.info() else {
            self.focused = false;
            return div().into_any_element();
        };
        self.stops.clear();
        let pal = *current(cx);
        let root = self.root.get_or_insert_with(|| cx.focus_handle()).clone();
        let facts = v_flex()
            .gap(px(2.))
            .text_size(px(scale::TEXT_SM))
            .child(format!("Platform: {}", info.platform))
            .child(runtime_line(&info.framework_version))
            .child(div().id("about-path").debug_selector(|| "about-path".into()).overflow_x_hidden().text_ellipsis().whitespace_nowrap().child(format!("Configuration: {}", info.config_dir)));
        let links = h_flex().gap(px(scale::SP_2)).flex_wrap().child(self.link("about-folder", "Open Configuration Folder", ACmd::Folder, cx)).child(self.link("about-github", "GitHub", ACmd::GitHub, cx)).child(self.link("about-issues", "Report an issue", ACmd::Issues, cx));
        let body = v_flex()
            .gap(px(scale::SP_2))
            .flex_1()
            .min_w_0()
            .child(div().text_size(px(scale::TEXT_LG)).font_weight(FontWeight::BOLD).child(format!("{APP_NAME} {}", info.version)))
            .child(div().child(build_line(&info.build)))
            .child(div().child("A Total Commander-style dual-pane file manager for MinIO and any S3-compatible server."))
            .child(facts)
            .child(links)
            .child(div().text_size(px(scale::TEXT_SM)).text_color(color(pal.muted)).child("Copyright \u{a9} 2026 Duy Dinh Vinh").child(div().child("Licensed under the MIT License")));
        let copy_handle = self.handles.get("about-copy", cx);
        let close_handle = self.handles.get("about-close", cx);
        self.stops.extend([copy_handle.clone(), close_handle.clone()]);
        let copy = h_flex()
            .id("about-copy")
            .debug_selector(|| "about-copy".into())
            .track_focus(&copy_handle)
            .size(px(scale::CONTROL_H))
            .items_center()
            .justify_center()
            .rounded(px(scale::RADIUS))
            .border_1()
            .border_color(color(pal.line))
            .bg(color(pal.surface))
            .cursor_pointer()
            .hover(move |this| this.bg(color(pal.surface_3)))
            .focus(move |this| ui::focus_ring(this, pal))
            .child(icon(Icon::Copy, 14., color(pal.fg)))
            .on_click(cx.listener(|this, _, window, cx| this.run(ACmd::Copy, window, cx)));
        let close = ui::focus_button("about-close", "Close", Kind::Primary, true, &close_handle, cx).on_click(cx.listener(|this, _, window, cx| this.run(ACmd::Close, window, cx)));
        if !self.focused {
            self.focused = true;
            self.previous_focus = window.focused(cx);
            window.focus(&close_handle);
        }
        let boxed = modal_box(520., cx)
            .id("about-dialog")
            .debug_selector(|| "about-dialog".into())
            .track_focus(&root)
            .key_context(DIALOG_CONTEXT)
            .on_action(cx.listener(|this, _: &DialogTab, window, cx| {
                trap_tab(&this.stops, false, window, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &DialogBackTab, window, cx| {
                trap_tab(&this.stops, true, window, cx);
                cx.notify();
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    if !event.is_held {
                        this.run(ACmd::Close, window, cx);
                    }
                }
            }))
            .child(modal_title(format!("About {APP_NAME}")))
            .child(h_flex().gap(px(scale::SP_4)).items_start().child(ui::brand_mark(72., cx)).child(body))
            .child(h_flex().gap(px(scale::SP_2)).justify_end().child(copy).child(close));
        div().absolute().top_0().left_0().size_full().child(scrim(cx).child(boxed)).into_any_element()
    }
}
