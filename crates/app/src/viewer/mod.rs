//! Viewer and editor logic and state without GPUI types (phase 5a): F3 View, F4 Edit, Enter on a file.
//! The phase 5b views draw `ViewerStore` and call `ViewerFlow`; see `viewer_flow` for the public API.
#![allow(dead_code)]

pub mod csv;
pub mod json_tools;
pub mod text_kind;
pub mod viewer_api;
pub mod viewer_store;
pub mod viewer_text;
pub mod viewer_flow;
