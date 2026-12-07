//! State and rules of the profile form without any UI type, ported from the former React frontend.
//! Validation is core's `validate_profile_input` (the same table `validation_cases.json` that the
//! old TypeScript mirror was checked against), so the live feedback and the save agree.

use std::collections::{BTreeMap, BTreeSet};

use s3_commander_core::aws_config::AwsProfileSettings;
use s3_commander_core::profile_rules::{http_warning, validate_profile_input};
use s3_commander_core::vault::ProfileInput;

pub const TRANSFER_KEYS: [&str; 4] = ["multipart_threshold", "multipart_chunksize", "max_concurrent_requests", "addressing_style"];

pub type FieldErrors = BTreeMap<&'static str, String>;

pub struct ProfileFormModel {
    values: ProfileInput,
    others: Vec<String>,
    is_new: bool,
    touched: BTreeSet<&'static str>,
    server: FieldErrors,
    transfer_open: bool,
}

fn has_transfer(input: &ProfileInput) -> bool {
    TRANSFER_KEYS.iter().any(|key| !field(input, key).is_empty())
}

fn field<'a>(input: &'a ProfileInput, name: &str) -> &'a str {
    match name {
        "name" => &input.name,
        "region" => &input.region,
        "endpoint" => &input.endpoint,
        "access_key" => &input.access_key,
        "secret_key" => &input.secret_key,
        "multipart_threshold" => &input.transfer.multipart_threshold,
        "multipart_chunksize" => &input.transfer.multipart_chunksize,
        "max_concurrent_requests" => &input.transfer.max_concurrent_requests,
        "addressing_style" => &input.transfer.addressing_style,
        _ => "",
    }
}

fn set_field(input: &mut ProfileInput, name: &str, value: &str) {
    let value = value.to_string();
    match name {
        "name" => input.name = value,
        "region" => input.region = value,
        "endpoint" => input.endpoint = value,
        "access_key" => input.access_key = value,
        "secret_key" => input.secret_key = value,
        "multipart_threshold" => input.transfer.multipart_threshold = value,
        "multipart_chunksize" => input.transfer.multipart_chunksize = value,
        "max_concurrent_requests" => input.transfer.max_concurrent_requests = value,
        "addressing_style" => input.transfer.addressing_style = value,
        _ => {}
    }
}

impl ProfileFormModel {
    /// `others` are the names of the other profiles (without the one being edited).
    pub fn new(initial: ProfileInput, others: Vec<String>) -> Self {
        Self {
            is_new: initial.id.is_empty(),
            transfer_open: has_transfer(&initial),
            values: initial,
            others,
            touched: BTreeSet::new(),
            server: FieldErrors::new(),
        }
    }

    pub fn is_new(&self) -> bool {
        self.is_new
    }

    pub fn get(&self, name: &str) -> &str {
        field(&self.values, name)
    }

    /// An edit: stores the value, marks the field touched, clears that field's server error.
    pub fn change(&mut self, name: &'static str, value: &str) {
        set_field(&mut self.values, name, value);
        self.touched.insert(name);
        self.server.remove(name);
    }

    pub fn touch(&mut self, name: &'static str) {
        self.touched.insert(name);
    }

    /// Live errors, at most one per field.
    pub fn errors(&self) -> FieldErrors {
        let others: Vec<&str> = self.others.iter().map(String::as_str).collect();
        match validate_profile_input(&self.values, &others, self.is_new) {
            Ok(_) => FieldErrors::new(),
            Err(found) => found.into_iter().map(|error| (error.field, error.message)).collect(),
        }
    }

    /// The message to show under a field: core's save error first, then the live error once touched.
    pub fn shown(&self, name: &str) -> Option<String> {
        if let Some(message) = self.server.get(name) {
            return Some(message.clone());
        }
        let touched = self.touched.iter().any(|touched| *touched == name);
        if !touched {
            return None;
        }
        self.errors().into_iter().find(|(key, _)| *key == name).map(|(_, message)| message)
    }

    /// The http warning under the endpoint, only while the endpoint shows no error.
    pub fn endpoint_warning(&self) -> Option<&'static str> {
        if self.shown("endpoint").is_some() {
            return None;
        }
        http_warning(&self.values.endpoint)
    }

    /// Save is disabled while this is true.
    pub fn blocked(&self) -> bool {
        !self.server.is_empty() || !self.errors().is_empty()
    }

    /// The trimmed input for `AppState::profile_save`; `None` while blocked.
    pub fn submit(&self) -> Option<ProfileInput> {
        if !self.server.is_empty() {
            return None;
        }
        let others: Vec<&str> = self.others.iter().map(String::as_str).collect();
        validate_profile_input(&self.values, &others, self.is_new).ok()
    }

    /// Per-field errors core returned for the last save; opens Transfer settings when one is in it.
    pub fn apply_server_errors(&mut self, fields: Vec<(&'static str, String)>) {
        if fields.iter().any(|(key, _)| TRANSFER_KEYS.contains(key)) {
            self.transfer_open = true;
        }
        self.server = fields.into_iter().collect();
    }

    pub fn transfer_open(&self) -> bool {
        self.transfer_open
    }

    pub fn toggle_transfer(&mut self) {
        self.transfer_open = !self.transfer_open;
    }

    /// Fills region, endpoint and transfer settings (never keys) from an AWS CLI profile.
    pub fn import(&mut self, found: &AwsProfileSettings) -> Vec<&'static str> {
        let pairs: [(&'static str, &Option<String>); 6] = [
            ("endpoint", &found.endpoint_url),
            ("region", &found.region),
            ("multipart_threshold", &found.multipart_threshold),
            ("multipart_chunksize", &found.multipart_chunksize),
            ("max_concurrent_requests", &found.max_concurrent_requests),
            ("addressing_style", &found.addressing_style),
        ];
        let mut changed = Vec::new();
        for (name, value) in pairs {
            let Some(value) = value.as_deref().map(str::trim).filter(|value| !value.is_empty()) else { continue };
            if field(&self.values, name) == value {
                continue;
            }
            set_field(&mut self.values, name, value);
            self.touched.insert(name);
            changed.push(name);
        }
        self.server.clear();
        if has_transfer(&self.values) {
            self.transfer_open = true;
        }
        changed
    }

    pub fn secret_label(&self) -> &'static str {
        if self.is_new { "Secret key" } else { "Secret key (blank keeps current)" }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use s3_commander_core::transfer_settings::TransferFields;

    fn blank() -> ProfileInput {
        ProfileInput {
            id: String::new(),
            name: String::new(),
            endpoint: String::new(),
            access_key: String::new(),
            secret_key: String::new(),
            region: "us-east-1".into(),
            transfer: TransferFields::default(),
        }
    }

    fn valid() -> ProfileInput {
        ProfileInput {
            name: "Dev".into(),
            endpoint: "http://localhost:9000".into(),
            access_key: "test-access".into(),
            secret_key: "test-secret-value".into(),
            ..blank()
        }
    }

    #[test]
    fn an_empty_new_form_is_blocked_but_shows_no_error_until_touched() {
        let mut form = ProfileFormModel::new(blank(), vec![]);
        assert!(form.blocked());
        assert_eq!(form.shown("name"), None);
        form.touch("name");
        assert_eq!(form.shown("name").as_deref(), Some("Name is required."));
        assert_eq!(form.shown("endpoint"), None);
    }

    #[test]
    fn a_valid_form_can_be_submitted_trimmed() {
        let mut form = ProfileFormModel::new(valid(), vec![]);
        form.change("name", "  Prod  ");
        assert!(!form.blocked());
        assert_eq!(form.submit().unwrap().name, "Prod");
    }

    #[test]
    fn a_blocked_form_submits_nothing() {
        assert!(ProfileFormModel::new(blank(), vec![]).submit().is_none());
    }

    #[test]
    fn a_duplicate_name_is_refused_case_insensitively() {
        let mut form = ProfileFormModel::new(valid(), vec!["dev".into()]);
        form.touch("name");
        assert_eq!(form.shown("name").as_deref(), Some("A profile with this name already exists."));
    }

    #[test]
    fn the_secret_is_required_only_for_a_new_profile() {
        let mut edit = valid();
        edit.id = "p1".into();
        edit.secret_key = String::new();
        let form = ProfileFormModel::new(edit, vec![]);
        assert!(!form.blocked());
        assert_eq!(form.secret_label(), "Secret key (blank keeps current)");
        assert_eq!(ProfileFormModel::new(blank(), vec![]).secret_label(), "Secret key");
    }

    #[test]
    fn the_http_warning_shows_for_http_and_hides_behind_an_error() {
        let mut form = ProfileFormModel::new(valid(), vec![]);
        assert!(form.endpoint_warning().unwrap().contains("unencrypted"));
        form.change("endpoint", "https://minio.example.com");
        assert!(form.endpoint_warning().is_none());
        form.change("endpoint", "http://a b");
        assert!(form.endpoint_warning().is_none());
    }

    #[test]
    fn server_errors_win_block_and_clear_when_the_field_changes() {
        let mut form = ProfileFormModel::new(valid(), vec![]);
        form.apply_server_errors(vec![("endpoint", "Endpoint refused.".into())]);
        assert_eq!(form.shown("endpoint").as_deref(), Some("Endpoint refused."));
        assert!(form.blocked());
        form.change("name", "Other");
        assert!(form.blocked(), "another field's edit keeps it");
        form.change("endpoint", "http://localhost:9001");
        assert_eq!(form.shown("endpoint"), None);
        assert!(!form.blocked());
    }

    #[test]
    fn transfer_settings_open_when_filled_or_when_core_flags_them() {
        let mut filled = valid();
        filled.transfer.max_concurrent_requests = "4".into();
        assert!(ProfileFormModel::new(filled, vec![]).transfer_open());
        let mut form = ProfileFormModel::new(valid(), vec![]);
        assert!(!form.transfer_open());
        form.apply_server_errors(vec![("multipart_chunksize", "too small".into())]);
        assert!(form.transfer_open());
        form.toggle_transfer();
        assert!(!form.transfer_open());
    }

    #[test]
    fn a_transfer_error_blocks_the_form() {
        let mut form = ProfileFormModel::new(valid(), vec![]);
        form.change("max_concurrent_requests", "999");
        assert!(form.blocked());
        assert!(form.shown("max_concurrent_requests").is_some());
    }

    #[test]
    fn import_fills_only_what_the_aws_profile_has_and_opens_transfer() {
        let mut form = ProfileFormModel::new(blank(), vec![]);
        form.change("name", "Keep");
        form.import(&AwsProfileSettings {
            region: Some(" eu-west-1 ".into()),
            endpoint_url: Some("https://minio.example.com".into()),
            multipart_chunksize: Some("16MB".into()),
            max_concurrent_requests: Some("  ".into()),
            ..Default::default()
        });
        assert_eq!(form.get("region"), "eu-west-1");
        assert_eq!(form.get("endpoint"), "https://minio.example.com");
        assert_eq!(form.get("multipart_chunksize"), "16MB");
        assert_eq!(form.get("max_concurrent_requests"), "");
        assert_eq!(form.get("name"), "Keep");
        assert!(form.transfer_open());
        assert_eq!(form.get("secret_key"), "");
    }

    #[test]
    fn import_touches_and_reports_only_the_fields_it_changed() {
        let mut input = valid();
        input.region = "eu-west-1".into();
        let mut form = ProfileFormModel::new(input, vec![]);
        let changed = form.import(&AwsProfileSettings {
            region: Some("eu-west-1".into()),
            endpoint_url: Some("https://minio.example.com".into()),
            ..Default::default()
        });
        assert_eq!(changed, vec!["endpoint"]);
        // region equals the current value: untouched, so an (imagined) error there would stay hidden
        let mut blank_form = ProfileFormModel::new(blank(), vec![]);
        blank_form.import(&AwsProfileSettings { endpoint_url: Some("https://a.example.com".into()), ..Default::default() });
        assert_eq!(blank_form.shown("name"), None);
        assert_eq!(blank_form.shown("access_key"), None);
        assert_eq!(blank_form.shown("region"), None);
    }

    #[test]
    fn import_clears_old_server_errors() {
        let mut form = ProfileFormModel::new(valid(), vec![]);
        form.apply_server_errors(vec![("endpoint", "x".into())]);
        form.import(&AwsProfileSettings { endpoint_url: Some("https://a.example.com".into()), ..Default::default() });
        assert!(!form.blocked());
    }

    #[test]
    fn errors_never_contain_the_secret() {
        let mut input = valid();
        input.secret_key = "s3cr3t\nvalue".into();
        let form = ProfileFormModel::new(input, vec![]);
        assert!(!format!("{:?}", form.errors()).contains("s3cr3t"));
    }

    #[derive(serde::Deserialize)]
    struct Table {
        cases: Vec<Case>,
    }
    #[derive(serde::Deserialize)]
    struct Case {
        label: String,
        #[serde(rename = "isNew")]
        is_new: bool,
        others: Vec<String>,
        input: Raw,
        errors: Vec<String>,
    }
    #[derive(serde::Deserialize)]
    struct Raw {
        name: String,
        endpoint: String,
        access_key: String,
        secret_key: String,
        region: String,
        #[serde(flatten)]
        transfer: TransferFields,
    }

    /// The form's live validation gives the same fields as the shared table every other layer uses.
    #[test]
    fn the_form_agrees_with_the_shared_validation_table() {
        let table: Table = serde_json::from_str(include_str!("../../core/tests/data/validation_cases.json")).unwrap();
        for case in table.cases {
            let id = if case.is_new { "" } else { "existing" };
            let input = ProfileInput {
                id: id.into(),
                name: case.input.name,
                endpoint: case.input.endpoint,
                access_key: case.input.access_key,
                secret_key: case.input.secret_key,
                region: case.input.region,
                transfer: case.input.transfer,
            };
            let form = ProfileFormModel::new(input, case.others);
            let got: BTreeSet<String> = form.errors().keys().map(|key| key.to_string()).collect();
            let want: BTreeSet<String> = case.errors.into_iter().collect();
            assert_eq!(got, want, "case: {}", case.label);
            assert_eq!(form.blocked(), !want.is_empty(), "case: {}", case.label);
        }
    }
}
