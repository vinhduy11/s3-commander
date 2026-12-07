//! "Go to path": parse what the user typed, navigate through the loader, and report a readable
//! error instead of leaving the panel half-moved. The footer error of the panel is not used here:
//! the path field shows the message under itself.

use super::browse_store::BrowseStore;
use super::location_memory::{PanelKind, push_recent};
use super::navigation::same_source;
use super::panel_state::PanelState;
use super::parse_location::{LocationContext, parse_location};
use super::types::{PanelSource, Side};

fn kind_of(state: &super::browse_state::BrowseState, side: Side) -> PanelKind {
    if state.panel(side).source.as_ref().is_some_and(PanelSource::is_bucket) { PanelKind::Server } else { PanelKind::Local }
}

impl BrowseStore {
    /// The home directory, asked once it is known; "" when the OS does not tell (`~` then reports that).
    async fn home_directory(&self) -> String {
        let known = self.core().home.clone();
        if !known.is_empty() {
            return known;
        }
        match self.inner.api.home_dir().await {
            Ok(home) => {
                self.core().home = home.clone();
                home
            }
            Err(_) => String::new(),
        }
    }

    /// Recent locations offered under the path field of `side`: the panel kind's list, newest first.
    pub fn recents_for(&self, side: Side) -> Vec<String> {
        let mut guard = self.core();
        let core = &mut *guard;
        let kind = kind_of(&core.state, side);
        core.saver.memory().memory().recents.get(kind).clone()
    }

    fn remember_recent(&self, side: Side) {
        let (kind, entry) = self.read(|state| {
            let panel = state.panel(side);
            let entry = match &panel.source {
                Some(PanelSource::Bucket(bucket)) => format!("s3://{bucket}/{}", panel.path),
                _ => panel.path.clone(),
            };
            (kind_of(state, side), entry)
        });
        self.remember(|mut before| {
            let list = if kind == PanelKind::Local { &mut before.recents.local } else { &mut before.recents.server };
            *list = push_recent(list, &entry);
            before
        });
    }

    /// Go to what the user typed. Returns "" on success, otherwise the message to show; on failure the old location stays.
    pub async fn go_to_location(&self, side: Side, input: &str) -> String {
        let home = self.home_directory().await;
        let (before, context) = self.read(|state| {
            let panel = state.panel(side).clone();
            let context = LocationContext { source: panel.source.clone(), path: panel.path.clone(), home, buckets: state.buckets.clone(), has_profile: state.profile_id.is_some() };
            (panel, context)
        });
        let parsed = match parse_location(input, &context) {
            Ok(parsed) => parsed,
            Err(message) => return message,
        };
        let target = parsed.target;
        let keeps_source = same_source(before.source.as_ref(), Some(&target.source));
        if keeps_source {
            self.open_path(side, &target.path, None).await;
        } else {
            self.open_location(side, target.source.clone(), &target.path).await;
        }
        let error = self.read(|state| state.panel(side).error.clone());
        if !error.is_empty() {
            // The loader put the error in the footer; move it under the field and put the old location back.
            if keeps_source {
                self.update(|state| state.set_error(side, ""));
            } else {
                self.update(|state| *state.panel_mut(side) = PanelState { loading: false, ..before });
            }
            return error;
        }
        self.remember_recent(side);
        if parsed.switched {
            let name = if target.source.is_bucket() { "Server" } else { "Local" };
            self.update(|state| state.set_notice(side, &format!("Switched to the {name} panel")));
        }
        String::new()
    }
}

#[cfg(test)]
#[path = "go_to_flow_tests.rs"]
mod tests;
