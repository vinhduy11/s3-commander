//! Pure helpers over operation locations (a local directory or a bucket prefix) for the drop rules
//!.

use s3_commander_core::transfer_plan::Location;

use super::local_path::{is_local_root, join_local};

/// The folder `name` inside a directory location.
pub fn child_location(location: &Location, name: &str) -> Location {
    match location {
        Location::Bucket { bucket, prefix } => Location::Bucket { bucket: bucket.clone(), prefix: format!("{prefix}{name}/") },
        Location::Local { path } => Location::Local { path: join_local(path, name) },
    }
}

fn trim_slash(path: &str) -> &str {
    if is_local_root(path) { path } else { path.trim_end_matches(['\\', '/']) }
}

pub fn same_location(first: &Location, second: &Location) -> bool {
    match (first, second) {
        (Location::Bucket { bucket: a, prefix: pa }, Location::Bucket { bucket: b, prefix: pb }) => a == b && pa == pb,
        (Location::Local { path: a }, Location::Local { path: b }) => trim_slash(a) == trim_slash(b),
        _ => false,
    }
}

/// True when `dest` is the folder `name` of `source`, or somewhere below it.
pub fn is_inside(source: &Location, name: &str, dest: &Location) -> bool {
    match (child_location(source, name), dest) {
        (Location::Bucket { bucket, prefix }, Location::Bucket { bucket: dest_bucket, prefix: dest_prefix }) => bucket == *dest_bucket && dest_prefix.starts_with(&prefix),
        (Location::Local { path }, Location::Local { path: dest_path }) => *dest_path == path || dest_path.starts_with(&join_local(&path, "")),
        _ => false,
    }
}

#[cfg(test)]
#[path = "drop_locations_tests.rs"]
mod tests;
