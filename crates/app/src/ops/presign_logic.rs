//! Pure helpers for the presigned URL dialogs: expiry choices and the text of a URL list (`presign_logic.ts`),
//! plus the few sentences the dialogs derive from the selection (`presign_dialogs.tsx`).

use s3_commander_core::presign::{PresignOutcome, PresignTarget};

/// SigV4 allows at most 7 days. Mirrors `MAX_EXPIRES_SECS` in `core::presign`, which enforces it.
pub const MAX_EXPIRY_SECS: u64 = 604_800;
pub const DEFAULT_EXPIRY_SECS: u64 = 3600;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExpiryPreset {
    pub label: &'static str,
    pub secs: u64,
}

pub const EXPIRY_PRESETS: [ExpiryPreset; 4] = [
    ExpiryPreset { label: "15 minutes", secs: 900 },
    ExpiryPreset { label: "1 hour", secs: 3600 },
    ExpiryPreset { label: "1 day", secs: 86_400 },
    ExpiryPreset { label: "7 days", secs: 604_800 },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExpiryUnit {
    Seconds,
    Minutes,
    Hours,
    Days,
}

pub const EXPIRY_UNITS: [ExpiryUnit; 4] = [ExpiryUnit::Seconds, ExpiryUnit::Minutes, ExpiryUnit::Hours, ExpiryUnit::Days];

impl ExpiryUnit {
    /// The name the unit list shows.
    pub fn label(self) -> &'static str {
        match self {
            ExpiryUnit::Seconds => "seconds",
            ExpiryUnit::Minutes => "minutes",
            ExpiryUnit::Hours => "hours",
            ExpiryUnit::Days => "days",
        }
    }

    pub fn secs(self) -> u64 {
        match self {
            ExpiryUnit::Seconds => 1,
            ExpiryUnit::Minutes => 60,
            ExpiryUnit::Hours => 3600,
            ExpiryUnit::Days => 86_400,
        }
    }
}

/// Seconds, or the message to show.
pub type ExpiryResult = Result<u64, String>;

pub fn parse_expiry(text: &str, unit: ExpiryUnit) -> ExpiryResult {
    let trimmed = text.trim();
    if trimmed.is_empty() || !trimmed.bytes().all(|byte| byte.is_ascii_digit()) || trimmed.bytes().all(|byte| byte == b'0') {
        return Err("Enter a whole number of at least 1.".into());
    }
    // a number too big for u64 is certainly more than 7 days
    match trimmed.parse::<u64>().ok().and_then(|value| value.checked_mul(unit.secs())) {
        Some(secs) if secs <= MAX_EXPIRY_SECS => Ok(secs),
        _ => Err("The longest expiry is 7 days.".into()),
    }
}

/// The expiry the form means: a preset (its seconds as text) or `"custom"` with the custom value and unit.
pub fn expiry_choice(custom_text: &str, unit: ExpiryUnit, choice: &str) -> ExpiryResult {
    if choice == "custom" {
        return parse_expiry(custom_text, unit);
    }
    // a preset's seconds as text; anything else is not a choice the form offers
    choice.parse().map_err(|_| "Enter a whole number of at least 1.".to_string())
}

/// One URL per line; items that failed have no URL and are skipped.
pub fn join_urls(items: &[PresignOutcome]) -> String {
    items.iter().filter_map(|item| item.url.as_deref()).collect::<Vec<_>>().join("\n")
}

pub fn plural(count: usize, word: &str) -> String {
    format!("{count} {word}{}", if count == 1 { "" } else { "s" })
}

/// A single file offers a download file name; several items or a folder do not.
pub fn is_single_file(items: &[PresignTarget]) -> bool {
    matches!(items, [only] if !only.is_dir)
}

pub fn options_title(single_file: bool) -> &'static str {
    if single_file { "Presigned URL" } else { "Presigned URLs" }
}

/// "Create a link to read ... without signing in, for a limited time."
pub fn options_intro(items: &[PresignTarget], has_folder: bool) -> String {
    let what = if is_single_file(items) {
        "this file".to_string()
    } else if has_folder {
        "the selected files and folders".to_string()
    } else {
        format!("{} files", items.len())
    };
    format!("Create a link to read {what} without signing in, for a limited time.")
}

/// The confirm button of a folder selection: a capped selection generates `cap` URLs, not `count`.
pub fn generate_label(count: usize, cap: usize, capped: bool) -> String {
    format!("Generate {}", plural(if capped { cap } else { count }, "URL"))
}

pub fn result_title(many: bool) -> &'static str {
    options_title(!many)
}

/// "Copied 2 URLs": the toast of Copy all (failed items have no URL and are not counted).
pub fn copy_all_message(items: &[PresignOutcome]) -> String {
    format!("Copied {}", plural(items.iter().filter(|item| item.url.is_some()).count(), "URL"))
}

#[cfg(test)]
#[path = "presign_logic_tests.rs"]
mod tests;
