//! Design tokens (`assets/tokens.css`) as GPUI colours for light and dark, plus the
//! scales (type, spacing, radius) and the mapping onto gpui-component's `Theme`, so its Input,
//! Button and Checkbox use the same colours, radii and font. Pure data: tests check the table.

use gpui::{App, Hsla, Rgba, Window, px, rgb, rgba};
use gpui_component::theme::{Theme, ThemeMode};

/// One palette (`--bg` ... `--icon-doc` in tokens.css), as 0xRRGGBB.
#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: u32,
    pub surface: u32,
    pub surface_2: u32,
    pub surface_3: u32,
    pub line: u32,
    pub line_soft: u32,
    pub fg: u32,
    pub muted: u32,
    pub accent: u32,
    pub accent_fg: u32,
    pub accent_soft: u32,
    pub ok: u32,
    pub danger: u32,
    pub danger_soft: u32,
    pub warn: u32,
    pub warn_soft: u32,
    pub icon_dir: u32,
    pub icon_file: u32,
    pub icon_image: u32,
    pub icon_archive: u32,
    pub icon_code: u32,
    pub icon_media: u32,
    pub icon_doc: u32,
    /// `--mark` (marked rows) and `--cursor-off` (cursor row of the inactive panel).
    pub mark: u32,
    pub cursor_off: u32,
    /// `--shadow` / `--shadow-modal` key colour, 0xRRGGBBAA (the strongest layer).
    pub shadow: u32,
}

pub const LIGHT: Palette = Palette {
    bg: 0xf2f3f6, surface: 0xffffff, surface_2: 0xf6f7f9, surface_3: 0xe9ebf0, line: 0xd9dce3, line_soft: 0xeceef2,
    fg: 0x1b1d24, muted: 0x5f6572, accent: 0x4450d6, accent_fg: 0xffffff, accent_soft: 0xe4e7fc,
    ok: 0x1a7f46, danger: 0xc4261d, danger_soft: 0xfdecea, warn: 0x9a5b00, warn_soft: 0xfff4dc,
    icon_dir: 0x3b8bf0, icon_file: 0x8a90a0, icon_image: 0x8b5cf6, icon_archive: 0xd97706, icon_code: 0x0f9d8a, icon_media: 0xdb2777, icon_doc: 0x2f6fd6,
    mark: 0xb03a0a, cursor_off: 0xe8eaf0,
    shadow: 0x14182847,
};

pub const DARK: Palette = Palette {
    bg: 0x131417, surface: 0x1c1d22, surface_2: 0x212329, surface_3: 0x2a2c34, line: 0x34363f, line_soft: 0x26282f,
    fg: 0xe8e9ee, muted: 0x9a9eab, accent: 0x8d96ff, accent_fg: 0x11122b, accent_soft: 0x2b2f57,
    ok: 0x5fd08a, danger: 0xff8a80, danger_soft: 0x3a1f1f, warn: 0xf5b84a, warn_soft: 0x3a2f14,
    icon_dir: 0x5aa2ff, icon_file: 0x8d93a3, icon_image: 0xb79cff, icon_archive: 0xf5a742, icon_code: 0x3fd0b8, icon_media: 0xf472b6, icon_doc: 0x7aa7f2,
    mark: 0xfb923c, cursor_off: 0x272a32,
    shadow: 0x000000a6,
};

/// `--text-*` (px) and `--sp-*`, `--radius*` scales.
pub mod scale {
    pub const TEXT_XS: f32 = 11.;
    pub const TEXT_SM: f32 = 12.;
    pub const TEXT_MD: f32 = 13.;
    pub const TEXT_LG: f32 = 15.;
    pub const TEXT_XL: f32 = 22.;
    pub const SP_1: f32 = 4.;
    pub const SP_2: f32 = 8.;
    pub const SP_3: f32 = 12.;
    pub const SP_4: f32 = 16.;
    pub const SP_5: f32 = 24.;
    pub const SP_6: f32 = 32.;
    pub const RADIUS: f32 = 6.;
    pub const RADIUS_LG: f32 = 12.;
    pub const CONTROL_H: f32 = 28.;
}

pub const FONT_UI: &str = ".SystemUIFont";
pub const FONT_MONO: &str = if cfg!(target_os = "macos") { "Menlo" } else if cfg!(target_os = "windows") { "Consolas" } else { "DejaVu Sans Mono" };

pub fn palette(dark: bool) -> &'static Palette {
    if dark { &DARK } else { &LIGHT }
}

pub fn color(hex: u32) -> Hsla {
    rgb(hex).into()
}

/// Palette of the active gpui-component theme.
pub fn current(cx: &App) -> &'static Palette {
    palette(cx.global::<Theme>().is_dark())
}

/// Soft drop shadow colour (`--shadow`).
pub fn shadow_color(cx: &App) -> Hsla {
    Rgba::from(rgba(current(cx).shadow)).into()
}

/// Brighter accent for hover, like `filter: brightness(1.1)`.
fn brighter(hex: u32) -> Hsla {
    let mut c = color(hex);
    c.l = (c.l * 1.1).min(1.);
    c
}

fn darker(hex: u32) -> Hsla {
    let mut c = color(hex);
    c.l *= 0.9;
    c
}

/// Switches gpui-component to `mode` and then overrides its colours, radii and fonts with the tokens.
pub fn apply(mode: ThemeMode, window: Option<&mut Window>, cx: &mut App) {
    Theme::change(mode, None, cx);
    let p = palette(mode.is_dark());
    let theme = Theme::global_mut(cx);
    theme.font_family = FONT_UI.into();
    theme.mono_font_family = FONT_MONO.into();
    theme.font_size = px(scale::TEXT_MD);
    theme.mono_font_size = px(scale::TEXT_SM);
    theme.radius = px(scale::RADIUS);
    theme.radius_lg = px(scale::RADIUS_LG);
    theme.shadow = true;
    let c = &mut theme.colors;
    c.background = color(p.bg);
    c.foreground = color(p.fg);
    c.border = color(p.line);
    c.input = color(p.line);
    c.muted = color(p.surface_3);
    c.muted_foreground = color(p.muted);
    c.popover = color(p.surface);
    c.popover_foreground = color(p.fg);
    c.primary = color(p.accent);
    c.primary_foreground = color(p.accent_fg);
    c.primary_hover = brighter(p.accent);
    c.primary_active = darker(p.accent);
    c.secondary = color(p.surface);
    c.secondary_foreground = color(p.fg);
    c.secondary_hover = color(p.surface_3);
    c.secondary_active = color(p.line);
    c.accent = color(p.accent_soft);
    c.accent_foreground = color(p.fg);
    c.danger = color(p.danger);
    c.danger_foreground = color(p.accent_fg);
    c.danger_hover = brighter(p.danger);
    c.danger_active = darker(p.danger);
    c.success = color(p.ok);
    c.warning = color(p.warn);
    c.ring = color(p.accent);
    c.link = color(p.accent);
    c.selection = color(p.accent_soft);
    c.caret = color(p.fg);
    c.list = color(p.surface);
    c.list_even = color(p.surface);
    c.list_hover = color(p.surface_2);
    c.list_active = color(p.accent_soft);
    c.list_active_border = color(p.accent);
    c.list_head = color(p.surface);
    c.scrollbar = Hsla::transparent_black();
    c.scrollbar_thumb = color(p.line);
    c.scrollbar_thumb_hover = color(p.muted);
    c.title_bar = color(p.surface);
    c.title_bar_border = color(p.line);
    c.window_border = color(p.line);
    c.overlay = if mode.is_dark() { Rgba::from(rgba(0x0000008c)).into() } else { Rgba::from(rgba(0x14182861)).into() };
    if let Some(window) = window {
        window.refresh();
    }
}

/// Follows the OS appearance now and whenever it changes.
pub fn follow_system(window: &mut Window, cx: &mut App) {
    apply(ThemeMode::from(window.appearance()), Some(window), cx);
    window
        .observe_window_appearance(|window, cx| apply(ThemeMode::from(window.appearance()), None, cx))
        .detach();
}

/// WCAG relative luminance contrast of two 0xRRGGBB colours.
#[cfg(test)]
pub fn contrast(a: u32, b: u32) -> f32 {
    fn lum(hex: u32) -> f32 {
        let channel = |shift: u32| {
            let v = ((hex >> shift) & 0xff) as f32 / 255.;
            if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
    }
    let (hi, lo) = (lum(a).max(lum(b)), lum(a).min(lum(b)));
    (hi + 0.05) / (lo + 0.05)
}

#[cfg(test)]
#[path = "theme_tests.rs"]
mod tests;
