use super::*;

use Delimiter::{Comma, Pipe, Semicolon, Tab};

fn rt(text: &str) -> String {
    serialize_csv(&parse_csv(text, Comma))
}

fn rows(text: &str, delimiter: Delimiter) -> Vec<Vec<String>> {
    parse_csv(text, delimiter).rows
}

fn grid(rows: &[&[&str]]) -> Vec<Vec<String>> {
    rows.iter().map(|row| row.iter().map(|cell| cell.to_string()).collect()).collect()
}

#[test]
fn parse_splits_rows_and_fields() {
    assert_eq!(rows("a,b\n1,2\n", Comma), grid(&[&["a", "b"], &["1", "2"]]));
}

#[test]
fn parse_unquotes_with_doubled_quotes_embedded_delimiters_and_embedded_newlines() {
    assert_eq!(rows("\"a \"\"b\"\"\",\"x,y\",\"line1\nline2\"\n", Comma), grid(&[&["a \"b\"", "x,y", "line1\nline2"]]));
}

#[test]
fn parse_handles_every_delimiter() {
    assert_eq!(rows("a;b;c", Semicolon), grid(&[&["a", "b", "c"]]));
    assert_eq!(rows("a\tb", Tab), grid(&[&["a", "b"]]));
    assert_eq!(rows("a|b|", Pipe), grid(&[&["a", "b", ""]]));
}

#[test]
fn parse_keeps_ragged_rows_and_records_each_rows_line_ending() {
    let model = parse_csv("a,b,c\r\n1\n2,3\r\n", Comma);
    assert_eq!(model.rows, grid(&[&["a", "b", "c"], &["1"], &["2", "3"]]));
    assert_eq!(model.eols, vec!["\r\n", "\n", "\r\n"]);
    assert_eq!(column_count(&model), 3);
}

#[test]
fn parse_does_not_add_a_row_for_the_final_newline_and_an_empty_file_has_no_rows() {
    assert_eq!(rows("a\n", Comma), grid(&[&["a"]]));
    assert_eq!(parse_csv("a", Comma).eols, vec![""]);
    assert!(rows("", Comma).is_empty());
    assert_eq!(rows("a\n\n", Comma), grid(&[&["a"], &[""]]));
}

#[test]
fn parse_tolerates_a_stray_quote_and_an_unterminated_quoted_field() {
    assert_eq!(rows("a\"b,c", Comma), grid(&[&["a\"b", "c"]]));
    assert_eq!(rows("\"abc", Comma), grid(&[&["abc"]]));
    assert_eq!(rows("\"ab\"cd,e", Comma), grid(&[&["abcd", "e"]]));
}

#[test]
fn serialize_round_trip_is_byte_identical() {
    let samples = [
        "a,b\n1,2\n",
        "a,b\r\n1,2\r\n",
        "a,b\r\n1,2\n3,4\r\n", // mixed line endings
        "a,b\n1,2",            // no trailing newline
        "\"a\",\"b\"\n\"1\",\"2\"\n", // needless quotes kept
        "\"a \"\"q\"\"\",\"x,y\",\"l1\nl2\"\n",
        ",,\n,,\n",
        "a,b,\n",
        "a\"b,c\n",
        "\"abc",
        "",
        "\n\n",
        "a,b\n1\n1,2,3,4\n", // ragged
        "\u{feff}a,b\n",      // a BOM character that reached the text stays a cell character
        "héllo,世界\n",
    ];
    for sample in samples {
        assert_eq!(rt(sample), sample, "{sample:?}");
    }
}

#[test]
fn serialize_round_trip_is_byte_identical_for_other_delimiters() {
    let semicolon = "a;b\r\n\"x;y\";2\r\n";
    assert_eq!(serialize_csv(&parse_csv(semicolon, Semicolon)), semicolon);
    let tab = "a\tb\n1\t2\n";
    assert_eq!(serialize_csv(&parse_csv(tab, Tab)), tab);
}

#[test]
fn editing_changes_only_the_edited_cell_and_leaves_the_rest_of_the_text_as_it_was() {
    let model = parse_csv("\"a\",\"b\"\r\n1,2\r\n", Comma);
    assert_eq!(serialize_csv(&set_cell(&model, 1, 1, "9")), "\"a\",\"b\"\r\n1,9\r\n");
}

#[test]
fn editing_quotes_a_new_value_only_when_it_needs_it() {
    let model = parse_csv("a,b\n", Comma);
    assert_eq!(serialize_csv(&set_cell(&model, 0, 0, "x,y")), "\"x,y\",b\n");
    assert_eq!(serialize_csv(&set_cell(&model, 0, 0, "say \"hi\"")), "\"say \"\"hi\"\"\",b\n");
    assert_eq!(serialize_csv(&set_cell(&model, 0, 0, "l1\nl2")), "\"l1\nl2\",b\n");
    assert_eq!(serialize_csv(&set_cell(&model, 0, 0, "plain")), "plain,b\n");
    assert_eq!(serialize_csv(&set_cell(&parse_csv("a;b\n", Semicolon), 0, 0, "x;y")), "\"x;y\";b\n");
}

#[test]
fn setting_a_value_back_is_written_with_the_plain_rule_not_the_old_quoting() {
    let model = parse_csv("\"a\",b\n", Comma);
    assert_eq!(serialize_csv(&set_cell(&set_cell(&model, 0, 0, "z"), 0, 0, "a")), "a,b\n");
}

#[test]
fn setting_the_same_value_changes_nothing_not_even_the_quoting() {
    let model = parse_csv("\"a\",b\n", Comma);
    assert_eq!(set_cell(&model, 0, 0, "a"), model);
}

#[test]
fn editing_pads_a_short_row_when_a_cell_beyond_its_end_is_set() {
    let model = parse_csv("a,b,c\n1\n", Comma);
    assert_eq!(serialize_csv(&set_cell(&model, 1, 2, "x")), "a,b,c\n1,,x\n");
}

#[test]
fn rows_are_inserted_and_deleted_keeping_the_trailing_newline_state() {
    let with_newline = parse_csv("a,b\r\n1,2\r\n", Comma);
    assert_eq!(serialize_csv(&insert_row(&with_newline, 2)), "a,b\r\n1,2\r\n,\r\n");
    assert_eq!(serialize_csv(&insert_row(&with_newline, 1)), "a,b\r\n,\r\n1,2\r\n");
    assert_eq!(serialize_csv(&delete_row(&with_newline, 1)), "a,b\r\n");
    let without = parse_csv("a,b\n1,2", Comma);
    assert_eq!(serialize_csv(&insert_row(&without, 2)), "a,b\n1,2\n,");
    assert_eq!(serialize_csv(&delete_row(&without, 1)), "a,b");
}

#[test]
fn columns_are_inserted_and_deleted() {
    let model = parse_csv("a,b\n1,2\n", Comma);
    assert_eq!(serialize_csv(&insert_column(&model, 1)), "a,,b\n1,,2\n");
    assert_eq!(serialize_csv(&insert_column(&model, 2)), "a,b,\n1,2,\n");
    assert_eq!(serialize_csv(&delete_column(&model, 0)), "b\n2\n");
}

#[test]
fn detect_delimiter_picks_the_delimiter_that_gives_consistent_columns() {
    assert_eq!(detect_delimiter("a,b,c\n1,2,3\n", ""), Comma);
    assert_eq!(detect_delimiter("a;b;c\n1;2;3\n", ""), Semicolon);
    assert_eq!(detect_delimiter("a\tb\tc\n1\t2\t3\n", ""), Tab);
    assert_eq!(detect_delimiter("a|b|c\n1|2|3\n", ""), Pipe);
}

#[test]
fn detect_delimiter_ignores_delimiters_inside_quotes_and_decimals_with_a_comma_in_a_semicolon_file() {
    assert_eq!(detect_delimiter("\"a,b\";c\n\"1,5\";2\n", ""), Semicolon);
    assert_eq!(detect_delimiter("x;y\n1,5;2\n3,5;4\n", ""), Semicolon);
}

#[test]
fn detect_delimiter_falls_back_to_a_comma_or_to_a_tab_for_tsv_when_nothing_is_delimited() {
    assert_eq!(detect_delimiter("just one column\nnext\n", ""), Comma);
    assert_eq!(detect_delimiter("just one column\n", "data.tsv"), Tab);
    assert_eq!(detect_delimiter("", ""), Comma);
}

#[test]
fn delimiter_characters() {
    assert_eq!(DELIMITERS.map(Delimiter::as_char), [',', ';', '\t', '|']);
}

#[test]
fn detect_delimiter_looks_only_at_the_first_64k_characters_and_drops_the_cut_row() {
    // 70 000 rows of "a;b": the sample is cut mid-row, which must not skew the choice or panic on a multi-byte char.
    let text = "é;b\n".repeat(70_000);
    assert_eq!(detect_delimiter(&text, ""), Semicolon);
}

// ---- edits are total: a stale index never panics

#[test]
fn set_cell_on_a_row_that_does_not_exist_changes_nothing() {
    let two_rows = parse_csv("a,b\n1,2\n", Comma);
    assert_eq!(set_cell(&two_rows, 5, 0, "x"), two_rows);
    let empty = parse_csv("", Comma);
    assert_eq!(set_cell(&empty, 0, 0, "x"), empty);
    assert_eq!(serialize_csv(&set_cell(&two_rows, 0, 9, "x")), "a,b,,,,,,,,x\n1,2\n", "a column past the end pads that row only");
}

#[test]
fn insert_row_past_the_end_appends_and_works_on_an_empty_model() {
    let two_rows = parse_csv("a,b\n1,2\n", Comma);
    assert_eq!(serialize_csv(&insert_row(&two_rows, 9)), "a,b\n1,2\n,\n");
    let empty = parse_csv("", Comma);
    assert_eq!(serialize_csv(&insert_row(&empty, 0)), "");
    assert_eq!(insert_row(&empty, 7).rows, vec![vec![String::new()]]);
}

#[test]
fn delete_row_that_does_not_exist_changes_nothing() {
    let two_rows = parse_csv("a,b\n1,2\n", Comma);
    assert_eq!(delete_row(&two_rows, 9), two_rows);
    assert_eq!(delete_row(&two_rows, 2), two_rows);
    let empty = parse_csv("", Comma);
    assert_eq!(delete_row(&empty, 0), empty);
}

#[test]
fn column_edits_out_of_range_are_total_on_ragged_and_empty_models() {
    let ragged = parse_csv("a,b,c\n1\n2,3\n", Comma);
    assert_eq!(serialize_csv(&insert_column(&ragged, 99)), "a,b,c,\n1,,,\n2,3,,\n");
    assert_eq!(delete_column(&ragged, 99), ragged);
    assert_eq!(serialize_csv(&delete_column(&ragged, 2)), "a,b\n1\n2,3\n");
    let empty = parse_csv("", Comma);
    assert_eq!(insert_column(&empty, 4), empty);
    assert_eq!(delete_column(&empty, 0), empty);
    let one_empty_line = parse_csv("\n", Comma);
    assert_eq!(serialize_csv(&delete_column(&one_empty_line, 3)), "\n");
}
