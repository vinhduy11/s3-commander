//! The transfer queue docked above the F-key bar (`queue_panel.tsx`): a one-line status that expands into
//! one row per job (title, state pill, progress bar, speed and ETA, Cancel / Retry / Dismiss, failures).
//! What a row shows comes from `queue::job_row`; the buttons come from `queue_logic::buttons_for`.

use gpui::prelude::FluentBuilder;
use gpui::{AnyElement, Context, FocusHandle, Window, Div, ElementId, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, SharedString, Stateful, StatefulInteractiveElement, Styled, div, px, relative};
use gpui_component::{h_flex, v_flex};
use s3_commander_core::transfer_job::JobState;

use crate::browser::browser_view::BrowserView;
use crate::icons::{Icon, icon};
use crate::queue::job_row::{JobRowModel, job_row};
use crate::queue::queue_logic::status_text;
use crate::theme::{FONT_MONO, Palette, color, current, scale};

/// The focus handle of a control of the queue, kept between frames under its id (so Tab can reach it).
fn handle(id: &ElementId, window: &mut Window, cx: &mut Context<BrowserView>) -> FocusHandle {
    window.use_keyed_state(id.clone(), cx, |_, cx| cx.focus_handle()).read(cx).clone()
}

/// The queue's small buttons (`.queue-actions button`): 22px, text-xs, a tab stop with a focus ring;
/// Enter and Space click it like a mouse press.
fn small_button(id: impl Into<ElementId>, label: &str, p: Palette, window: &mut Window, cx: &mut Context<BrowserView>) -> Stateful<Div> {
    let id = id.into();
    let selector = id.to_string();
    let focus = handle(&id, window, cx);
    h_flex()
        .id(id)
        .debug_selector(|| selector)
        .track_focus(&focus.tab_stop(true))
        .focus(move |this| crate::ui::focus_ring(this, p))
        .h(px(22.))
        .px(px(scale::SP_2))
        .items_center()
        .rounded(px(scale::RADIUS))
        .border_1()
        .border_color(color(p.line))
        .bg(color(p.surface))
        .text_size(px(scale::TEXT_XS))
        .text_color(color(p.fg))
        .cursor_pointer()
        .hover(move |this| this.bg(color(p.surface_3)))
        .child(label.to_string())
}

/// State pill colours (`.queue-state`): text on background.
pub fn pill(state: JobState, p: &Palette) -> (u32, u32) {
    match state {
        JobState::Running => (p.accent, p.accent_soft),
        JobState::Done => (p.ok, p.surface_2),
        JobState::Failed => (p.danger, p.danger_soft),
        JobState::Cancelling => (p.warn, p.warn_soft),
        JobState::Queued | JobState::Cancelled => (p.muted, p.surface_3),
    }
}

fn fill_color(state: JobState, p: &Palette) -> u32 {
    match state {
        JobState::Done => p.ok,
        JobState::Failed => p.danger,
        JobState::Cancelled | JobState::Queued => p.muted,
        _ => p.accent,
    }
}

impl BrowserView {
    pub(super) fn queue_view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = *current(cx);
        let state = self.ops.queue.snapshot();
        let expanded = state.expanded;
        let head = h_flex()
            .id("queue-head")
            .debug_selector(|| "queue-head".into())
            .track_focus(&self.queue_focus)
            .w_full()
            .min_h(px(26.))
            .px(px(scale::SP_2))
            .gap(px(scale::SP_1))
            .items_center()
            .text_size(px(scale::TEXT_SM))
            .cursor_pointer()
            .hover(move |this| this.bg(color(p.surface_2)))
            .focus(move |this| crate::ui::focus_ring(this, p))
            .child(icon(if expanded { Icon::ChevronDown } else { Icon::ChevronRight }, 10., color(p.muted)))
            .child(div().font_weight(FontWeight::SEMIBOLD).child("Transfers"))
            .child(div().id("queue-status").text_color(color(p.muted)).child(status_text(&state.jobs)))
            .on_click(cx.listener(|this, _, _, cx| {
                let open = this.ops.queue.read(|state| state.expanded);
                this.ops.queue.set_expanded(!open);
                cx.notify();
            }));
        let mut section = v_flex()
            .id("queue")
            .min_w_0()
            .border_1()
            .border_color(color(p.line))
            .rounded(px(scale::RADIUS))
            .bg(color(p.surface))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                // Esc collapses the open queue and keeps the focus on its head.
                if event.keystroke.key == "escape" && this.ops.queue.read(|state| state.expanded) {
                    cx.stop_propagation();
                    this.ops.queue.set_expanded(false);
                    window.focus(&this.queue_focus);
                    cx.notify();
                } else if matches!(event.keystroke.key.as_str(), "enter" | "space") && this.queue_focus.is_focused(window) {
                    cx.stop_propagation();
                    let open = this.ops.queue.read(|state| state.expanded);
                    this.ops.queue.set_expanded(!open);
                    cx.notify();
                }
            }))
            .child(head);
        if expanded {
            let finished = state.jobs.iter().any(|job| job.snapshot.state.is_finished());
            let mut body = v_flex().id("queue-body").max_h(px(232.)).overflow_y_scroll().border_t_1().border_color(color(p.line_soft));
            if finished {
                body = body.child(h_flex().justify_end().px(px(scale::SP_3)).py(px(scale::SP_1)).child(small_button("queue-clear", "Clear finished", p, window, cx).cursor_pointer().on_click(cx.listener(|this, _, _, cx| {
                    let actions = this.ops.queue_actions.clone();
                    cx.spawn(async move |_, _| actions.clear_finished().await).detach();
                }))));
            }
            if state.jobs.is_empty() {
                body = body.child(div().px(px(scale::SP_3)).py(px(scale::SP_2)).text_size(px(scale::TEXT_SM)).text_color(color(p.muted)).child("No transfers."));
            }
            for job in &state.jobs {
                body = body.child(self.queue_row(job_row(job), window, cx));
            }
            section = section.child(body);
        }
        section.into_any_element()
    }

    fn queue_row(&self, row: JobRowModel, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let p = *current(cx);
        let id = row.id.clone();
        let (pill_fg, pill_bg) = pill(row.state, &p);
        let mut buttons = h_flex().gap(px(scale::SP_1));
        for action in row.buttons {
            let (job_id, action) = (id.clone(), *action);
            let name = format!("queue-{}-{}", action.label().to_lowercase(), id);
            buttons = buttons.child(small_button(SharedString::from(name), action.label(), p, window, cx).on_click(cx.listener(move |this, _, _, cx| {
                let actions = this.ops.queue_actions.clone();
                let job_id = job_id.clone();
                cx.spawn(async move |_, _| actions.run_action(action, &job_id).await).detach();
            })));
        }
        let line = h_flex()
            .gap(px(scale::SP_2))
            .items_center()
            .child(div().flex_1().min_w_0().overflow_x_hidden().whitespace_nowrap().text_ellipsis().text_size(px(scale::TEXT_MD)).font_weight(FontWeight::MEDIUM).child(row.title.clone()))
            .child(div().px(px(scale::SP_2)).h(px(18.)).flex().items_center().rounded(px(scale::RADIUS_LG)).bg(color(pill_bg)).text_color(color(pill_fg)).text_size(px(scale::TEXT_XS)).child(row.state_label))
            .child(buttons);
        let bar = div()
            .id(SharedString::from(format!("queue-bar-{id}")))
            .debug_selector({
                let selector = format!("queue-bar-{id}");
                move || selector
            })
            .h(px(6.))
            .w_full()
            .rounded(px(3.))
            .bg(color(p.surface_3))
            .overflow_hidden()
            .child(div().h_full().w(relative(f32::from(row.percent) / 100.)).rounded(px(3.)).bg(color(fill_color(row.state, &p))));
        let mut meta = h_flex().flex_wrap().gap_x(px(scale::SP_3)).min_w_0().text_size(px(scale::TEXT_XS)).text_color(color(p.muted));
        if let Some(name) = &row.current_name {
            meta = meta.child(div().max_w(px(280.)).overflow_x_hidden().whitespace_nowrap().text_ellipsis().font_family(FONT_MONO).child(name.clone()));
        }
        for fact in &row.facts {
            meta = meta.child(div().child(fact.clone()));
        }
        let open = self.failures_open.contains(&row.id);
        let mut view = v_flex()
            .id(SharedString::from(format!("queue-row-{id}")))
            .gap(px(scale::SP_1))
            .px(px(scale::SP_3))
            .py(px(scale::SP_2))
            .border_b_1()
            .border_color(color(p.line_soft))
            .child(line)
            .child(bar)
            .child(meta)
            .when_some(row.message.clone(), |this, message| this.child(div().text_size(px(scale::TEXT_SM)).text_color(color(p.danger)).child(message)));
        if let Some(label) = row.failures_label.clone() {
            let toggle_id = id.clone();
            let failed_id = ElementId::from(SharedString::from(format!("queue-failed-{id}")));
            let focus = handle(&failed_id, window, cx);
            view = view.child(div().id(failed_id).debug_selector({
                let selector = format!("queue-failed-{id}");
                move || selector
            }).track_focus(&focus.tab_stop(true)).focus(move |this| crate::ui::focus_ring(this, p)).cursor_pointer().text_size(px(scale::TEXT_XS)).text_color(color(p.danger)).underline().child(label).on_click(cx.listener(move |this, _, _, cx| {
                if !this.failures_open.remove(&toggle_id) {
                    this.failures_open.insert(toggle_id.clone());
                }
                cx.notify();
            })));
            if open {
                let mut list = v_flex().id(SharedString::from(format!("queue-failures-{id}"))).max_h(px(120.)).overflow_y_scroll().pl(px(scale::SP_4)).text_size(px(scale::TEXT_XS));
                for failure in &row.failures {
                    list = list.child(v_flex().mb(px(scale::SP_1)).child(div().font_family(FONT_MONO).child(failure.name.clone())).child(div().text_color(color(p.muted)).child(failure.message.clone())));
                }
                if let Some(more) = &row.more_failures_text {
                    list = list.child(div().text_color(color(p.muted)).child(more.clone()));
                }
                view = view.child(list);
            }
        }
        view
    }
}
