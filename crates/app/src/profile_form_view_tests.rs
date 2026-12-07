//! Headless interaction tests of the profile form: typing, errors after touch, Save, AWS import.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{TestAppContext, VisualTestContext};

use super::*;
use crate::test_support::{Sandbox, click, init, open, wait_until};

fn blank() -> ProfileInput {
    ProfileInput { id: String::new(), name: String::new(), endpoint: String::new(), access_key: String::new(), secret_key: String::new(), region: "us-east-1".into(), transfer: Default::default() }
}

struct Rig {
    _sandbox: Sandbox,
    form: Entity<ProfileFormView>,
    submitted: Rc<RefCell<Vec<ProfileInput>>>,
}

fn setup(cx: &mut TestAppContext, others: Vec<String>) -> (Rig, &mut VisualTestContext) {
    init(cx);
    let sandbox = Sandbox::new(Some("pw"));
    let backend = sandbox.backend.clone();
    let (form, cx) = open(cx, |window, cx| ProfileFormView::new(backend, blank(), others, window, cx));
    cx.update(|window, _| window.activate_window());
    let submitted = Rc::new(RefCell::new(Vec::new()));
    let sink = submitted.clone();
    cx.update(|_, cx| cx.subscribe(&form, move |_, event: &ProfileFormEvent, _| if let ProfileFormEvent::Submit(input) = event { sink.borrow_mut().push(input.clone()) }).detach());
    (Rig { _sandbox: sandbox, form, submitted }, cx)
}

impl Rig {
    /// Focuses the input of `field` and types `text` into it (replacing what is there).
    fn type_into(&self, cx: &mut VisualTestContext, field: &'static str, text: &str) {
        self.form.update_in(cx, |view, window, cx| {
            let input = view.inputs.iter().find(|(name, _)| *name == field).unwrap().1.clone();
            input.update(cx, |input, cx| {
                input.focus(window, cx);
                input.set_value("", window, cx);
            });
        });
        cx.run_until_parked();
        cx.simulate_input(text);
    }
    fn shown(&self, cx: &VisualTestContext, field: &str) -> Option<String> {
        self.form.read_with(cx, |v, _| v.model.shown(field))
    }
    fn blocked(&self, cx: &VisualTestContext) -> bool {
        self.form.read_with(cx, |v, _| v.model.blocked())
    }
    fn fill_valid(&self, cx: &mut VisualTestContext) {
        self.type_into(cx, "name", "Dev");
        self.type_into(cx, "endpoint", "https://minio.example.com");
        self.type_into(cx, "access_key", "AKIATEST");
        self.type_into(cx, "secret_key", "s3cret-value");
    }
}

#[gpui::test]
async fn typing_fills_the_model_and_no_error_shows_before_a_field_is_touched(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, vec![]);
    assert!(rig.blocked(cx), "an empty form cannot be saved");
    assert_eq!(rig.shown(cx, "name"), None, "untouched fields stay quiet");
    rig.type_into(cx, "name", "Dev");
    assert_eq!(rig.form.read_with(cx, |v, _| v.model.get("name").to_string()), "Dev");
}

#[gpui::test]
async fn leaving_an_empty_field_shows_its_error_and_typing_clears_it(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, vec![]);
    rig.type_into(cx, "name", "x");
    rig.type_into(cx, "endpoint", "");
    // Moving on to the next field blurs the endpoint: it is touched now.
    rig.type_into(cx, "access_key", "k");
    let error = rig.shown(cx, "endpoint").expect("the endpoint error shows after leaving it");
    assert!(!error.is_empty());
    assert_eq!(rig.shown(cx, "secret_key"), None, "a field never visited shows nothing");
    rig.type_into(cx, "endpoint", "https://minio.example.com");
    assert_eq!(rig.shown(cx, "endpoint"), None);
}

#[gpui::test]
async fn a_duplicate_name_is_reported_on_the_name_field(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, vec!["Dev".into()]);
    rig.type_into(cx, "name", "Dev");
    rig.type_into(cx, "region", "us-east-1");
    assert!(rig.shown(cx, "name").is_some());
}

#[gpui::test]
async fn save_is_disabled_while_invalid_and_submits_the_trimmed_input_when_valid(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, vec![]);
    click(cx, "form-save");
    assert!(rig.submitted.borrow().is_empty(), "a disabled Save does nothing");
    rig.fill_valid(cx);
    rig.type_into(cx, "name", "  Dev  ");
    assert!(!rig.blocked(cx));
    click(cx, "form-save");
    let sent = rig.submitted.borrow();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].name, "Dev");
    assert_eq!(sent[0].access_key, "AKIATEST");
}

#[gpui::test]
async fn an_http_endpoint_warns_but_does_not_block(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, vec![]);
    rig.fill_valid(cx);
    rig.type_into(cx, "endpoint", "http://localhost:9000");
    assert!(rig.form.read_with(cx, |v, _| v.model.endpoint_warning().is_some()));
    assert!(!rig.blocked(cx));
}

#[gpui::test]
async fn core_save_errors_show_under_their_field_and_block_save_until_edited(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, vec![]);
    rig.fill_valid(cx);
    rig.form.update(cx, |v, cx| v.apply_server_errors(vec![("name", "That name is taken.".into())], cx));
    assert_eq!(rig.shown(cx, "name").as_deref(), Some("That name is taken."));
    assert!(rig.blocked(cx));
    click(cx, "form-save");
    assert!(rig.submitted.borrow().is_empty());
    rig.type_into(cx, "name", "Other");
    assert!(!rig.blocked(cx));
}

#[gpui::test]
async fn cancel_emits_cancel(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, vec![]);
    let cancelled = Rc::new(std::cell::Cell::new(false));
    let flag = cancelled.clone();
    cx.update(|_, cx| cx.subscribe(&rig.form, move |_, event: &ProfileFormEvent, _| if matches!(event, ProfileFormEvent::Cancel) { flag.set(true) }).detach());
    click(cx, "form-cancel");
    assert!(cancelled.get());
}

#[gpui::test]
async fn import_from_the_aws_cli_fills_only_the_imported_fields(cx: &mut TestAppContext) {
    let (rig, cx) = setup(cx, vec![]);
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config");
    std::fs::write(&config, "[profile lab]\nregion = eu-west-9\nendpoint_url = https://lab.example:9000\n").unwrap();
    // The only test that sets this variable; core reads it when the import list is requested.
    unsafe { std::env::set_var("AWS_CONFIG_FILE", &config) };
    rig.type_into(cx, "name", "Mine");
    click(cx, "aws-import");
    wait_until(cx, |cx| rig.form.read_with(cx, |v, _| v.aws_names.is_some()));
    assert_eq!(rig.form.read_with(cx, |v, _| v.aws_names.clone()), Some(vec!["lab".to_string()]));
    click(cx, "aws-profile-0");
    wait_until(cx, |cx| rig.form.read_with(cx, |v, _| !v.aws_notice.is_empty()));
    cx.run_until_parked();
    unsafe { std::env::remove_var("AWS_CONFIG_FILE") };
    rig.form.read_with(cx, |v, cx| {
        assert_eq!(v.model.get("region"), "eu-west-9");
        assert_eq!(v.model.get("endpoint"), "https://lab.example:9000");
        // The input widgets follow the model.
        assert_eq!(v.inputs.iter().find(|(n, _)| *n == "endpoint").unwrap().1.read(cx).value().to_string(), "https://lab.example:9000");
        // What the profile does not hold is untouched: name stays, keys stay empty and quiet.
        assert_eq!(v.model.get("name"), "Mine");
        assert_eq!(v.model.get("access_key"), "");
        assert_eq!(v.model.shown("access_key"), None);
        assert_eq!(v.model.shown("secret_key"), None);
        assert_eq!(v.model.shown("multipart_threshold"), None);
    });
}
