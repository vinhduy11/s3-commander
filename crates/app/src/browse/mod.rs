//! Logic and state of the dual-pane browser, ported from the former React frontend. No GPUI types: the phase 3b
//! views read `BrowseStore` and call its actions. Everything else here is pure and tested on its own.
#![allow(dead_code)] // consumed by the phase 3b views

pub mod app_state_api;
pub mod browse_api;
pub mod browse_state;
pub mod browse_store;
pub mod context_menu;
pub mod drag_drop;
pub mod drag_drop_logic;
pub mod drop_locations;
#[cfg(test)]
pub(crate) mod fake_api;
pub mod go_to_flow;
pub mod last_location;
pub mod local_path;
pub mod location_memory;
pub mod navigation;
pub mod ops_targets;
pub mod os_drop;
pub mod panel_columns;
pub mod panel_loader;
pub mod panel_split;
pub mod panel_state;
pub mod parse_location;
pub mod prefs_store;
pub mod reload_state;
pub mod reload_triggers;
pub mod rubber_band;
pub mod selection;
pub mod sort;
pub mod types;
