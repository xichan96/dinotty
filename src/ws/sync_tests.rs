use super::sync_mc::navigate_tab_in_workspace;
use super::*;
use crate::mission_control::NavDir;
use crate::session::TabInfo;
use crate::workspace_mgmt::Workspace;

fn tab(tab_id: &str, cwd: Option<&str>, connection_id: Option<&str>) -> TabInfo {
    TabInfo {
        tab_id: tab_id.to_string(),
        pane_id: tab_id.to_string(),
        layout: None,
        active_pane_id: None,
        cwd: cwd.map(String::from),
        connection_id: connection_id.map(String::from),
        workspace_id: None,
        title: None,
    }
}

fn ws_local(id: &str, path: &str) -> Workspace {
    Workspace {
        id: id.to_string(),
        name: id.to_string(),
        path: path.to_string(),
        order: 0,
        connection_id: None,
        abbr: None,
        color: None,
    }
}

/// Reproduces the user-reported bug: with two tabs in the default
/// workspace and one tab in another workspace interleaved in
/// `tab_order`, ArrowRight from the first tab must land on the second
/// tab of the same workspace, not skip to the "add" card because an
/// off-workspace tab sits between them in the global order.
#[test]
fn navigate_right_skips_off_workspace_tabs_in_tab_order() {
    let workspaces = vec![ws_local("other", "/Users/me/other")];
    // tab_order = [tab1_default, tab3_other, tab2_default]
    let tabs = vec![
        tab("tab1", Some("/tmp/default"), None),
        tab("tab3", Some("/Users/me/other/x"), None),
        tab("tab2", Some("/tmp/default/2"), None),
    ];
    let new_id = navigate_tab_in_workspace(
        &tabs,
        &workspaces,
        None, // selected_workspace_id = None (default)
        Some("tab1"),
        NavDir::Right,
    );
    assert_eq!(new_id.as_deref(), Some("tab2"));
}

/// ArrowRight on the last tab of a workspace lands on the "add" card
/// (selected_tab_id = None) so the user can press Enter to create a new
/// tab. Without this, the keyboard could never reach the "add" card.
#[test]
fn navigate_right_at_last_tab_goes_to_add_card() {
    let workspaces = vec![ws_local("other", "/Users/me/other")];
    let tabs = vec![
        tab("tab1", Some("/tmp/default"), None),
        tab("tab3", Some("/Users/me/other/x"), None),
        tab("tab2", Some("/tmp/default/2"), None),
    ];
    let new_id = navigate_tab_in_workspace(&tabs, &workspaces, None, Some("tab2"), NavDir::Right);
    assert!(new_id.is_none());
}

/// ArrowLeft on the first tab of a workspace lands on the "add" card
/// (symmetric to ArrowRight on the last tab).
#[test]
fn navigate_left_at_first_tab_goes_to_add_card() {
    let workspaces = vec![ws_local("other", "/Users/me/other")];
    let tabs =
        vec![tab("tab1", Some("/tmp/default"), None), tab("tab3", Some("/Users/me/other/x"), None)];
    let new_id = navigate_tab_in_workspace(&tabs, &workspaces, None, Some("tab1"), NavDir::Left);
    assert!(new_id.is_none());
}

/// From the "add" card, ArrowRight wraps to the first tab of the
/// workspace. This lets the keyboard cycle: tab1 -> ... -> tabN ->
/// add card -> tab1 -> ...
#[test]
fn navigate_right_from_add_card_wraps_to_first() {
    let workspaces = vec![ws_local("other", "/Users/me/other")];
    let tabs = vec![
        tab("tab1", Some("/tmp/default"), None),
        tab("tab3", Some("/Users/me/other/x"), None),
        tab("tab2", Some("/tmp/default/2"), None),
    ];
    let new_id = navigate_tab_in_workspace(
        &tabs,
        &workspaces,
        None,
        None, // on add card
        NavDir::Right,
    );
    assert_eq!(new_id.as_deref(), Some("tab1"));
}

/// From the "add" card, ArrowLeft wraps to the last tab of the
/// workspace (symmetric to ArrowRight wrap).
#[test]
fn navigate_left_from_add_card_wraps_to_last() {
    let workspaces = vec![ws_local("other", "/Users/me/other")];
    let tabs = vec![
        tab("tab1", Some("/tmp/default"), None),
        tab("tab3", Some("/Users/me/other/x"), None),
        tab("tab2", Some("/tmp/default/2"), None),
    ];
    let new_id = navigate_tab_in_workspace(
        &tabs,
        &workspaces,
        None,
        None, // on add card
        NavDir::Left,
    );
    assert_eq!(new_id.as_deref(), Some("tab2"));
}

#[test]
fn navigate_left_within_default_workspace() {
    let workspaces = vec![ws_local("other", "/Users/me/other")];
    let tabs = vec![
        tab("tab1", Some("/tmp/default"), None),
        tab("tab3", Some("/Users/me/other/x"), None),
        tab("tab2", Some("/tmp/default/2"), None),
    ];
    let new_id = navigate_tab_in_workspace(&tabs, &workspaces, None, Some("tab2"), NavDir::Left);
    assert_eq!(new_id.as_deref(), Some("tab1"));
}

/// Tabs in a non-default workspace navigate independently of the
/// default workspace's tabs.
#[test]
fn navigate_within_named_workspace() {
    let workspaces = vec![ws_local("other", "/Users/me/other")];
    let tabs = vec![
        tab("tab1", Some("/tmp/default"), None),
        tab("tab3", Some("/Users/me/other/x"), None),
        tab("tab4", Some("/Users/me/other/y"), None),
        tab("tab2", Some("/tmp/default/2"), None),
    ];
    let new_id =
        navigate_tab_in_workspace(&tabs, &workspaces, Some("other"), Some("tab3"), NavDir::Right);
    assert_eq!(new_id.as_deref(), Some("tab4"));
}

#[test]
fn navigate_with_no_tabs_in_workspace_returns_none() {
    let workspaces = vec![ws_local("other", "/Users/me/other")];
    let tabs = vec![tab("tab1", Some("/tmp/default"), None)];
    let new_id = navigate_tab_in_workspace(&tabs, &workspaces, Some("other"), None, NavDir::Right);
    assert!(new_id.is_none());
}

/// When `selected_tab_id` is stale (belongs to another workspace),
/// navigation treats the highlight as being on the "add" card and
/// wraps to the appropriate end of the filtered list.
#[test]
fn navigate_from_stale_selected_wraps_to_first_on_right() {
    let workspaces = vec![ws_local("other", "/Users/me/other")];
    let tabs =
        vec![tab("tab1", Some("/tmp/default"), None), tab("tab3", Some("/Users/me/other/x"), None)];
    let new_id = navigate_tab_in_workspace(
        &tabs,
        &workspaces,
        None,         // default workspace
        Some("tab3"), // stale - from `other`
        NavDir::Right,
    );
    assert_eq!(new_id.as_deref(), Some("tab1"));
}

/// `activate_tab` must not let a sync client set an arbitrary
/// `active_pane_id`: an unknown pane is rejected, a registered leaf and a
/// tab id both resolve to a real leaf.
#[test]
fn resolve_activate_leaf_resolves_known_panes_and_rejects_unknown() {
    let manager = SessionManager::new();
    manager.update_layout(
        "tab-1".to_string(),
        serde_json::json!({
            "layout": { "type": "leaf", "paneId": "pane-a" },
            "active_pane_id": "pane-a",
        }),
        Some("pane-a".to_string()),
    );
    assert_eq!(resolve_activate_leaf(&manager, "nope"), None);
    assert_eq!(resolve_activate_leaf(&manager, "pane-a").as_deref(), Some("pane-a"));
    assert_eq!(resolve_activate_leaf(&manager, "tab-1").as_deref(), Some("pane-a"));
}

/// A tab whose stored `active_pane_id` points at a pane that was closed
/// (stale) must be rejected rather than focused.
#[test]
fn resolve_activate_leaf_rejects_stale_active_pane() {
    let manager = SessionManager::new();
    manager.update_layout(
        "tab-1".to_string(),
        serde_json::json!({
            "layout": { "type": "leaf", "paneId": "pane-a" },
            "active_pane_id": "pane-gone",
        }),
        Some("pane-gone".to_string()),
    );
    assert_eq!(resolve_activate_leaf(&manager, "tab-1"), None);
    assert_eq!(resolve_activate_leaf(&manager, "pane-gone"), None);
}

/// A tab id with no stored active pane falls back to its first layout leaf.
#[test]
fn resolve_activate_leaf_falls_back_to_first_leaf() {
    let manager = SessionManager::new();
    manager.update_layout(
        "tab-1".to_string(),
        serde_json::json!({
            "layout": {
                "type": "split",
                "children": [
                    { "type": "leaf", "paneId": "pane-a" },
                    { "type": "leaf", "paneId": "pane-b" },
                ],
            },
        }),
        None,
    );
    assert_eq!(resolve_activate_leaf(&manager, "tab-1").as_deref(), Some("pane-a"));
}

/// A detached window's layout update must persist and broadcast the new
/// layout without moving the server-global active pane away from the pane
/// the main window is using.
#[test]
fn suppressed_layout_update_keeps_global_active_pane() {
    let manager = SessionManager::new();
    manager.update_layout(
        "tab-1".to_string(),
        serde_json::json!({
            "layout": { "type": "leaf", "paneId": "pane-a" },
            "active_pane_id": "pane-a",
        }),
        Some("pane-a".to_string()),
    );
    let (_, mut observer) = manager.add_sync_client();
    let (origin_id, mut origin) = manager.add_sync_client();

    apply_layout_update(
        &manager,
        &origin_id,
        "tab-1".to_string(),
        PaneLayout::from_raw(serde_json::json!({ "type": "leaf", "paneId": "pane-b" }))
            .expect("valid layout"),
        "pane-b".to_string(),
        false,
    );

    let global =
        manager.active_pane_id.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
    assert_eq!(global.as_deref(), Some("pane-a"));
    let stored = manager.tab_layout_entry("tab-1").expect("tab layout");
    assert_eq!(stored.layout_json().expect("layout")["paneId"], "pane-b");

    let received = observer.try_recv().expect("observer receives layout_updated");
    let msg: serde_json::Value = serde_json::from_str(&received).expect("valid json");
    assert_eq!(msg["type"], "layout_updated");
    assert_eq!(msg["pane_id"], "tab-1");
    assert_eq!(msg["active_pane_id"], "pane-b");
    assert!(origin.try_recv().is_err(), "sender must not be echoed");
}

/// The default (activating) path keeps its historical behaviour.
#[test]
fn activating_layout_update_moves_global_active_pane() {
    let manager = SessionManager::new();
    let (origin_id, _origin) = manager.add_sync_client();

    apply_layout_update(
        &manager,
        &origin_id,
        "tab-1".to_string(),
        PaneLayout::from_raw(serde_json::json!({ "type": "leaf", "paneId": "pane-b" }))
            .expect("valid layout"),
        "pane-b".to_string(),
        true,
    );

    let global =
        manager.active_pane_id.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
    assert_eq!(global.as_deref(), Some("pane-b"));
}

/// A layout the typed parser cannot read never becomes a `SyncClientMsg`:
/// the deserializer refuses it, the socket logs an unreadable message and
/// nothing is stored or broadcast.
#[test]
fn invalid_layout_update_is_refused_at_the_frame() {
    let manager = SessionManager::new();
    manager.update_layout(
        "tab-1".to_string(),
        serde_json::json!({
            "layout": { "type": "leaf", "paneId": "pane-a" },
            "active_pane_id": "pane-a",
        }),
        Some("pane-a".to_string()),
    );
    let (_, mut observer) = manager.add_sync_client();

    let frame = r#"{"type":"update_layout","pane_id":"tab-1","layout":{"type":"grid","cells":[]},"active_pane_id":"pane-b"}"#;
    assert!(
        serde_json::from_str::<crate::ws::types::SyncClientMsg>(frame).is_err(),
        "an unparsable layout must be refused by the frame type"
    );
    assert!(observer.try_recv().is_err(), "nothing is broadcast");

    let stored = manager.tab_layout_entry("tab-1").expect("tab layout");
    assert_eq!(
        stored.layout_json().expect("layout")["paneId"],
        "pane-a",
        "the stored layout is untouched"
    );
    drop(stored);
    assert!(
        manager.active_pane_id.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_deref()
            == Some("pane-a"),
        "a rejected update does not move the active pane"
    );
    assert!(observer.try_recv().is_err(), "nothing is broadcast for a rejected layout");
}

/// Wire compatibility: an old `update_layout` without `activate` still
/// activates, while `activate: false` is carried through.
#[test]
fn update_layout_activate_flag_is_optional() {
    let legacy: SyncClientMsg = serde_json::from_str(
        r#"{"type":"update_layout","pane_id":"t","layout":{"type":"leaf","paneId":"t"},"active_pane_id":"p"}"#,
    )
    .expect("legacy message");
    match legacy {
        SyncClientMsg::UpdateLayout { activate, .. } => assert_eq!(activate, None),
        other => panic!("unexpected message: {other:?}"),
    }
    let suppressed: SyncClientMsg = serde_json::from_str(
        r#"{"type":"update_layout","pane_id":"t","layout":{"type":"leaf","paneId":"t"},"active_pane_id":"p","activate":false}"#,
    )
    .expect("suppressed message");
    match suppressed {
        SyncClientMsg::UpdateLayout { activate, .. } => assert_eq!(activate, Some(false)),
        other => panic!("unexpected message: {other:?}"),
    }
}

/// `McOp::Set` exists precisely because `Toggle` is not idempotent: a
/// server switch re-sends the target state, and a retry or double-send must
/// not flip the overview back. That is a wire-format contract as much as a
/// behavioural one - the tag has to stay `set` with an `open` bool.
#[test]
fn set_op_survives_a_wire_round_trip() {
    let op: crate::mission_control::McOp =
        serde_json::from_str(r#"{"kind":"set","open":true}"#).unwrap();
    assert!(matches!(op, crate::mission_control::McOp::Set { open: true }));

    let json = serde_json::to_string(&crate::mission_control::McOp::Set { open: false }).unwrap();
    assert_eq!(json, r#"{"kind":"set","open":false}"#);
}

/// `Toggle` keeps its own tag and stays variant-less, so the frontend's
/// existing call sites and the hardware keyboard route keep working.
#[test]
fn toggle_still_serializes_as_a_bare_tag() {
    let json = serde_json::to_string(&crate::mission_control::McOp::Toggle).unwrap();
    assert_eq!(json, r#"{"kind":"toggle"}"#);
}
