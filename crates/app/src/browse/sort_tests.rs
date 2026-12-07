use super::*;

fn file(name: &str) -> PanelEntry {
    PanelEntry::file(name, 1, Some(1))
}
fn sized(name: &str, size: u64, modified: Option<i64>) -> PanelEntry {
    PanelEntry::file(name, size, modified)
}
fn sorted(entries: &[PanelEntry], key: SortKey, dir: SortDir) -> Vec<String> {
    sort_entries(entries, SortState { key, dir }).into_iter().map(|entry| entry.name).collect()
}
use SortDir::{Asc, Desc};
use SortKey::{Date, Ext, Name, Size};

#[test]
fn defaults_to_name_ascending() {
    assert_eq!(DEFAULT_SORT, SortState { key: Name, dir: Asc });
}

#[test]
fn name_is_case_insensitive_natural_in_both_directions() {
    let list = [file("file10"), file("File2"), file("file1"), file("b"), file("A")];
    assert_eq!(sorted(&list, Name, Asc), ["A", "b", "file1", "File2", "file10"]);
    assert_eq!(sorted(&list, Name, Desc), ["file10", "File2", "file1", "b", "A"]);
}

#[test]
fn ext_is_case_insensitive_natural_empty_first_ties_by_name() {
    let list = [file("z.TXT"), file("a.md"), file("noext"), file("b.txt"), file("c.mp10"), file("d.mp2")];
    assert_eq!(sorted(&list, Ext, Asc), ["noext", "a.md", "d.mp2", "c.mp10", "b.txt", "z.TXT"]);
    assert_eq!(sorted(&list, Ext, Desc), ["b.txt", "z.TXT", "c.mp10", "d.mp2", "a.md", "noext"]);
}

#[test]
fn size_is_numeric_ties_by_name_ascending_even_when_descending() {
    let list = [sized("c", 5, Some(1)), sized("a", 5, Some(1)), sized("b", 100, Some(1)), sized("d", 0, Some(1))];
    assert_eq!(sorted(&list, Size, Asc), ["d", "a", "c", "b"]);
    assert_eq!(sorted(&list, Size, Desc), ["b", "a", "c", "d"]);
}

#[test]
fn date_is_numeric_missing_dates_first_when_ascending_ties_by_name() {
    let list = [sized("c", 1, Some(30)), sized("a", 1, Some(30)), sized("b", 1, Some(10)), sized("n", 1, None)];
    assert_eq!(sorted(&list, Date, Asc), ["n", "b", "a", "c"]);
    assert_eq!(sorted(&list, Date, Desc), ["a", "c", "b", "n"]);
}

#[test]
fn folders_stay_above_files_and_sort_by_name_only() {
    let list = [sized("a", 1, Some(99)), PanelEntry::dir("Zed"), PanelEntry::dir("alpha"), PanelEntry::dir("beta10"), PanelEntry::dir("beta2"), sized("b", 9, Some(1))];
    assert_eq!(sorted(&list, Size, Desc), ["alpha", "beta2", "beta10", "Zed", "b", "a"]);
    assert_eq!(sorted(&list, Date, Desc), ["alpha", "beta2", "beta10", "Zed", "a", "b"]);
    assert_eq!(sorted(&list, Ext, Desc), ["alpha", "beta2", "beta10", "Zed", "a", "b"]);
}

#[test]
fn folders_follow_the_direction_for_name_only() {
    let list = [PanelEntry::dir("a"), PanelEntry::dir("c"), PanelEntry::dir("b"), file("x")];
    assert_eq!(sorted(&list, Name, Desc), ["c", "b", "a", "x"]);
    assert_eq!(sorted(&list, Size, Desc), ["a", "b", "c", "x"]);
}

#[test]
fn does_not_mutate_its_input() {
    let list = [file("b"), file("a")];
    sort_entries(&list, DEFAULT_SORT);
    assert_eq!(list[0].name, "b");
}

#[test]
fn next_sort_a_new_key_starts_ascending_the_same_key_reverses_then_cycles() {
    let mut sort = next_sort(DEFAULT_SORT, Size);
    assert_eq!(sort, SortState { key: Size, dir: Asc });
    sort = next_sort(sort, Size);
    assert_eq!(sort, SortState { key: Size, dir: Desc });
    assert_eq!(next_sort(sort, Size), SortState { key: Size, dir: Asc });
    assert_eq!(next_sort(DEFAULT_SORT, Name), SortState { key: Name, dir: Desc });
}

#[test]
fn matches_the_icu_display_order_with_accents_folded_and_punctuation_ranked() {
    let expected = ["_x", "-x", "~x", "9", "10", "a b.txt", "a_b.txt", "a-b.txt", "a.txt", "A1", "a2", "a10", "Äpfel", "apple", "B", "b", "e.txt", "é.txt", "f.txt", "resume", "résumé", "z.txt", "Zebra", "日本"];
    let mut shuffled: Vec<PanelEntry> = expected.iter().rev().map(|name| file(name)).collect();
    shuffled.rotate_left(7);
    assert_eq!(sorted(&shuffled, Name, Asc), expected);
}

#[test]
fn folds_vietnamese_letters_next_to_their_base() {
    let list = [file("ba"), file("bạ"), file("bb"), file("đa"), file("da"), file("db")];
    assert_eq!(sorted(&list, Name, Asc), ["ba", "bạ", "bb", "da", "đa", "db"]);
}
