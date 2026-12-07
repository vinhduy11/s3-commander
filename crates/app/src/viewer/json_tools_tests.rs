use super::*;
use LineEnding::{CrLf, Lf};

fn failure(text: &str) -> JsonError {
    validate_json(text).expect_err(text)
}

#[test]
fn validate_accepts_every_json_value_kind_and_surrounding_whitespace() {
    for ok in ["{\"a\":[1,2.5e3,-0.1,true,false,null,\"x\\n\\u00e9\"]}", "[]", "{}", "1", "\"s\"", "null", " \n{ }\n "] {
        assert_eq!(validate_json(ok), Ok(()), "{ok}");
    }
}

#[test]
fn validate_reports_the_line_and_column_of_the_offending_token() {
    let err = failure("{\"a\":1,}");
    assert_eq!((err.line, err.column, err.offset), (1, 8, 7));
    let err = failure("{\n  \"a\": 1,\n  \"b\": }");
    assert_eq!((err.line, err.column), (3, 8));
    let err = failure("[1, 2");
    assert_eq!((err.line, err.column, err.message.as_str()), (1, 6, "Unexpected end of input"));
    let err = failure("{\"a\":1} x");
    assert_eq!((err.line, err.column), (1, 9));
    assert_eq!(failure("").message, "Unexpected end of input");
}

#[test]
fn validate_rejects_what_a_real_json_parser_rejects() {
    for bad in ["{'a':1}", "{\"a\":01}", "[1,,2]", "{\"a\" 1}", "\"\u{1}\"", "\"\\x\"", "tru", "{a:1}", "[1 2]", "{\"a\":1 \"b\":2}", "-", "1.", "\"abc"] {
        assert!(validate_json(bad).is_err(), "{bad}");
        assert!(serde_json::from_str::<serde_json::Value>(bad).is_err(), "{bad}");
    }
}

#[test]
fn validate_agrees_with_a_real_json_parser_on_valid_documents() {
    for good in ["{\"a\":{\"b\":[{}]}}", "0", "-0.5E+2", "\"\\ud83d\\ude00\""] {
        assert!(validate_json(good).is_ok(), "{good}");
        assert!(serde_json::from_str::<serde_json::Value>(good).is_ok(), "{good}");
    }
}

#[test]
fn validate_says_what_was_unexpected() {
    assert_eq!(failure("{\"a\":}").message, "Unexpected '}'");
    assert_eq!(failure("{a:1}").message, "Unexpected 'a', expected a string key");
    assert_eq!(failure("{\"a\" 1}").message, "Unexpected '1', expected ':'");
    assert_eq!(failure("[1 2]").message, "Unexpected '2', expected ',' or ']'");
    assert_eq!(failure("[1] x").message, "Unexpected data after the end of the value");
    assert_eq!(failure("01").message, "Unexpected data after the end of the value");
    assert_eq!(failure("1.").message, "Unexpected end of input");
    assert_eq!(failure("-x").message, "Unexpected 'x', expected a digit");
    assert_eq!(failure("\"\\q\"").message, "Invalid escape sequence");
    assert_eq!(failure("\"\\u12\"").message, "Invalid \\u escape");
    assert_eq!(failure("\"a\nb\"").message, "Unexpected control character in a string");
}

#[test]
fn positions_count_utf16_units_and_characters_not_bytes() {
    // "é" is two bytes but one unit; an emoji is two UTF-16 units
    let err = failure("{\"é\":}");
    assert_eq!((err.offset, err.column), (5, 6));
    let err = failure("[\"😀\",]");
    assert_eq!((err.offset, err.column), (6, 7));
}

#[test]
fn nesting_that_would_exhaust_the_stack_is_an_error_not_a_crash() {
    let deep = "[".repeat(100_000);
    assert_eq!(failure(&deep).message, "Nesting is too deep");
    let fine = format!("{}1{}", "[".repeat(200), "]".repeat(200));
    assert!(validate_json(&fine).is_ok());
}

#[test]
fn format_uses_2_spaces_and_keeps_empty_containers_inline() {
    assert_eq!(
        format_json("{\"a\":[1,2,{\"b\":null}],\"c\":{},\"d\":[]}", Lf),
        Ok("{\n  \"a\": [\n    1,\n    2,\n    {\n      \"b\": null\n    }\n  ],\n  \"c\": {},\n  \"d\": []\n}".to_string())
    );
}

#[test]
fn format_keeps_number_literals_escapes_and_key_order_exactly() {
    let result = format_json("{\"b\":1.0e5,\"a\":12345678901234567890,\"1\":\"\\u00e9\\/\",\"0\":2}", Lf);
    assert_eq!(result, Ok("{\n  \"b\": 1.0e5,\n  \"a\": 12345678901234567890,\n  \"1\": \"\\u00e9\\/\",\n  \"0\": 2\n}".to_string()));
}

#[test]
fn format_keeps_the_trailing_newline_state_and_the_line_ending() {
    assert_eq!(format_json("{\"a\":1}\n", Lf), Ok("{\n  \"a\": 1\n}\n".to_string()));
    assert_eq!(format_json("{\"a\":1}\r\n", CrLf), Ok("{\r\n  \"a\": 1\r\n}\r\n".to_string()));
}

#[test]
fn minify_drops_whitespace_outside_strings() {
    assert_eq!(minify_json("{\n  \"a\": [ 1, 2 ],\n  \"b\": \"x y\"\n}\n", Lf), Ok("{\"a\":[1,2],\"b\":\"x y\"}\n".to_string()));
}

#[test]
fn invalid_json_returns_the_error_and_no_text() {
    let err = format_json("{\"a\":}", Lf).unwrap_err();
    assert_eq!((err.line, err.column), (1, 6));
    assert!(minify_json("[1,]", Lf).is_err());
}
