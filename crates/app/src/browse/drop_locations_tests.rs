//! These rules had no suite of their own in the former React frontend (its tests exercised them through the drop resolver); these
//! are the direct cases behind those.

use super::*;

fn local(path: &str) -> Location {
    Location::Local { path: path.into() }
}
fn bucket(prefix: &str) -> Location {
    Location::Bucket { bucket: "alpha".into(), prefix: prefix.into() }
}

#[test]
fn a_child_of_a_bucket_prefix_ends_with_a_slash_and_a_local_child_is_joined() {
    assert_eq!(child_location(&bucket("in/"), "docs"), bucket("in/docs/"));
    assert_eq!(child_location(&local("/home/u"), "pics"), local("/home/u/pics"));
    assert_eq!(child_location(&local("C:\\u"), "pics"), local("C:\\u\\pics"));
}

#[test]
fn the_same_location_ignores_a_trailing_separator_except_at_a_root() {
    assert!(same_location(&local("/home/u/"), &local("/home/u")));
    assert!(!same_location(&local("/"), &local("")));
    assert!(same_location(&bucket("a/"), &bucket("a/")));
    assert!(!same_location(&bucket("a/"), &local("a/")));
}

#[test]
fn inside_means_the_folder_itself_or_anything_below_it_but_not_a_name_sibling() {
    assert!(is_inside(&local("/home/u"), "docs", &local("/home/u/docs")));
    assert!(is_inside(&local("/home/u"), "docs", &local("/home/u/docs/deep")));
    assert!(!is_inside(&local("/home/u"), "docs", &local("/home/u/docs2")));
    assert!(is_inside(&bucket("a/"), "b", &bucket("a/b/c/")));
    assert!(!is_inside(&bucket("a/"), "b", &bucket("a/bb/")));
    assert!(!is_inside(&local("/a"), "b", &bucket("a/b/")));
}
