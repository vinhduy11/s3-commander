//! Reload a panel's listing (reusing `open_path`) and keep the cursor row, or focus `focus_name`
//! (`panel_refresh.ts`; the cursor is kept by name, not by index).

use crate::browse::browse_store::BrowseStore;
use crate::browse::types::Side;

pub async fn refresh_panel(store: &BrowseStore, side: Side, focus_name: Option<&str>) {
    let (path, cursor, cursor_name) = store.read(|state| {
        let panel = state.panel(side);
        (panel.path.clone(), panel.cursor, panel.row_name(panel.cursor).map(str::to_string))
    });
    store.open_path(side, &path, focus_name).await;
    if focus_name.is_none() {
        // The cursor follows its row by name (the listing may have shifted); the old index when the row is gone.
        store.update(|state| {
            let target = cursor_name.and_then(|name| state.panel(side).row_index_of(&name)).unwrap_or(cursor);
            state.set_cursor(side, target as i64);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browse::fake_api::{listing, rig};
    use crate::browse::panel_state::PanelState;
    use crate::browse::types::{PanelEntry, PanelSource};

    fn file(name: &str) -> PanelEntry {
        PanelEntry::file(name, 1, Some(1))
    }

    async fn refreshed_cursor(listed: Vec<PanelEntry>) -> usize {
        let rig = rig();
        rig.store.update(|state| {
            state.left = PanelState { source: Some(PanelSource::Local), path: "/home/me".into(), entries: vec![file("a.txt"), file("b.txt"), file("c.txt")], cursor: 2, ..PanelState::empty() };
        });
        rig.api.local.answer(move |_| Ok(listing("/home/me", listed.clone())));
        refresh_panel(&rig.store, Side::Left, None).await;
        rig.store.read(|state| state.left.cursor)
    }

    #[tokio::test]
    async fn the_cursor_follows_its_row_by_name_when_the_listing_shifts() {
        // rows: "..", 0-new.txt, a.txt, b.txt, c.txt: b.txt moved from row 2 to row 3
        assert_eq!(refreshed_cursor(vec![file("0-new.txt"), file("a.txt"), file("b.txt"), file("c.txt")]).await, 3);
    }

    #[tokio::test]
    async fn the_cursor_keeps_its_index_when_the_row_is_gone() {
        assert_eq!(refreshed_cursor(vec![file("a.txt"), file("c.txt")]).await, 2);
    }
}
