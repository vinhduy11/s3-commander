use super::*;

const LOCAL: PanelSource = PanelSource::Local;
fn bucket() -> PanelSource {
    PanelSource::Bucket("b".into())
}
fn parent(source: &PanelSource, path: &str) -> Option<(String, String)> {
    parent_of(source, path).map(|parent| (parent.path, parent.focus_name))
}
fn some(path: &str, focus: &str) -> Option<(String, String)> {
    Some((path.into(), focus.into()))
}

#[test]
fn builds_child_paths_for_local_and_bucket() {
    assert_eq!(child_path(&LOCAL, "/home", "docs"), "/home/docs");
    assert_eq!(child_path(&LOCAL, "/", "etc"), "/etc");
    assert_eq!(child_path(&bucket(), "", "a"), "a/");
    assert_eq!(child_path(&bucket(), "a/", "b"), "a/b/");
}

#[test]
fn finds_the_parent_and_the_name_to_focus_after_going_up() {
    assert_eq!(parent(&LOCAL, "/home/docs"), some("/home", "docs"));
    assert_eq!(parent(&LOCAL, "/home"), some("/", "home"));
    assert_eq!(parent(&LOCAL, "/"), None);
    assert_eq!(parent(&bucket(), "a/b/"), some("a/", "b"));
    assert_eq!(parent(&bucket(), "a/"), some("", "a"));
    assert_eq!(parent(&bucket(), ""), None);
}

#[test]
fn adds_a_dotdot_row_only_below_the_root() {
    let entries = vec![PanelEntry::dir("d")];
    assert!(build_rows(Some(&LOCAL), "/x", &entries)[0].is_up);
    assert_eq!(build_rows(Some(&LOCAL), "/", &entries)[0].name(), "d");
    assert_eq!(build_rows(Some(&bucket()), "", &entries).len(), 1);
    assert_eq!(build_rows(None, "/x", &entries).len(), 1);
}

#[test]
fn splits_name_and_extension() {
    assert_eq!(split_name("a.tar.gz"), ("a.tar".into(), "gz".into()));
    assert_eq!(split_name(".hidden"), (".hidden".into(), "".into()));
    assert_eq!(split_name("README"), ("README".into(), "".into()));
}

#[test]
fn formats_sizes() {
    assert_eq!(format_size(512), "512 B");
    assert_eq!(format_size(2048), "2.0 KB");
    assert_eq!(format_size(5 * 1024 * 1024), "5.0 MB");
    assert_eq!(format_size(3 * 1024 * 1024 * 1024), "3.00 GB");
    // toFixed rounds an exact tie up; Rust's formatter would round it to even
    assert_eq!(format_size(1280), "1.3 KB");
}

#[test]
fn formats_dates_as_local_minutes() {
    assert_eq!(format_date(None), "");
    let text = format_date(Some(0));
    assert_eq!(text.len(), 16);
    assert_eq!(&text[4..5], "-");
    assert_eq!(&text[10..11], " ");
}

#[test]
fn windows_local_paths() {
    assert!(is_root(&LOCAL, "C:\\"));
    assert_eq!(parent(&LOCAL, "C:\\"), None);
    assert_eq!(child_path(&LOCAL, "C:\\", "Users"), "C:\\Users");
    assert_eq!(child_path(&LOCAL, "C:\\Users", "me"), "C:\\Users\\me");
    assert_eq!(parent(&LOCAL, "C:\\Users"), some("C:\\", "Users"));
}

#[test]
fn same_source_compares_kind_and_bucket() {
    assert!(same_source(None, None));
    assert!(same_source(Some(&LOCAL), Some(&LOCAL)));
    assert!(same_source(Some(&bucket()), Some(&bucket())));
    assert!(!same_source(Some(&bucket()), Some(&PanelSource::Bucket("c".into()))));
    assert!(!same_source(Some(&LOCAL), Some(&bucket())));
    assert!(!same_source(Some(&LOCAL), None));
}
