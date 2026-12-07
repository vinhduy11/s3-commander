use super::*;

const HOME: &str = "/Users/me";

fn ctx(source: Option<PanelSource>, path: &str, home: &str, has_profile: bool) -> LocationContext {
    let buckets = if has_profile { vec!["alpha".to_string(), "beta".to_string()] } else { Vec::new() };
    LocationContext { source, path: path.into(), home: home.into(), buckets, has_profile }
}
fn local(path: &str) -> LocationContext {
    ctx(Some(PanelSource::Local), path, HOME, true)
}
fn server(prefix: &str) -> LocationContext {
    ctx(Some(PanelSource::Bucket("alpha".into())), prefix, HOME, true)
}
fn bucket(name: &str) -> PanelSource {
    PanelSource::Bucket(name.into())
}
fn ok(source: PanelSource, path: &str, switched: bool) -> Result<Parsed, String> {
    Ok(Parsed { target: LocationTarget { source, path: path.into() }, switched })
}
fn err(input: &str, context: &LocationContext) -> String {
    parse_location(input, context).expect_err(input)
}

#[test]
fn local_panel_table() {
    let cases = [
        ("/Users/me/x", "/Users/me/x"),
        ("/Users/me/x/", "/Users/me/x"),
        ("/", "/"),
        ("//a///b//", "/a/b"),
        ("~", "/Users/me"),
        ("~/", "/Users/me"),
        ("~/x/y", "/Users/me/x/y"),
        ("~/x/../y", "/Users/me/y"),
        ("sub", "/Users/me/docs/sub"),
        ("./sub", "/Users/me/docs/sub"),
        ("../x", "/Users/me/x"),
        ("../../..", "/"),
        ("../../../../../etc", "/etc"),
        (".", "/Users/me/docs"),
        ("..", "/Users/me"),
        ("/a/./b/../c", "/a/c"),
        ("/../..", "/"),
        ("  /Users/me/x  ", "/Users/me/x"),
        ("\"/Users/me/with space\"", "/Users/me/with space"),
        ("'/Users/me/q'", "/Users/me/q"),
        (" \" /Users/me/x \" ", "/Users/me/x"),
        ("file:///Users/me/x", "/Users/me/x"),
        ("file:///Users/me/a%20b/", "/Users/me/a b"),
        ("file:///", "/"),
        ("file:///Users/me/bad%zz", "/Users/me/bad%zz"),
        ("~other", "/Users/me/docs/~other"),
    ];
    for (input, path) in cases {
        assert_eq!(parse_location(input, &local("/Users/me/docs")), ok(PanelSource::Local, path, false), "{input:?}");
    }
}

#[test]
fn resolves_a_relative_path_from_the_home_directory_when_the_current_folder_is_unknown() {
    assert_eq!(parse_location("x", &local("")), ok(PanelSource::Local, "/Users/me/x", false));
    assert_eq!(parse_location("x", &ctx(Some(PanelSource::Local), "", "", true)), ok(PanelSource::Local, "/x", false));
}

#[test]
fn local_rejections() {
    let context = local("/Users/me/docs");
    assert!(err("", &context).to_lowercase().contains("type a path"));
    assert!(err("   ", &context).to_lowercase().contains("type a path"));
    assert!(err("\"\"", &context).to_lowercase().contains("type a path"));
    assert!(err("a\0b", &context).to_lowercase().contains("invalid"));
    assert!(err("file://host/x", &context).contains("file:///"));
}

#[test]
fn rejects_tilde_when_the_home_directory_is_unknown() {
    let context = ctx(Some(PanelSource::Local), "/a", "", true);
    assert!(err("~/x", &context).to_lowercase().contains("home directory"));
}

#[test]
fn treats_a_panel_without_a_source_as_local() {
    assert_eq!(parse_location("/x", &ctx(None, "", HOME, true)), ok(PanelSource::Local, "/x", false));
}

#[test]
fn server_s3_urls() {
    let cases = [
        ("s3://alpha", "alpha", ""),
        ("s3://alpha/", "alpha", ""),
        ("s3://beta/p/q", "beta", "p/q/"),
        ("s3://beta/p/q/", "beta", "p/q/"),
        ("s3://beta//p///q//", "beta", "p/q/"),
        ("s3://beta/p/../q/./r", "beta", "q/r/"),
        ("s3://beta/../..", "beta", ""),
        ("  \"s3://beta/p\"  ", "beta", "p/"),
    ];
    for (input, name, prefix) in cases {
        assert_eq!(parse_location(input, &server("in/deep/")), ok(bucket(name), prefix, false), "{input:?}");
    }
}

#[test]
fn server_prefix_in_the_current_bucket() {
    let cases = [
        ("/", ""),
        ("/x", "x/"),
        ("/x/y/", "x/y/"),
        ("/x/../..", ""),
        ("sub", "in/deep/sub/"),
        ("sub/", "in/deep/sub/"),
        ("./sub/", "in/deep/sub/"),
        ("../x/", "in/x/"),
        ("../../x", "x/"),
        ("../../../..", ""),
        (".", "in/deep/"),
        ("..", "in/"),
        ("  sub  ", "in/deep/sub/"),
    ];
    for (input, prefix) in cases {
        assert_eq!(parse_location(input, &server("in/deep/")), ok(bucket("alpha"), prefix, false), "{input:?}");
    }
}

#[test]
fn relative_to_the_bucket_root() {
    assert_eq!(parse_location("a/b", &server("")), ok(bucket("alpha"), "a/b/", false));
    assert_eq!(parse_location("..", &server("")), ok(bucket("alpha"), "", false));
}

#[test]
fn a_bucket_that_is_not_in_the_list_is_an_error_naming_it() {
    assert!(err("s3://gamma/x", &server("in/deep/")).contains("gamma"));
}

#[test]
fn s3_url_without_a_bucket_name() {
    for input in ["s3://", "s3:///x"] {
        assert!(err(input, &server("in/deep/")).to_lowercase().contains("bucket"), "{input}");
    }
}

#[test]
fn an_object_key_with_spaces_is_kept_as_typed() {
    assert_eq!(parse_location("my folder/", &server("")), ok(bucket("alpha"), "my folder/", false));
}

#[test]
fn s3_url_in_a_local_panel_switches_to_the_server_and_says_so() {
    assert_eq!(parse_location("s3://beta/p", &local("/Users/me/docs")), ok(bucket("beta"), "p/", true));
}

#[test]
fn s3_url_in_a_local_panel_needs_an_active_profile() {
    let context = ctx(Some(PanelSource::Local), "/a", HOME, false);
    assert!(err("s3://beta", &context).to_lowercase().contains("profile"));
}

#[test]
fn s3_url_in_a_server_panel_is_not_a_switch_for_the_same_or_another_bucket() {
    assert_eq!(parse_location("s3://alpha/z", &server("in/deep/")), ok(bucket("alpha"), "z/", false));
    assert_eq!(parse_location("s3://beta/z", &server("in/deep/")), ok(bucket("beta"), "z/", false));
}

#[test]
fn tilde_and_file_urls_in_a_server_panel_switch_to_local() {
    assert_eq!(parse_location("~", &server("in/deep/")), ok(PanelSource::Local, "/Users/me", true));
    assert_eq!(parse_location("~/x/", &server("in/deep/")), ok(PanelSource::Local, "/Users/me/x", true));
    assert_eq!(parse_location("file:///tmp/x", &server("in/deep/")), ok(PanelSource::Local, "/tmp/x", true));
}

#[test]
fn tilde_in_a_server_panel_without_a_known_home_is_an_error() {
    let context = ctx(Some(bucket("alpha")), "", "", true);
    assert!(err("~", &context).to_lowercase().contains("home directory"));
}

#[test]
fn a_kind_switch_error_does_not_claim_a_switch() {
    assert!(parse_location("s3://nope", &local("/Users/me/docs")).is_err());
}

fn win(path: &str) -> LocationContext {
    ctx(Some(PanelSource::Local), path, "C:\\Users\\me", true)
}
fn at(path: &str) -> Result<Parsed, String> {
    ok(PanelSource::Local, path, false)
}

#[test]
fn windows_accepts_a_drive_path_with_either_slash_and_a_trailing_separator() {
    assert_eq!(parse_location("D:\\data\\x\\", &win("C:\\")), at("D:\\data\\x"));
    assert_eq!(parse_location("d:/data", &win("C:\\")), at("D:\\data"));
    assert_eq!(parse_location("D:", &win("C:\\")), at("D:\\"));
}

#[test]
fn windows_resolves_dotdot_textually_and_never_climbs_above_the_drive() {
    assert_eq!(parse_location("C:\\a\\..\\..\\..\\b", &win("C:\\")), at("C:\\b"));
}

#[test]
fn windows_resolves_a_relative_path_and_tilde() {
    assert_eq!(parse_location("sub\\x", &win("C:\\work")), at("C:\\work\\sub\\x"));
    assert_eq!(parse_location("..", &win("C:\\work")), at("C:\\"));
    assert_eq!(parse_location("~", &win("C:\\work")), at("C:\\Users\\me"));
    assert_eq!(parse_location("~\\docs", &win("C:\\work")), at("C:\\Users\\me\\docs"));
    assert_eq!(parse_location("~/docs", &win("C:\\work")), at("C:\\Users\\me\\docs"));
}

#[test]
fn windows_reads_file_c_urls() {
    assert_eq!(parse_location("file:///C:/Users/me/My%20Docs", &win("C:\\")), at("C:\\Users\\me\\My Docs"));
}

#[test]
fn a_drive_path_typed_in_a_server_panel_switches_to_local() {
    let context = ctx(Some(bucket("alpha")), "", "C:\\Users\\me", true);
    assert_eq!(parse_location("C:\\x", &context), ok(PanelSource::Local, "C:\\x", true));
}

#[test]
fn a_percent_escape_needs_two_ascii_hex_digits() {
    let context = local("/Users/me/docs");
    assert_eq!(parse_location("file:///Users/me/a%+1b", &context), ok(PanelSource::Local, "/Users/me/a%+1b", false));
    assert_eq!(parse_location("file:///Users/me/a%4", &context), ok(PanelSource::Local, "/Users/me/a%4", false));
}

#[test]
fn trims_a_byte_order_mark_like_js_trim() {
    let context = local("/Users/me/docs");
    assert_eq!(parse_location("\u{feff}/Users/me/x\u{feff}", &context), ok(PanelSource::Local, "/Users/me/x", false));
    assert_eq!(parse_location("\u{feff} \"/Users/me/q\" ", &context), ok(PanelSource::Local, "/Users/me/q", false));
}
