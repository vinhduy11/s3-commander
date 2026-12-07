//! Pure parser of what the user types in a panel's path field. No I/O: the home directory, the
//! bucket list and the profile state arrive through `LocationContext`, so every rule is testable.
//! Local: absolute, ~, relative, file:///. Server: s3://bucket/prefix, /prefix (from the bucket
//! root), relative prefix. `.` and `..` are resolved textually and never climb above the root.

use super::local_path::{is_windows_path, split_local};
use super::types::PanelSource;

#[derive(Debug, Clone)]
pub struct LocationContext {
    pub source: Option<PanelSource>,
    /// Local: absolute folder. Bucket: key prefix. May be "" before the first listing.
    pub path: String,
    /// The user's home directory; "" when unknown.
    pub home: String,
    /// Buckets of the active profile; empty without a profile.
    pub buckets: Vec<String>,
    pub has_profile: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LocationTarget {
    pub source: PanelSource,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Parsed {
    pub target: LocationTarget,
    pub switched: bool,
}

fn has_scheme(text: &str, scheme: &str) -> bool {
    text.get(..scheme.len()).is_some_and(|head| head.eq_ignore_ascii_case(scheme))
}

/// Trim, then drop one pair of matching surrounding quotes (a path pasted from a shell or a file manager).
/// JS `trim`: white space plus the byte order mark.
fn js_trim(text: &str) -> &str {
    text.trim_matches(|ch: char| ch.is_whitespace() || ch == '\u{feff}')
}

fn cleaned(input: &str) -> &str {
    let trimmed = js_trim(input);
    let mut chars = trimmed.chars();
    match (chars.next(), chars.next_back()) {
        (Some(first @ ('"' | '\'')), Some(last)) if first == last => js_trim(&trimmed[1..trimmed.len() - 1]),
        _ => trimmed,
    }
}

/// Resolve `.`, `..` and empty segments; `..` at the root stays at the root.
fn resolve_segments<'a>(parts: impl IntoIterator<Item = &'a str>) -> Vec<&'a str> {
    let mut resolved = Vec::new();
    for part in parts {
        match part {
            "" | "." => {}
            ".." => {
                resolved.pop();
            }
            _ => resolved.push(part),
        }
    }
    resolved
}

fn is_drive(part: &str) -> bool {
    let bytes = part.as_bytes();
    bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

/// A first part like "C:" makes a Windows path ("C:\\a\\b", the drive root "C:\\"); otherwise a Unix path.
fn local_target(parts: &[String]) -> LocationTarget {
    let path = if is_drive(&parts[0]) {
        let rest = resolve_segments(parts[1..].iter().map(String::as_str));
        format!("{}\\{}", parts[0].to_uppercase(), rest.join("\\"))
    } else {
        format!("/{}", resolve_segments(parts.iter().map(String::as_str)).join("/"))
    };
    LocationTarget { source: PanelSource::Local, path }
}

fn bucket_target(bucket: &str, parts: &[&str]) -> LocationTarget {
    let segments = resolve_segments(parts.iter().copied());
    let path = if segments.is_empty() { String::new() } else { format!("{}/", segments.join("/")) };
    LocationTarget { source: PanelSource::Bucket(bucket.to_string()), path }
}

/// `decodeURIComponent`, or the raw text when a `%` sequence is malformed (a stray % is part of the name).
fn decode_file_url_path(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut idx = 0;
    while idx < bytes.len() {
        if bytes[idx] == b'%' {
            let hex = raw.get(idx + 1..idx + 3).filter(|hex| hex.bytes().all(|byte| byte.is_ascii_hexdigit())).and_then(|hex| u8::from_str_radix(hex, 16).ok());
            let Some(byte) = hex else { return raw.to_string() };
            out.push(byte);
            idx += 3;
        } else {
            out.push(bytes[idx]);
            idx += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| raw.to_string())
}

fn is_home_path(text: &str) -> bool {
    text == "~" || text.starts_with("~/") || text.starts_with("~\\")
}

fn split_any(text: &str) -> Vec<String> {
    text.split(['\\', '/']).map(str::to_string).collect()
}

fn parse_local(text: &str, current: &LocationContext) -> Result<LocationTarget, String> {
    if has_scheme(text, "file://") {
        let decoded = decode_file_url_path(&text["file://".len()..]);
        let mut rest = decoded.as_str();
        if let Some(after) = rest.strip_prefix('/') {
            if after.as_bytes().first().is_some_and(u8::is_ascii_alphabetic) && after.as_bytes().get(1) == Some(&b':') {
                rest = after;
            }
        }
        return if rest.starts_with('/') || is_windows_path(rest) { Ok(local_target(&split_local(rest))) } else { Err("Use file:///absolute/path".into()) };
    }
    if is_home_path(text) {
        if current.home.is_empty() {
            return Err("The home directory is not known".into());
        }
        let mut parts = split_local(&current.home);
        parts.extend(split_any(&text[1..]));
        return Ok(local_target(&parts));
    }
    if text.starts_with('/') || is_windows_path(text) {
        return Ok(local_target(&split_local(text)));
    }
    let base = if current.source.as_ref().is_some_and(PanelSource::is_bucket) {
        ""
    } else if current.path.is_empty() {
        &current.home
    } else {
        &current.path
    };
    let mut parts = split_local(base);
    parts.extend(if is_windows_path(base) { split_any(text) } else { text.split('/').map(str::to_string).collect() });
    Ok(local_target(&parts))
}

fn parse_server(text: &str, current: &LocationContext, bucket: &str) -> LocationTarget {
    let base: Vec<&str> = if text.starts_with('/') { Vec::new() } else { current.path.split('/').collect() };
    let parts: Vec<&str> = base.into_iter().chain(text.split('/')).collect();
    bucket_target(bucket, &parts)
}

fn parse_s3_url(text: &str, current: &LocationContext) -> Result<LocationTarget, String> {
    if !current.has_profile {
        return Err("No active profile: choose a profile before opening an s3:// location".into());
    }
    let mut parts = text["s3://".len()..].split('/');
    let bucket = parts.next().unwrap_or("");
    if bucket.is_empty() {
        return Err("Missing bucket name after s3://".into());
    }
    if !current.buckets.iter().any(|known| known == bucket) {
        return Err(format!("Bucket \"{bucket}\" is not in this profile's bucket list"));
    }
    let rest: Vec<&str> = parts.collect();
    Ok(bucket_target(bucket, &rest))
}

pub fn parse_location(input: &str, current: &LocationContext) -> Result<Parsed, String> {
    let text = cleaned(input);
    if text.is_empty() {
        return Err("Type a path".into());
    }
    if text.chars().any(|ch| ch <= '\u{1f}' || ch == '\u{7f}') {
        return Err("Invalid character in the path".into());
    }
    let in_bucket = match &current.source {
        Some(PanelSource::Bucket(bucket)) => Some(bucket.as_str()),
        _ => None,
    };
    let goes_local = has_scheme(text, "file://") || is_home_path(text) || is_windows_path(text);
    let target = if has_scheme(text, "s3://") {
        parse_s3_url(text, current)?
    } else if goes_local || in_bucket.is_none() {
        parse_local(text, current)?
    } else {
        parse_server(text, current, in_bucket.unwrap_or_default())
    };
    let switched = target.source.is_bucket() != in_bucket.is_some();
    Ok(Parsed { target, switched })
}

#[cfg(test)]
#[path = "parse_location_tests.rs"]
mod tests;
