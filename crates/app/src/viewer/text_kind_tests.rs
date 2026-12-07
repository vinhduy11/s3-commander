use super::*;

#[test]
fn file_kind_maps_extensions_to_the_editor_flavour_case_insensitively() {
    assert_eq!(file_kind("a.json"), FileKind::Json);
    assert_eq!(file_kind("A.JSON"), FileKind::Json);
    assert_eq!(file_kind("a.csv"), FileKind::Csv);
    assert_eq!(file_kind("a.tsv"), FileKind::Csv);
    for name in ["a.txt", "a.md", "a.log", "a.ini", "a.conf", "a.yaml", "a.yml", "a.xml", "Makefile", ".env", "noext"] {
        assert_eq!(file_kind(name), FileKind::Text, "{name}");
    }
}

#[test]
fn line_ending_of_is_crlf_only_when_every_line_break_is_crlf_otherwise_lf() {
    assert_eq!(line_ending_of("a\r\nb\r\n"), LineEnding::CrLf);
    assert_eq!(line_ending_of("a\nb\n"), LineEnding::Lf);
    assert_eq!(line_ending_of("a\r\nb\nc"), LineEnding::Lf);
    assert_eq!(line_ending_of("single line"), LineEnding::Lf);
    assert_eq!(line_ending_of(""), LineEnding::Lf);
}

#[test]
fn line_ending_text_is_the_characters_the_json_tools_take() {
    assert_eq!(LineEnding::Lf.as_str(), "\n");
    assert_eq!(LineEnding::CrLf.as_str(), "\r\n");
}

#[test]
fn copy_name_inserts_copy_before_the_extension() {
    assert_eq!(copy_name("a.txt"), "a (copy).txt");
    assert_eq!(copy_name("noext"), "noext (copy)");
    assert_eq!(copy_name(".env"), ".env (copy)");
    assert_eq!(copy_name("a.tar.gz"), "a.tar (copy).gz");
}

#[test]
fn the_size_cap_is_the_backends() {
    assert_eq!(MAX_VIEW_BYTES, s3_commander_core::text_doc::MAX_TEXT_BYTES);
}
