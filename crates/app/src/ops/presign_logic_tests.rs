use super::*;

fn outcome(name: &str, url: Option<&str>) -> PresignOutcome {
    PresignOutcome { key: name.into(), name: name.into(), url: url.map(String::from), expires_at: url.map(|_| 1), error: url.is_none().then(|| "boom".into()) }
}

fn target(key: &str, is_dir: bool) -> PresignTarget {
    PresignTarget { key: key.into(), is_dir }
}

#[test]
fn parse_expiry_converts_a_value_and_a_unit_to_seconds() {
    assert_eq!(parse_expiry("90", ExpiryUnit::Minutes), Ok(5400));
    assert_eq!(parse_expiry("2", ExpiryUnit::Hours), Ok(7200));
    assert_eq!(parse_expiry("3", ExpiryUnit::Days), Ok(259_200));
    assert_eq!(parse_expiry(" 45 ", ExpiryUnit::Seconds), Ok(45));
}

#[test]
fn parse_expiry_accepts_the_bounds_one_second_and_exactly_7_days() {
    assert_eq!(parse_expiry("1", ExpiryUnit::Seconds), Ok(1));
    assert_eq!(parse_expiry("7", ExpiryUnit::Days), Ok(MAX_EXPIRY_SECS));
    assert_eq!(parse_expiry("604800", ExpiryUnit::Seconds), Ok(604_800));
}

#[test]
fn parse_expiry_rejects_zero_anything_over_7_days_and_non_integers_with_a_readable_message() {
    use ExpiryUnit::{Days, Hours, Seconds};
    for (text, unit) in [("0", Seconds), ("604801", Seconds), ("8", Days), ("169", Hours), ("1.5", Hours), ("-1", Hours), ("", Hours), ("abc", Days), ("1e3", Seconds), ("99999999999999999999999", Seconds)] {
        let error = parse_expiry(text, unit).expect_err(text);
        assert!(error.len() > 5, "{text} {unit:?}");
    }
    assert_eq!(parse_expiry("0", Seconds), Err("Enter a whole number of at least 1.".to_string()));
    assert_eq!(parse_expiry("8", Days), Err("The longest expiry is 7 days.".to_string()));
    assert_eq!(parse_expiry("99999999999999999999999", Seconds), Err("The longest expiry is 7 days.".to_string()));
}

#[test]
fn the_presets_are_15_minutes_1_hour_1_day_and_7_days_defaulting_to_1_hour() {
    let presets: Vec<(&str, u64)> = EXPIRY_PRESETS.iter().map(|preset| (preset.label, preset.secs)).collect();
    assert_eq!(presets, vec![("15 minutes", 900), ("1 hour", 3600), ("1 day", 86_400), ("7 days", 604_800)]);
    assert_eq!(DEFAULT_EXPIRY_SECS, 3600);
}

#[test]
fn the_longest_expiry_is_the_one_the_backend_enforces() {
    assert_eq!(MAX_EXPIRY_SECS, s3_commander_core::presign::MAX_EXPIRES_SECS);
}

#[test]
fn the_units_have_a_label_and_a_length() {
    let units: Vec<(&str, u64)> = EXPIRY_UNITS.iter().map(|unit| (unit.label(), unit.secs())).collect();
    assert_eq!(units, vec![("seconds", 1), ("minutes", 60), ("hours", 3600), ("days", 86_400)]);
}

#[test]
fn expiry_choice_picks_a_preset_or_the_custom_entry() {
    assert_eq!(expiry_choice("86400", ExpiryUnit::Seconds, "custom"), Ok(86_400));
    assert_eq!(expiry_choice("", ExpiryUnit::Hours, "900"), Ok(900));
    assert_eq!(expiry_choice("2", ExpiryUnit::Hours, "custom"), Ok(7200));
    assert!(expiry_choice("0", ExpiryUnit::Hours, "custom").is_err());
    assert!(expiry_choice("", ExpiryUnit::Hours, "not a number").is_err());
}

#[test]
fn join_urls_is_one_url_per_line_skipping_failed_items() {
    let items = [outcome("a", Some("https://x/a")), outcome("b", None), outcome("c", Some("https://x/c"))];
    assert_eq!(join_urls(&items), "https://x/a\nhttps://x/c");
}

#[test]
fn plural_adds_an_s_except_for_one() {
    assert_eq!(plural(1, "object"), "1 object");
    assert_eq!(plural(0, "object"), "0 objects");
    assert_eq!(plural(42, "URL"), "42 URLs");
}

#[test]
fn a_single_file_offers_a_download_name_but_not_a_folder_or_several_items() {
    assert!(is_single_file(&[target("in/a.txt", false)]));
    assert!(!is_single_file(&[target("in/d/", true)]));
    assert!(!is_single_file(&[target("in/a.txt", false), target("in/b.txt", false)]));
    assert!(!is_single_file(&[]));
}

#[test]
fn the_dialog_titles_and_intro_follow_the_selection() {
    assert_eq!(options_title(true), "Presigned URL");
    assert_eq!(options_title(false), "Presigned URLs");
    let one = [target("a", false)];
    let two = [target("a", false), target("b", false)];
    let folder = [target("d/", true)];
    assert_eq!(options_intro(&one, false), "Create a link to read this file without signing in, for a limited time.");
    assert_eq!(options_intro(&two, false), "Create a link to read 2 files without signing in, for a limited time.");
    assert_eq!(options_intro(&folder, true), "Create a link to read the selected files and folders without signing in, for a limited time.");
    assert_eq!(result_title(true), "Presigned URLs");
    assert_eq!(result_title(false), "Presigned URL");
}

#[test]
fn the_confirm_button_counts_what_will_be_generated() {
    assert_eq!(generate_label(42, 1000, false), "Generate 42 URLs");
    assert_eq!(generate_label(1, 1000, false), "Generate 1 URL");
    assert_eq!(generate_label(5000, 1000, true), "Generate 1000 URLs");
}

#[test]
fn copy_all_says_how_many_urls_were_copied_not_counting_failed_items() {
    let items = [outcome("a", Some("https://x/a")), outcome("b", None), outcome("c", Some("https://x/c"))];
    assert_eq!(copy_all_message(&items), "Copied 2 URLs");
    assert_eq!(copy_all_message(&items[..1]), "Copied 1 URL");
}
