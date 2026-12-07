//! Pure rules of the divider between the two panels: the split is the left panel's share of the
//! free width (container minus the splitter). Persisted through `PrefsStore`; storage can fail and
//! then the split just does not persist.

use super::prefs_store::PrefsStore;

pub const SPLITTER_PX: f64 = 8.0;
pub const MIN_PANEL_PX: f64 = 240.0;
pub const MIN_RATIO: f64 = 0.2;
pub const MAX_RATIO: f64 = 0.8;
pub const DEFAULT_RATIO: f64 = 0.5;
pub const SPLIT_KEY: &str = "s3c.panel-split.v1";

/// Allowed ratio range for a free width in px (0 = unknown: only the 0.2..0.8 range applies).
fn bounds(free_px: f64) -> (f64, f64) {
    let low = if free_px > 0.0 { MIN_RATIO.max(MIN_PANEL_PX / free_px) } else { MIN_RATIO };
    if low >= 0.5 { (0.5, 0.5) } else { (low, MAX_RATIO.min(1.0 - low)) }
}

pub fn clamp_ratio(ratio: f64, free_px: f64) -> f64 {
    if !ratio.is_finite() {
        return DEFAULT_RATIO;
    }
    let (low, high) = bounds(free_px);
    ratio.max(low).min(high)
}

pub fn step_ratio(ratio: f64, delta_px: f64, free_px: f64) -> f64 {
    clamp_ratio(ratio + delta_px / free_px, free_px)
}

/// Ratio that puts the splitter's centre under pointer `x`; the grid starts at `grid_left` and is `grid_width` wide.
pub fn ratio_from_pointer(x: f64, grid_left: f64, grid_width: f64) -> f64 {
    let free = grid_width - SPLITTER_PX;
    clamp_ratio((x - grid_left - SPLITTER_PX / 2.0) / free, free)
}

pub fn load_split(store: &dyn PrefsStore) -> f64 {
    match store.read(SPLIT_KEY).map(|raw| raw.trim().to_string()) {
        Some(raw) if !raw.is_empty() => clamp_ratio(raw.parse().unwrap_or(f64::NAN), 0.0),
        _ => DEFAULT_RATIO,
    }
}

pub fn save_split(store: &dyn PrefsStore, ratio: f64) {
    let _ = store.write(SPLIT_KEY, &ratio.to_string()); // storage unavailable: the split just does not persist
}

#[cfg(test)]
#[path = "panel_split_tests.rs"]
mod tests;
