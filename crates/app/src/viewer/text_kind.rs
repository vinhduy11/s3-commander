//! Small pure helpers about a file's name and text that the viewer needs (`text_kind.ts`).

use crate::browse::navigation::split_name;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Text,
    Json,
    Csv,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineEnding {
    Lf,
    CrLf,
}

impl LineEnding {
    pub fn as_str(self) -> &'static str {
        match self {
            LineEnding::Lf => "\n",
            LineEnding::CrLf => "\r\n",
        }
    }
}

/// Largest file the viewer opens (the backend enforces the same cap).
pub const MAX_VIEW_BYTES: u64 = 5 * 1024 * 1024;

/// The editor flavour for a name: JSON and CSV/TSV get extra tools, everything else is plain text.
pub fn file_kind(name: &str) -> FileKind {
    match split_name(name).1.to_lowercase().as_str() {
        "json" => FileKind::Json,
        "csv" | "tsv" => FileKind::Csv,
        _ => FileKind::Text,
    }
}

/// CRLF only when every line break in the text is CRLF; otherwise LF (a mixed file keeps its CR as text).
pub fn line_ending_of(text: &str) -> LineEnding {
    let crlf = text.matches("\r\n").count();
    let lf = text.matches('\n').count();
    if crlf > 0 && crlf == lf { LineEnding::CrLf } else { LineEnding::Lf }
}

/// "a.txt" becomes "a (copy).txt".
pub fn copy_name(name: &str) -> String {
    match split_name(name) {
        (base, ext) if ext.is_empty() => format!("{base} (copy)"),
        (base, ext) => format!("{base} (copy).{ext}"),
    }
}

#[cfg(test)]
#[path = "text_kind_tests.rs"]
mod tests;
