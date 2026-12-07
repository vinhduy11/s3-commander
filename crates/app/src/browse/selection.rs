//! Pure selection rules: the marked set (names) and the pattern matcher. No store writes. A row is
//! identified by name, never by index, so a re-sorted list keeps its selection. ".." is never marked.

use super::types::{Marks, Row};

const UP: &str = "..";

fn selectable(row: &Row) -> bool {
    !row.is_up && row.name() != UP
}

pub fn marks_of(names: impl IntoIterator<Item = String>) -> Marks {
    names.into_iter().collect()
}

/// The rows between `from` (the anchor) and `to`, both ends included, in list order. Without a usable anchor it is just `to`.
pub fn range_names(rows: &[Row], from: Option<&str>, to: &str) -> Vec<String> {
    let Some(end) = rows.iter().position(|row| row.name() == to) else { return Vec::new() };
    let start = from.and_then(|from| rows.iter().position(|row| row.name() == from)).unwrap_or(end);
    let (low, high) = (start.min(end), start.max(end));
    rows[low..=high].iter().filter(|row| selectable(row)).map(|row| row.name().to_string()).collect()
}

pub fn toggle_name(marks: &Marks, name: &str) -> Marks {
    let mut next = marks.clone();
    if name != UP && !next.remove(name) {
        next.insert(name.to_string());
    }
    next
}

pub fn all_names(rows: &[Row]) -> Vec<String> {
    rows.iter().filter(|row| selectable(row)).map(|row| row.name().to_string()).collect()
}

pub fn invert_marks(rows: &[Row], marks: &Marks) -> Marks {
    marks_of(all_names(rows).into_iter().filter(|name| !marks.contains(name)))
}

pub fn selection_text(count: usize) -> String {
    if count == 0 { "Selection cleared".to_string() } else { format!("{count} selected") }
}

/// A glob with `*` (any run) and `?` (one character), case-insensitive, matched against the whole name.
pub struct Glob(Vec<char>);

impl Glob {
    pub fn is_match(&self, name: &str) -> bool {
        let text: Vec<char> = name.chars().map(fold).collect();
        let (mut t, mut p) = (0, 0);
        let mut resume: Option<(usize, usize)> = None; // (pattern index after the last `*`, text index it covers up to)
        while t < text.len() {
            match self.0.get(p) {
                Some('*') => {
                    resume = Some((p + 1, t));
                    p += 1;
                }
                Some(&c) if c == '?' || c == text[t] => {
                    p += 1;
                    t += 1;
                }
                _ => match resume {
                    Some((star, covered)) => {
                        resume = Some((star, covered + 1));
                        p = star;
                        t = covered + 1;
                    }
                    None => return false,
                },
            }
        }
        self.0[p..].iter().all(|&c| c == '*')
    }
}

/// `None` for an empty pattern.
pub fn glob_matcher(pattern: &str) -> Option<Glob> {
    let text = pattern.trim();
    (!text.is_empty()).then(|| Glob(text.chars().map(fold).collect()))
}

/// Simple case folding; `*` and `?` are unchanged.
fn fold(ch: char) -> char {
    ch.to_lowercase().next().unwrap_or(ch)
}

pub fn match_names(names: &[String], pattern: &str) -> Vec<String> {
    glob_matcher(pattern).map_or_else(Vec::new, |glob| names.iter().filter(|name| glob.is_match(name)).cloned().collect())
}

#[cfg(test)]
#[path = "selection_tests.rs"]
mod tests;
