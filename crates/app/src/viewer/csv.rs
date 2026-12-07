//! CSV/TSV parsing and serialization (RFC 4180 quoting) (`csv.ts`). The model keeps, per cell, the exact text
//! it came from, plus each row's line ending, so a table edit changes only the cells that were edited:
//! delimiter, quoting style, line endings and the trailing newline of everything else stay.
//!
//! The text is scanned by byte: the delimiters, quotes and line breaks are ASCII, so every cut is on a
//! character boundary.

use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delimiter {
    Comma,
    Semicolon,
    Tab,
    Pipe,
}

pub const DELIMITERS: [Delimiter; 4] = [Delimiter::Comma, Delimiter::Semicolon, Delimiter::Tab, Delimiter::Pipe];

impl Delimiter {
    pub fn as_char(self) -> char {
        match self {
            Delimiter::Comma => ',',
            Delimiter::Semicolon => ';',
            Delimiter::Tab => '\t',
            Delimiter::Pipe => '|',
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CsvModel {
    pub rows: Vec<Vec<String>>,
    /// The source text of each cell (quotes included); `None` for a cell edited in the table.
    pub raws: Vec<Vec<Option<String>>>,
    /// Line ending after each row; "" for a last row without one.
    pub eols: Vec<String>,
    pub delimiter: Delimiter,
}

pub fn parse_csv(text: &str, delimiter: Delimiter) -> CsvModel {
    let mut model = CsvModel { rows: Vec::new(), raws: Vec::new(), eols: Vec::new(), delimiter };
    let bytes = text.as_bytes();
    let size = bytes.len();
    let delim = delimiter.as_char() as u8;
    let at_break = |at: usize| bytes.get(at) == Some(&b'\n') || (bytes.get(at) == Some(&b'\r') && bytes.get(at + 1) == Some(&b'\n'));
    // The end of the plain run that starts at `from`: the next delimiter or line break.
    let run_end = |from: usize| (from..size).find(|&at| bytes[at] == delim || at_break(at)).unwrap_or(size);
    let mut at = 0;
    while at < size {
        let mut row = Vec::new();
        let mut raw = Vec::new();
        let eol;
        loop {
            let start = at;
            let value;
            if bytes[at] == b'"' {
                let mut quoted = String::new();
                at += 1;
                while at < size {
                    let next = (at..size).find(|&i| bytes[i] == b'"').unwrap_or(size);
                    quoted.push_str(&text[at..next]);
                    at = next;
                    if at >= size || bytes.get(at + 1) != Some(&b'"') {
                        break;
                    }
                    quoted.push('"');
                    at += 2;
                }
                if at < size {
                    at += 1; // the closing quote
                }
                // Anything between the closing quote and the delimiter is kept as part of the value.
                let end = run_end(at);
                quoted.push_str(&text[at..end]);
                at = end;
                value = quoted;
            } else {
                at = run_end(at);
                value = text[start..at].to_string();
            }
            row.push(value);
            raw.push(Some(text[start..at].to_string()));
            if at >= size {
                eol = "";
                break;
            }
            if bytes[at] == delim {
                at += 1;
                if at >= size {
                    // "a," ends with an empty last cell, as `text[at]` being undefined does in the TS loop
                    row.push(String::new());
                    raw.push(Some(String::new()));
                    eol = "";
                    break;
                }
                continue;
            }
            eol = if bytes[at] == b'\r' { "\r\n" } else { "\n" };
            at += eol.len();
            break;
        }
        model.rows.push(row);
        model.raws.push(raw);
        model.eols.push(eol.to_string());
    }
    model
}

fn needs_quotes(value: &str, delimiter: Delimiter) -> bool {
    value.contains(delimiter.as_char()) || value.contains(['"', '\r', '\n'])
}

fn cell_text(value: &str, raw: Option<&String>, delimiter: Delimiter) -> String {
    match raw {
        Some(raw) => raw.clone(),
        None if needs_quotes(value, delimiter) => format!("\"{}\"", value.replace('"', "\"\"")),
        None => value.to_string(),
    }
}

pub fn serialize_csv(model: &CsvModel) -> String {
    let separator = model.delimiter.as_char().to_string();
    model
        .rows
        .iter()
        .enumerate()
        .map(|(r, row)| {
            let cells: Vec<String> = row.iter().enumerate().map(|(c, value)| cell_text(value, model.raws[r][c].as_ref(), model.delimiter)).collect();
            cells.join(&separator) + &model.eols[r]
        })
        .collect()
}

pub fn column_count(model: &CsvModel) -> usize {
    model.rows.iter().map(Vec::len).max().unwrap_or(0)
}

fn default_eol(model: &CsvModel) -> String {
    model.eols.iter().find(|eol| !eol.is_empty()).cloned().unwrap_or_else(|| "\n".to_string())
}

fn has_trailing(model: &CsvModel) -> bool {
    model.eols.last().is_some_and(|eol| !eol.is_empty())
}

/// After rows were added or removed: every row but the last ends with a line break, and the last one keeps
/// the file's trailing-newline state.
fn fix_endings(mut model: CsvModel, had_trailing: bool) -> CsvModel {
    let eol = default_eol(&model);
    let last = model.rows.len().wrapping_sub(1);
    for (index, current) in model.eols.iter_mut().enumerate() {
        if index < last || had_trailing {
            if current.is_empty() {
                *current = eol.clone();
            }
        } else {
            current.clear();
        }
    }
    model
}

/// A cell set to its current value changes nothing (it keeps its original quoting). A row that does not
/// exist changes nothing either; a column past the end of its row pads the row. Every edit function is total:
/// a stale index from the view must never panic and lose an unsaved edit.
pub fn set_cell(model: &CsvModel, row: usize, col: usize, value: &str) -> CsvModel {
    if row >= model.rows.len() {
        return model.clone();
    }
    if model.rows.get(row).and_then(|cells| cells.get(col)).is_some_and(|current| current == value) {
        return model.clone();
    }
    let mut next = model.clone();
    while next.rows[row].len() <= col {
        next.rows[row].push(String::new());
        next.raws[row].push(Some(String::new()));
    }
    next.rows[row][col] = value.to_string();
    next.raws[row][col] = None;
    next
}

/// `at` past the end appends.
pub fn insert_row(model: &CsvModel, at: usize) -> CsvModel {
    let at = at.min(model.rows.len());
    let mut next = model.clone();
    let cells = column_count(model).max(1);
    next.rows.insert(at, vec![String::new(); cells]);
    next.raws.insert(at, vec![Some(String::new()); cells]);
    next.eols.insert(at, default_eol(model));
    fix_endings(next, has_trailing(model))
}

/// A row that does not exist changes nothing.
pub fn delete_row(model: &CsvModel, at: usize) -> CsvModel {
    if at >= model.rows.len() {
        return model.clone();
    }
    let mut next = model.clone();
    next.rows.remove(at);
    next.raws.remove(at);
    next.eols.remove(at);
    fix_endings(next, has_trailing(model))
}

/// `at` past the widest row appends a column.
pub fn insert_column(model: &CsvModel, at: usize) -> CsvModel {
    let at = at.min(column_count(model));
    let mut next = model.clone();
    for (r, row) in next.rows.iter_mut().enumerate() {
        while row.len() < at {
            row.push(String::new());
            next.raws[r].push(Some(String::new()));
        }
        row.insert(at, String::new());
        next.raws[r].insert(at, Some(String::new()));
    }
    next
}

/// A column that no row has changes nothing.
pub fn delete_column(model: &CsvModel, at: usize) -> CsvModel {
    let mut next = model.clone();
    for (r, row) in next.rows.iter_mut().enumerate() {
        if at < row.len() {
            row.remove(at);
            next.raws[r].remove(at);
        }
    }
    next
}

const SAMPLE_CHARS: usize = 64 * 1024;

/// The delimiter that splits the first rows into the same number of columns, most columns wins. Quoted fields
/// are respected. Falls back to a tab for `.tsv` and to a comma otherwise.
pub fn detect_delimiter(text: &str, file_name: &str) -> Delimiter {
    let cut = text.char_indices().nth(SAMPLE_CHARS).map(|(at, _)| at);
    let truncated = cut.is_some();
    let sample = &text[..cut.unwrap_or(text.len())];
    let mut best = if file_name.to_lowercase().ends_with(".tsv") { Delimiter::Tab } else { Delimiter::Comma };
    let mut best_score = 0.0;
    for delimiter in DELIMITERS {
        let mut rows = parse_csv(sample, delimiter).rows;
        if truncated {
            rows.pop(); // the last row of a cut sample is incomplete
        }
        if rows.is_empty() {
            continue;
        }
        let mut counts: BTreeMap<usize, usize> = BTreeMap::new();
        for row in &rows {
            *counts.entry(row.len()).or_default() += 1;
        }
        // most rows with the same width wins; on a tie the wider one
        let (modal, matching) = counts.iter().map(|(width, rows)| (*width, *rows)).max_by_key(|&(width, rows)| (rows, width)).unwrap_or((0, 0));
        let score = if modal > 1 { matching as f64 / rows.len() as f64 * (modal - 1) as f64 } else { 0.0 };
        if score > best_score {
            best = delimiter;
            best_score = score;
        }
    }
    best
}

#[cfg(test)]
#[path = "csv_tests.rs"]
mod tests;
