//! Pure comparator for panel entries. The store keeps entries sorted with it; see docs/claude/rule.md.
//! Folders always stay above files and sort by name only (they have no size or date); the direction
//! applies to folders for the Name key only. Name and Ext compare case-insensitively with natural
//! number order (file2 before file10). Ties fall back to Name ascending, so the order is stable.

use std::cmp::Ordering;

use super::navigation::split_name;
use super::types::PanelEntry;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortKey {
    Name,
    Ext,
    Size,
    Date,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortDir {
    Asc,
    Desc,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SortState {
    pub key: SortKey,
    pub dir: SortDir,
}

pub const DEFAULT_SORT: SortState = SortState { key: SortKey::Name, dir: SortDir::Asc };
pub const SORT_KEYS: [SortKey; 4] = [SortKey::Name, SortKey::Ext, SortKey::Size, SortKey::Date];

/// ICU order of the punctuation that matters in file names; anything else follows by code point.
const PUNCTUATION: &str = " _-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";

/// Base letters of the accented Latin letters (Latin-1, Latin Extended-A, Vietnamese), the table
/// an ICU collator derives from NFD: the accent only breaks ties.
const ACCENTED: [(&str, char); 20] = [
    ("àáâãäåāăąǎạảấầẩẫậắằẳẵặ", 'a'),
    ("çćĉċč", 'c'),
    ("ďđ", 'd'),
    ("èéêëēĕėęěẹẻẽếềểễệ", 'e'),
    ("ĝğġģ", 'g'),
    ("ĥħ", 'h'),
    ("ìíîïĩīĭįıịỉ", 'i'),
    ("ĵ", 'j'),
    ("ķ", 'k'),
    ("ĺļľŀł", 'l'),
    ("ñńņňŉ", 'n'),
    ("òóôõöøōŏőơọỏốồổỗộớờởỡợ", 'o'),
    ("ŕŗř", 'r'),
    ("śŝşš", 's'),
    ("ţťŧ", 't'),
    ("ùúûüũūŭůűųưụủứừửữự", 'u'),
    ("ŵ", 'w'),
    ("ýÿŷỳỵỷỹ", 'y'),
    ("źżž", 'z'),
    ("ß", 's'),
];

/// Lower case with the accent removed.
fn fold(ch: char) -> char {
    let lower = ch.to_lowercase().next().unwrap_or(ch);
    ACCENTED.iter().find(|(chars, _)| chars.contains(lower)).map_or(lower, |&(_, base)| base)
}

/// (class, rank): punctuation, then digits, then letters.
fn rank(ch: char) -> (u8, u32) {
    let ch = fold(ch);
    if ch.is_alphabetic() {
        (2, ch as u32)
    } else if ch.is_numeric() {
        (1, ch as u32)
    } else {
        (0, PUNCTUATION.find(ch).map_or(1000 + ch as u32, |at| at as u32))
    }
}

fn digit_run(chars: &mut std::iter::Peekable<std::str::Chars>) -> String {
    let mut run = String::new();
    while let Some(ch) = chars.next_if(char::is_ascii_digit) {
        run.push(ch);
    }
    run.trim_start_matches('0').to_string()
}

/// Case-insensitive, accent-insensitive, natural order (digit runs compare by value), like
/// `Intl.Collator(numeric, sensitivity base)` for Latin text; other scripts follow by code point.
fn natural(first: &str, second: &str) -> Ordering {
    let (mut left, mut right) = (first.chars().peekable(), second.chars().peekable());
    loop {
        match (left.peek().copied(), right.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(a), Some(b)) if a.is_ascii_digit() && b.is_ascii_digit() => {
                let (a, b) = (digit_run(&mut left), digit_run(&mut right));
                let order = a.len().cmp(&b.len()).then_with(|| a.cmp(&b));
                if order != Ordering::Equal {
                    return order;
                }
            }
            (Some(a), Some(b)) => {
                let order = rank(a).cmp(&rank(b));
                if order != Ordering::Equal {
                    return order;
                }
                left.next();
                right.next();
            }
        }
    }
}

fn by_name(first: &PanelEntry, second: &PanelEntry) -> Ordering {
    natural(&first.name, &second.name).then_with(|| first.name.cmp(&second.name))
}

fn by_key(key: SortKey, first: &PanelEntry, second: &PanelEntry) -> Ordering {
    match key {
        SortKey::Name => by_name(first, second),
        SortKey::Ext => natural(&split_name(&first.name).1, &split_name(&second.name).1),
        SortKey::Size => first.size.cmp(&second.size),
        SortKey::Date => first.modified.cmp(&second.modified), // None sorts first
    }
}

pub fn sort_entries(entries: &[PanelEntry], sort: SortState) -> Vec<PanelEntry> {
    let reverse = |order: Ordering| if sort.dir == SortDir::Asc { order } else { order.reverse() };
    let mut sorted = entries.to_vec();
    sorted.sort_by(|first, second| {
        if first.is_dir != second.is_dir {
            return if first.is_dir { Ordering::Less } else { Ordering::Greater };
        }
        if first.is_dir {
            return if sort.key == SortKey::Name { reverse(by_name(first, second)) } else { by_name(first, second) };
        }
        match reverse(by_key(sort.key, first, second)) {
            Ordering::Equal => by_name(first, second),
            order => order,
        }
    });
    sorted
}

/// Header click: a new key starts ascending, the active key reverses.
pub fn next_sort(sort: SortState, key: SortKey) -> SortState {
    if sort.key == key {
        SortState { key, dir: if sort.dir == SortDir::Asc { SortDir::Desc } else { SortDir::Asc } }
    } else {
        SortState { key, dir: SortDir::Asc }
    }
}

#[cfg(test)]
#[path = "sort_tests.rs"]
mod tests;
