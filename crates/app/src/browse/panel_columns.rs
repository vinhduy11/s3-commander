//! Pure rules of the resizable panel columns (Ext, Size, Date; Name takes the rest). Each panel has
//! its own widths. Persisted through `PrefsStore`; stored garbage falls back per field.

use super::prefs_store::PrefsStore;
use super::types::Side;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColumnKey {
    Ext,
    Size,
    Date,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColumnWidths {
    pub ext: f64,
    pub size: f64,
    pub date: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PanelColumns {
    pub left: ColumnWidths,
    pub right: ColumnWidths,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limits {
    pub min: f64,
    pub max: f64,
    pub def: f64,
}

pub const COLUMN_KEYS: [ColumnKey; 3] = [ColumnKey::Ext, ColumnKey::Size, ColumnKey::Date];
pub const COLUMNS_KEY: &str = "s3c.panel-columns.v1";
pub const STEP_PX: f64 = 8.0;
pub const BIG_STEP_PX: f64 = 32.0;
/// Name never gets less than this while the other columns can still shrink.
pub const NAME_MIN_PX: f64 = 96.0;
/// Panels this narrow or narrower hide the Date column.
pub const HIDE_DATE_PX: f64 = 420.0;
// row chrome: list margin 2x4 + row padding 2x8 + header/scrollbar match; one 8 px gap per column after Name
const CHROME_PX: f64 = 34.0;
const GAP_PX: f64 = 8.0;

/// min: `<DIR>`, "1023.99 GB" and "2026-11-26 14:30" fit in the 12 px mono font.
pub fn column_limits(col: ColumnKey) -> Limits {
    match col {
        ColumnKey::Ext => Limits { min: 48.0, max: 160.0, def: 56.0 },
        ColumnKey::Size => Limits { min: 80.0, max: 200.0, def: 84.0 },
        ColumnKey::Date => Limits { min: 120.0, max: 220.0, def: 124.0 },
    }
}

impl ColumnWidths {
    pub fn get(&self, col: ColumnKey) -> f64 {
        match col {
            ColumnKey::Ext => self.ext,
            ColumnKey::Size => self.size,
            ColumnKey::Date => self.date,
        }
    }

    pub fn set(&mut self, col: ColumnKey, px: f64) {
        match col {
            ColumnKey::Ext => self.ext = px,
            ColumnKey::Size => self.size = px,
            ColumnKey::Date => self.date = px,
        }
    }
}

impl PanelColumns {
    pub fn side(&self, side: Side) -> &ColumnWidths {
        if side == Side::Left { &self.left } else { &self.right }
    }

    pub fn side_mut(&mut self, side: Side) -> &mut ColumnWidths {
        if side == Side::Left { &mut self.left } else { &mut self.right }
    }
}

pub fn default_widths() -> ColumnWidths {
    ColumnWidths { ext: column_limits(ColumnKey::Ext).def, size: column_limits(ColumnKey::Size).def, date: column_limits(ColumnKey::Date).def }
}

pub fn clamp_width(col: ColumnKey, px: f64) -> f64 {
    let Limits { min, max, def } = column_limits(col);
    if px.is_finite() { px.round().max(min).min(max) } else { def }
}

pub fn step_width(col: ColumnKey, px: f64, delta_px: f64) -> f64 {
    clamp_width(col, px + delta_px)
}

pub fn reset_width(col: ColumnKey) -> f64 {
    column_limits(col).def
}

/// Widths to show in a panel `panel_px` wide (0 = unknown, no fitting). Date is dropped from the
/// budget when the panel is narrow (it is hidden). Shrinks Date, then Size, then Ext, never below
/// a minimum, so Name keeps `NAME_MIN_PX` where possible. The user's widths are never changed.
pub fn fit_widths(widths: ColumnWidths, panel_px: f64) -> ColumnWidths {
    if panel_px <= 0.0 {
        return widths;
    }
    let shown: &[ColumnKey] = if panel_px <= HIDE_DATE_PX { &COLUMN_KEYS[..2] } else { &COLUMN_KEYS };
    let mut excess = shown.iter().map(|&col| widths.get(col)).sum::<f64>() - (panel_px - CHROME_PX - GAP_PX * shown.len() as f64 - NAME_MIN_PX);
    let mut fit = widths;
    for &col in shown.iter().rev() {
        if excess <= 0.0 {
            break;
        }
        let cut = excess.min(fit.get(col) - column_limits(col).min);
        fit.set(col, fit.get(col) - cut);
        excess -= cut;
    }
    fit
}

fn field(value: Option<&serde_json::Value>, col: ColumnKey) -> f64 {
    value.and_then(serde_json::Value::as_f64).map_or(column_limits(col).def, |px| clamp_width(col, px))
}

fn parse_side(value: Option<&serde_json::Value>) -> ColumnWidths {
    let object = value.and_then(serde_json::Value::as_object);
    let get = |name: &str| object.and_then(|object| object.get(name));
    ColumnWidths { ext: field(get("ext"), ColumnKey::Ext), size: field(get("size"), ColumnKey::Size), date: field(get("date"), ColumnKey::Date) }
}

pub fn load_columns(store: &dyn PrefsStore) -> PanelColumns {
    let parsed: Option<serde_json::Value> = store.read(COLUMNS_KEY).and_then(|raw| serde_json::from_str(&raw).ok());
    let object = parsed.as_ref().and_then(serde_json::Value::as_object);
    PanelColumns { left: parse_side(object.and_then(|object| object.get("left"))), right: parse_side(object.and_then(|object| object.get("right"))) }
}

pub fn save_columns(store: &dyn PrefsStore, columns: &PanelColumns) {
    let side = |widths: &ColumnWidths| serde_json::json!({ "ext": widths.ext as i64, "size": widths.size as i64, "date": widths.date as i64 });
    let value = serde_json::json!({ "left": side(&columns.left), "right": side(&columns.right) });
    let _ = store.write(COLUMNS_KEY, &value.to_string()); // storage unavailable: the widths just do not persist
}

#[cfg(test)]
#[path = "panel_columns_tests.rs"]
mod tests;
