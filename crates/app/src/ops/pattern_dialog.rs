//! "Select by pattern" / "Deselect by pattern" (`pattern_dialog.tsx`): a glob (`*`, `?`) over the full
//! names of the panel's rows, with the match count shown before it applies. The pattern text itself is
//! the view's input; `OpsFlow::pattern_preview` and `OpsFlow::apply_pattern` do the rest.

use crate::browse::browse_state::PatternMode;
use crate::browse::panel_state::PanelState;
use crate::browse::selection::match_names;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PatternPreview {
    pub matched: usize,
    pub total: usize,
}

impl PatternPreview {
    /// "3 of 6 match".
    pub fn text(self) -> String {
        format!("{} of {} match", self.matched, self.total)
    }

    /// The Select / Deselect button is enabled only when something matches.
    pub fn can_apply(self) -> bool {
        self.matched > 0
    }
}

pub fn pattern_preview(panel: &PanelState, pattern: &str) -> PatternPreview {
    let names: Vec<String> = panel.entries.iter().map(|entry| entry.name.clone()).collect();
    PatternPreview { matched: match_names(&names, pattern).len(), total: names.len() }
}

pub fn pattern_title(mode: PatternMode) -> &'static str {
    match mode {
        PatternMode::Select => "Select by pattern",
        PatternMode::Deselect => "Deselect by pattern",
    }
}

pub fn pattern_button(mode: PatternMode) -> &'static str {
    match mode {
        PatternMode::Select => "Select",
        PatternMode::Deselect => "Deselect",
    }
}

#[cfg(test)]
#[path = "pattern_dialog_tests.rs"]
mod tests;
