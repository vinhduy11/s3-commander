//! Headless interaction tests of the master-key screen.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{TestAppContext, VisualTestContext};

use super::*;
use crate::test_support::{Sandbox, click, init, open, press, wait_until};

fn watch_done(view: &Entity<MasterKeyView>, cx: &mut VisualTestContext) -> Rc<Cell<bool>> {
    let done = Rc::new(Cell::new(false));
    let flag = done.clone();
    cx.update(|_, cx| cx.subscribe(view, move |_, _: &MasterKeyEvent, _| flag.set(true)).detach());
    done
}

fn typed(view: &Entity<MasterKeyView>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |v, cx| v.key.read(cx).value().to_string())
}

#[gpui::test]
async fn typing_goes_into_the_key_input_without_a_click(cx: &mut TestAppContext) {
    init(cx);
    let sandbox = Sandbox::new(Some("correct horse"));
    let backend = sandbox.backend.clone();
    let (view, cx) = open(cx, |window, cx| MasterKeyView::new(backend, true, window, cx));
    cx.simulate_input("correct horse");
    assert_eq!(typed(&view, cx), "correct horse");
}

#[gpui::test]
async fn typing_a_key_and_pressing_enter_unlocks(cx: &mut TestAppContext) {
    init(cx);
    let sandbox = Sandbox::new(Some("correct horse"));
    let backend = sandbox.backend.clone();
    let (view, cx) = open(cx, |window, cx| MasterKeyView::new(backend, true, window, cx));
    let done = watch_done(&view, cx);
    cx.simulate_input("correct horse");
    press(cx, "enter");
    wait_until(cx, |_| done.get());
    assert!(sandbox.backend.state.vault_status().unlocked);
    assert_eq!(typed(&view, cx), "", "the key field is cleared after unlocking");
}

#[gpui::test]
async fn clicking_unlock_unlocks(cx: &mut TestAppContext) {
    init(cx);
    let sandbox = Sandbox::new(Some("correct horse"));
    let backend = sandbox.backend.clone();
    let (view, cx) = open(cx, |window, cx| MasterKeyView::new(backend, true, window, cx));
    let done = watch_done(&view, cx);
    cx.simulate_input("correct horse");
    click(cx, "master-key-submit");
    wait_until(cx, |_| done.get());
}

#[gpui::test]
async fn a_wrong_key_shows_the_error_and_the_wait_and_blocks_unlock(cx: &mut TestAppContext) {
    init(cx);
    let sandbox = Sandbox::new(Some("correct horse"));
    let backend = sandbox.backend.clone();
    let (view, cx) = open(cx, |window, cx| MasterKeyView::new(backend, true, window, cx));
    let done = watch_done(&view, cx);
    cx.simulate_input("wrong");
    press(cx, "enter");
    wait_until(cx, |cx| view.read_with(cx, |v, _| !v.busy && !v.error.is_empty()));
    assert!(!done.get());
    wait_until(cx, |cx| view.read_with(cx, |v, _| v.wait.remaining_secs(now_ms()) > 0));
    // While the wait runs, neither Enter nor the button submits: the right key is not tried.
    let (state, correct) = (sandbox.backend.state.clone(), "correct horse");
    view.update_in(cx, |v, window, cx| v.key.update(cx, |input, cx| input.set_value(correct, window, cx)));
    press(cx, "enter");
    click(cx, "master-key-submit");
    cx.run_until_parked();
    assert!(!view.read_with(cx, |v, _| v.busy));
    assert!(!state.vault_status().unlocked);
    assert!(!done.get());
}

#[gpui::test]
async fn unlock_works_again_once_the_wait_is_over(cx: &mut TestAppContext) {
    init(cx);
    let sandbox = Sandbox::new(Some("correct horse"));
    let backend = sandbox.backend.clone();
    let (view, cx) = open(cx, |window, cx| MasterKeyView::new(backend, true, window, cx));
    let done = watch_done(&view, cx);
    cx.simulate_input("wrong");
    press(cx, "enter");
    wait_until(cx, |cx| view.read_with(cx, |v, _| v.wait.remaining_secs(now_ms()) > 0));
    // First failure: 1 s.
    wait_until(cx, |cx| view.read_with(cx, |v, _| v.wait.remaining_secs(now_ms()) == 0));
    view.update_in(cx, |v, window, cx| v.key.update(cx, |input, cx| input.set_value("correct horse", window, cx)));
    press(cx, "enter");
    wait_until(cx, |_| done.get());
}

#[gpui::test]
async fn create_needs_matching_keys_and_then_creates_the_vault(cx: &mut TestAppContext) {
    init(cx);
    let sandbox = Sandbox::new(None);
    let backend = sandbox.backend.clone();
    let (view, cx) = open(cx, |window, cx| MasterKeyView::new(backend, false, window, cx));
    let done = watch_done(&view, cx);
    cx.simulate_input("one");
    press(cx, "enter");
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |v, _| v.error.clone()), "Master keys do not match");
    assert!(!sandbox.backend.state.vault_status().exists);
    view.update_in(cx, |v, window, cx| v.confirm.update(cx, |input, cx| input.set_value("one", window, cx)));
    press(cx, "enter");
    wait_until(cx, |_| done.get());
    assert!(sandbox.backend.state.vault_status().exists);
}
