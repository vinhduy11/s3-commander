use super::*;

#[test]
fn knows_the_roots() {
    for root in ["", "/", "C:\\", "c:", "D:/"] {
        assert!(is_local_root(root), "{root}");
    }
    for inner in ["/home", "C:\\Users", "D:/x"] {
        assert!(!is_local_root(inner), "{inner}");
    }
}

#[test]
fn joins_with_the_separator_of_the_folder() {
    assert_eq!(join_local("/", "etc"), "/etc");
    assert_eq!(join_local("/home", "me"), "/home/me");
    assert_eq!(join_local("C:\\", "Users"), "C:\\Users");
    assert_eq!(join_local("C:\\Users", "me"), "C:\\Users\\me");
}

fn pair(path: &str) -> Option<(String, String)> {
    parent_local(path)
}

fn some(path: &str, focus: &str) -> Option<(String, String)> {
    Some((path.to_string(), focus.to_string()))
}

#[test]
fn goes_to_the_parent_and_names_the_folder_left_none_at_a_root() {
    assert_eq!(pair("/home"), some("/", "home"));
    assert_eq!(pair("/a/b"), some("/a", "b"));
    assert_eq!(pair("/"), None);
    assert_eq!(pair("C:\\Users"), some("C:\\", "Users"));
    assert_eq!(pair("C:\\Users\\me"), some("C:\\Users", "me"));
    assert_eq!(pair("C:\\"), None);
}

#[test]
fn splits_a_file_path_into_folder_and_name() {
    assert_eq!(dir_name("/a/b.txt"), "/a");
    assert_eq!(dir_name("/b.txt"), "/");
    assert_eq!(dir_name("C:\\a\\b.txt"), "C:\\a");
    assert_eq!(dir_name("C:\\b.txt"), "C:\\");
    assert_eq!(base_name("/a/b.txt"), "b.txt");
    assert_eq!(base_name("C:\\a\\b.txt"), "b.txt");
}

#[test]
fn windows_detection_and_splitting() {
    assert!(is_windows_path("C:\\x") && is_windows_path("c:/x") && is_windows_path("C:"));
    assert!(!is_windows_path("/C:/x") && !is_windows_path("C:x") && !is_windows_path("CC:\\"));
    assert_eq!(split_local("C:\\a/b"), vec!["C:", "a", "b"]);
    assert_eq!(split_local("/a\\b/c"), vec!["", "a\\b", "c"]);
}
