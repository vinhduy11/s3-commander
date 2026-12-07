//! Text rules of the viewer view that need no GPUI: keeping a CRLF file CRLF while the editor types bare
//! line feeds, and the status line.

use std::borrow::Cow;

use super::text_kind::LineEnding;
use crate::browse::navigation::format_size;

/// The editor inserts `\n` when Enter is pressed. A file whose breaks are all CRLF (`line_ending_of`) must stay
/// that way, so a `\n` without a `\r` before it is a typed one and becomes CRLF. Untouched text is returned as is.
pub fn normalize_typed(text: &str, eol: LineEnding) -> Cow<'_, str> {
    if eol != LineEnding::CrLf {
        return Cow::Borrowed(text);
    }
    let bytes = text.as_bytes();
    let lone = |at: usize| bytes[at] == b'\n' && (at == 0 || bytes[at - 1] != b'\r');
    if !(0..bytes.len()).any(lone) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len() + 16);
    let mut last = 0;
    for at in (0..bytes.len()).filter(|&at| lone(at)) {
        out.push_str(&text[last..at]);
        out.push_str("\r\n");
        last = at + 1;
    }
    out.push_str(&text[last..]);
    Cow::Owned(out)
}

/// "UTF-8 · BOM · CRLF · 1.2 KB" (`info` in viewer_modal.tsx); the size is the UTF-8 size of the text.
pub fn info_line(bom: bool, eol: LineEnding, text_bytes: usize) -> String {
    let mut parts = vec!["UTF-8".to_string()];
    if bom {
        parts.push("BOM".into());
    }
    parts.push(if eol == LineEnding::CrLf { "CRLF" } else { "LF" }.into());
    parts.push(format_size(text_bytes as u64));
    parts.join(" \u{b7} ")
}

#[cfg(test)]
#[path = "viewer_text_tests.rs"]
mod tests;
