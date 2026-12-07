use super::*;

#[test]
fn a_typed_line_feed_in_a_crlf_file_becomes_crlf() {
    assert_eq!(normalize_typed("a\r\nb\nc\n", LineEnding::CrLf), "a\r\nb\r\nc\r\n");
    assert_eq!(normalize_typed("\nx", LineEnding::CrLf), "\r\nx");
}

#[test]
fn untouched_text_is_not_copied_or_changed() {
    assert!(matches!(normalize_typed("a\r\nb\r\n", LineEnding::CrLf), Cow::Borrowed(_)));
    assert!(matches!(normalize_typed("a\nb\r", LineEnding::Lf), Cow::Borrowed(_)));
    assert_eq!(normalize_typed("a\nb\r\nc", LineEnding::Lf), "a\nb\r\nc", "an LF file keeps its text, mixed or not");
}

#[test]
fn the_info_line_lists_encoding_bom_line_ending_and_size() {
    assert_eq!(info_line(true, LineEnding::CrLf, 2048), "UTF-8 \u{b7} BOM \u{b7} CRLF \u{b7} 2.0 KB");
    assert_eq!(info_line(false, LineEnding::Lf, 10), "UTF-8 \u{b7} LF \u{b7} 10 B");
}
