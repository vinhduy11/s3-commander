use super::*;
use crate::browse::browse_state::PatternMode;
use crate::browse::context_menu::MenuAction;
use crate::browse::types::Side;

#[test]
fn f_keys_map_to_their_operation() {
    assert_eq!(op_for_key("f2"), Some(BrowserOp::Rename));
    assert_eq!(op_for_key("f3"), Some(BrowserOp::View));
    assert_eq!(op_for_key("f4"), Some(BrowserOp::Edit));
    assert_eq!(op_for_key("f5"), Some(BrowserOp::Copy));
    assert_eq!(op_for_key("f6"), Some(BrowserOp::Move));
    assert_eq!(op_for_key("f7"), Some(BrowserOp::NewFolder));
    assert_eq!(op_for_key("f8"), Some(BrowserOp::Delete));
    assert_eq!(op_for_key("f9"), Some(BrowserOp::Presign));
    assert_eq!(op_for_key("f1"), None);
    assert_eq!(op_for_key("f10"), None);
}

#[test]
fn the_f_key_bar_lists_f2_to_f9_in_order() {
    let keys: Vec<&str> = FKEYS.iter().map(|k| k.key).collect();
    assert_eq!(keys, ["F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9"]);
    assert!(FKEYS.iter().all(|k| op_for_key(&k.key.to_lowercase()) == Some(k.op)));
}

#[test]
fn flow_menu_actions_map_and_store_actions_do_not() {
    assert_eq!(op_for_menu(&MenuAction::Rename), Some(BrowserOp::Rename));
    assert_eq!(op_for_menu(&MenuAction::Presign), Some(BrowserOp::Presign));
    assert_eq!(op_for_menu(&MenuAction::SelectPattern), Some(BrowserOp::SelectPattern(PatternMode::Select)));
    assert_eq!(op_for_menu(&MenuAction::SelectAll), None);
    assert_eq!(op_for_menu(&MenuAction::Refresh), None);
}

#[test]
fn the_stub_says_not_available_yet() {
    let text = NotYetAvailable.run(BrowserOp::Copy, Side::Left);
    assert!(text.contains("Copy") && text.contains("not available yet"), "{text}");
}

#[test]
fn every_menu_action_maps_to_the_right_operation_or_to_none() {
    use crate::browse::sort::SortKey;
    let flows = [
        (MenuAction::View, BrowserOp::View),
        (MenuAction::Edit, BrowserOp::Edit),
        (MenuAction::Copy, BrowserOp::Copy),
        (MenuAction::Move, BrowserOp::Move),
        (MenuAction::Presign, BrowserOp::Presign),
        (MenuAction::Rename, BrowserOp::Rename),
        (MenuAction::Delete, BrowserOp::Delete),
        (MenuAction::NewFolder, BrowserOp::NewFolder),
        (MenuAction::SelectPattern, BrowserOp::SelectPattern(PatternMode::Select)),
    ];
    for (action, op) in flows {
        assert_eq!(op_for_menu(&action), Some(op), "{action:?}");
    }
    let store_only = [MenuAction::Open { index: 0 }, MenuAction::Refresh, MenuAction::SelectAll, MenuAction::InvertSelection, MenuAction::ClearSelection, MenuAction::SortBy(SortKey::Name), MenuAction::ReverseSort];
    for action in store_only {
        assert_eq!(op_for_menu(&action), None, "{action:?}");
    }
}
