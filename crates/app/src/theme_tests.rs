use super::*;

/// `fg` at `alpha` over `bg`, both 0xRRGGBB.
fn blend(fg: u32, bg: u32, alpha: f32) -> u32 {
    [16, 8, 0].into_iter().map(|shift| ((((fg >> shift) & 0xff) as f32 * alpha + ((bg >> shift) & 0xff) as f32 * (1. - alpha)).round() as u32) << shift).sum()
}

/// Text colour / background pairs the UI really draws: (name, foreground, background).
fn pairs(p: &Palette) -> Vec<(&'static str, u32, u32)> {
    vec![
        ("fg on bg", p.fg, p.bg),
        ("fg on surface", p.fg, p.surface),
        ("fg on surface_2", p.fg, p.surface_2),
        ("muted on surface", p.muted, p.surface),
        ("muted on bg", p.muted, p.bg),
        ("accent on surface", p.accent, p.surface),
        ("accent_fg on accent", p.accent_fg, p.accent),
        ("accent on accent_soft", p.accent, p.accent_soft),
        ("danger on surface", p.danger, p.surface),
        ("danger on danger_soft", p.danger, p.danger_soft),
        ("accent_fg on danger", p.accent_fg, p.danger),
        ("warn on warn_soft", p.warn, p.warn_soft),
        ("ok on surface", p.ok, p.surface),
        ("mark on surface", p.mark, p.surface),
        ("mark on surface_2", p.mark, p.surface_2),
        ("fg on cursor_off", p.fg, p.cursor_off),
        // Marked rows: `mark` text on the row fill (14% mark over surface, see `panel_view::rows_for`), and the
        // same text on the cursor fills (active panel: accent_soft, inactive panel: cursor_off).
        ("mark on marked-row fill", p.mark, blend(p.mark, p.surface, 0.14)),
        ("mark on accent_soft", p.mark, p.accent_soft),
        ("mark on cursor_off", p.mark, p.cursor_off),
        ("fg on accent_soft", p.fg, p.accent_soft),
        ("muted on cursor_off", p.muted, p.cursor_off),
        ("muted on accent_soft", p.muted, p.accent_soft),
        // Dialogs, queue and drag cues (phase 4b).
        ("muted on surface_2", p.muted, p.surface_2),
        ("danger on surface_2", p.danger, p.surface_2),
        ("fg on warn_soft", p.fg, p.warn_soft),
        ("fg on danger_soft", p.fg, p.danger_soft),
        ("mark on warn_soft", p.mark, p.warn_soft),
    ]
}

#[test]
fn every_queue_state_pill_meets_aa_contrast() {
    use s3_commander_core::transfer_job::JobState::*;
    for (mode, p) in [("light", &LIGHT), ("dark", &DARK)] {
        for state in [Queued, Running, Done, Failed, Cancelling, Cancelled] {
            let (fg, bg) = crate::browser::queue_view::pill(state, p);
            assert!(contrast(fg, bg) >= 4.5, "{mode}: {state:?} pill = {:.2}", contrast(fg, bg));
        }
    }
}

#[test]
fn text_pairs_meet_aa_contrast_in_both_modes() {
    let mut failures = Vec::new();
    for (mode, p) in [("light", &LIGHT), ("dark", &DARK)] {
        for (name, fg, bg) in pairs(p) {
            let ratio = contrast(fg, bg);
            if ratio < 4.5 {
                failures.push(format!("{mode}: {name} = {ratio:.2}"));
            }
        }
    }
    assert!(failures.is_empty(), "below 4.5:1: {failures:?}");
}

#[test]
fn marked_and_muted_text_pass_with_a_margin() {
    // 4.5 is the AA floor; these two are drawn on tinted fills, so keep a margin against rounding of the blend.
    for (mode, p) in [("light", &LIGHT), ("dark", &DARK)] {
        for (name, fg, bg) in pairs(p).into_iter().filter(|(name, ..)| name.starts_with("mark on") || name.starts_with("muted on")) {
            assert!(contrast(fg, bg) >= 4.7, "{mode}: {name} = {:.2}", contrast(fg, bg));
        }
    }
}

#[test]
fn every_token_differs_between_light_and_dark_where_it_must() {
    // Neutral surfaces and text must flip; a palette copy-pasted into both modes would not.
    for (name, l, d) in [("bg", LIGHT.bg, DARK.bg), ("surface", LIGHT.surface, DARK.surface), ("fg", LIGHT.fg, DARK.fg), ("line", LIGHT.line, DARK.line), ("accent", LIGHT.accent, DARK.accent), ("shadow", LIGHT.shadow, DARK.shadow)] {
        assert_ne!(l, d, "{name} is identical in light and dark");
    }
    assert!(contrast(LIGHT.fg, LIGHT.bg) > 4.5 && contrast(DARK.fg, DARK.bg) > 4.5);
}

#[test]
fn tokens_match_tokens_css() {
    let css = include_str!("../assets/tokens.css");
    let hex = |p: &Palette| {
        [("bg", p.bg), ("surface", p.surface), ("surface-2", p.surface_2), ("surface-3", p.surface_3), ("line", p.line), ("line-soft", p.line_soft), ("fg", p.fg), ("muted", p.muted), ("accent", p.accent), ("accent-fg", p.accent_fg), ("accent-soft", p.accent_soft), ("ok", p.ok), ("danger", p.danger), ("danger-soft", p.danger_soft), ("warn", p.warn), ("warn-soft", p.warn_soft), ("icon-dir", p.icon_dir), ("icon-file", p.icon_file), ("icon-image", p.icon_image), ("icon-archive", p.icon_archive), ("icon-code", p.icon_code), ("icon-media", p.icon_media), ("icon-doc", p.icon_doc), ("mark", p.mark), ("cursor-off", p.cursor_off)]
    };
    let (light_css, dark_css) = css.split_once("@media (prefers-color-scheme: dark)").expect("dark block");
    for (css, p) in [(light_css, &LIGHT), (dark_css, &DARK)] {
        for (name, value) in hex(p) {
            let wanted = format!("--{name}: #{value:06x};");
            assert!(css.contains(&wanted), "tokens.css lacks `{wanted}`");
        }
    }
}

#[test]
fn contrast_of_black_on_white_is_21() {
    assert!((contrast(0x000000, 0xffffff) - 21.).abs() < 0.01);
}
