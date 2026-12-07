//! Local paths on macOS, Linux and Windows. A path is Windows style when it starts with a drive
//! ("C:\", "C:/" or "C:"); everything else is Unix style. UNC paths are not supported.

fn is_sep(byte: u8) -> bool {
    byte == b'\\' || byte == b'/'
}

pub fn is_windows_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && (bytes.len() == 2 || is_sep(bytes[2]))
}

/// `^[A-Za-z]:[\\/]?$`
fn is_drive_root(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && (bytes.len() == 2 || (bytes.len() == 3 && is_sep(bytes[2])))
}

pub fn split_local(path: &str) -> Vec<String> {
    if is_windows_path(path) {
        path.split(['\\', '/']).map(str::to_string).collect()
    } else {
        path.split('/').map(str::to_string).collect()
    }
}

pub fn is_local_root(path: &str) -> bool {
    path.is_empty() || path == "/" || is_drive_root(path)
}

fn separator_of(path: &str) -> char {
    if is_windows_path(path) { '\\' } else { '/' }
}

/// Byte index of the last separator, if any.
fn last_cut(path: &str) -> Option<usize> {
    if is_windows_path(path) { path.rfind(['\\', '/']) } else { path.rfind('/') }
}

pub fn join_local(dir: &str, name: &str) -> String {
    let separator = separator_of(dir);
    if dir.ends_with(separator) { format!("{dir}{name}") } else { format!("{dir}{separator}{name}") }
}

/// Folder above `path` plus the name of the folder left; `None` at a root.
pub fn parent_local(path: &str) -> Option<(String, String)> {
    if is_local_root(path) {
        return None;
    }
    let trimmed = path.trim_end_matches(['\\', '/']);
    let cut = last_cut(trimmed);
    let focus_name = trimmed[cut.map_or(0, |cut| cut + 1)..].to_string();
    let parent = &trimmed[..cut.unwrap_or(0)];
    if is_windows_path(trimmed) {
        let parent = if is_drive_root(parent) { format!("{}\\", &parent[..2]) } else { parent.to_string() };
        return Some((parent, focus_name));
    }
    Some((if cut.is_none_or(|cut| cut == 0) { "/".to_string() } else { parent.to_string() }, focus_name))
}

/// The folder of a file path.
pub fn dir_name(path: &str) -> String {
    parent_local(path).map_or_else(|| path.to_string(), |(parent, _)| parent)
}

/// The last segment of a path.
pub fn base_name(path: &str) -> String {
    path[last_cut(path).map_or(0, |cut| cut + 1)..].to_string()
}

#[cfg(test)]
#[path = "local_path_tests.rs"]
mod tests;
