use super::*;

fn open(change: impl FnOnce(&mut ViewerSession)) -> ViewerSession {
    let mut session = ViewerSession {
        side: Side::Left,
        profile_id: Some("p1".into()),
        name: "notes.txt".into(),
        kind: FileKind::Text,
        mode: ViewerMode::Edit,
        source: ViewerSource::Local { path: "/home/me/notes.txt".into() },
        stamp: "1:1".into(),
        bom: false,
        line_ending: LineEnding::Lf,
        saved_text: "saved".into(),
        text: "saved".into(),
        view: ViewerView::Text,
        delimiter: Delimiter::Comma,
        header_row: true,
        wrap: false,
        saving: false,
        guard: None,
        close_after_save: false,
        error: String::new(),
    };
    change(&mut session);
    session
}

fn store_with(session: ViewerSession) -> ViewerStore {
    let store = ViewerStore::default();
    store.set_session(Some(session));
    store
}

#[test]
fn lock_keeps_a_session_with_unsaved_edits_text_intact() {
    let store = store_with(open(|s| s.text = "edited but not saved".into()));
    store.keep_unsaved_for_lock();
    let session = store.session().unwrap();
    assert_eq!(session.text, "edited but not saved");
    assert_eq!(session.saved_text, "saved");
}

#[test]
fn lock_drops_a_clean_session_nothing_to_lose_nothing_stays_in_memory() {
    let store = store_with(open(|_| {}));
    store.keep_unsaved_for_lock();
    assert!(store.session().is_none());
}

#[test]
fn lock_clears_transient_state_so_it_reopens_as_a_plain_editor_not_mid_save_or_mid_question() {
    let store = store_with(open(|s| {
        s.text = "x".into();
        s.saving = true;
        s.guard = Some(ViewerGuard::Conflict);
        s.close_after_save = true;
        s.error = "boom".into();
    }));
    store.keep_unsaved_for_lock();
    let session = store.session().unwrap();
    assert_eq!((session.guard, session.close_after_save, session.error.as_str()), (None, false, ""));
    assert!(session.saving, "a save in flight keeps writing: a second one must not start next to it");
}

#[test]
fn lock_does_nothing_when_no_viewer_is_open() {
    let store = ViewerStore::default();
    store.keep_unsaved_for_lock();
    assert!(store.session().is_none());
}

#[test]
fn on_lock_moves_the_epoch_so_an_open_in_flight_can_be_dropped() {
    let store = ViewerStore::default();
    let before = store.epoch();
    store.on_lock();
    assert_eq!(store.epoch(), before + 1);
}

#[test]
fn patch_changes_the_open_session_and_tells_the_listener_only_then() {
    let store = ViewerStore::default();
    assert_eq!(store.patch(|s| s.wrap = true), None);
    assert_eq!(store.version(), 0, "nothing open, nothing changed");
    store.set_session(Some(open(|_| {})));
    let version = store.version();
    assert_eq!(store.patch(|s| s.wrap = true), Some(()));
    assert_eq!(store.version(), version + 1);
    assert!(store.session().unwrap().wrap);
}

#[test]
fn a_session_is_dirty_only_while_the_text_differs_from_the_saved_text() {
    let mut session = open(|_| {});
    assert!(!session.is_dirty());
    session.text = "two".into();
    assert!(session.is_dirty());
    session.text = "saved".into();
    assert!(!session.is_dirty());
}
