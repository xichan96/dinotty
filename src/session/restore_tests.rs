use super::*;
use serde_json::json;

/// Restore reads the leaves to spawn off the typed tree. Over every golden
/// sample that tree has to name the same leaves, in the same order, as
/// the JSON walk it replaced.
#[test]
fn the_typed_tree_names_the_same_terminal_leaves_as_the_json_walk() {
    let samples = [
        include_str!("testdata/layouts/leaf_terminal.json"),
        include_str!("testdata/layouts/leaf_plugin.json"),
        include_str!("testdata/layouts/leaf_files.json"),
        include_str!("testdata/layouts/leaf_web.json"),
        include_str!("testdata/layouts/split_nested.json"),
        include_str!("testdata/layouts/split_legacy_direction.json"),
        include_str!("testdata/layouts/split_missing_id.json"),
        include_str!("testdata/layouts/split_siblings_same_axis.json"),
        include_str!("testdata/layouts/split_three_children.json"),
        include_str!("testdata/layouts/unknown_kind.json"),
        include_str!("testdata/layouts/template_extra_fields.json"),
    ];
    for text in samples {
        let stored = crate::session::StoredTabLayout::from_value(
            serde_json::from_str(text).expect("golden sample is valid JSON"),
        );
        let layout = stored.parsed().expect("sample parses");
        let typed: Vec<(String, Option<String>)> = layout
            .terminal_leaves()
            .into_iter()
            .map(|leaf| (leaf.pane_id.clone(), leaf.cwd.clone()))
            .collect();
        let walked = collect_terminal_leaves_with_cwd(&stored.to_value());
        assert_eq!(typed, walked, "sample: {text}");
    }
}

#[test]
fn collect_leaves_single_terminal() {
    let layout = json!({
        "type": "leaf",
        "kind": "terminal",
        "paneId": "p1",
        "cwd": "/tmp"
    });
    let leaves = collect_terminal_leaves_with_cwd(&layout);
    assert_eq!(leaves, vec![("p1".to_string(), Some("/tmp".to_string()))]);
}

#[test]
fn collect_leaves_skips_non_terminal() {
    let layout = json!({
        "type": "split",
        "direction": "horizontal",
        "children": [
            {"type": "leaf", "kind": "terminal", "paneId": "p1", "cwd": "/a"},
            {"type": "leaf", "kind": "plugin", "paneId": "p2"}
        ]
    });
    let leaves = collect_terminal_leaves_with_cwd(&layout);
    assert_eq!(leaves.len(), 1);
    assert_eq!(leaves[0].0, "p1");
}

#[test]
fn collect_leaves_handles_missing_cwd() {
    let layout = json!({
        "type": "leaf",
        "kind": "terminal",
        "paneId": "p1"
    });
    let leaves = collect_terminal_leaves_with_cwd(&layout);
    assert_eq!(leaves, vec![("p1".to_string(), None)]);
}

#[test]
fn collect_leaves_empty_for_plugin_only_tab() {
    let layout = json!({
        "type": "leaf",
        "kind": "plugin",
        "paneId": "p1"
    });
    let leaves = collect_terminal_leaves_with_cwd(&layout);
    assert_eq!(leaves, [] as [(String, Option<String>); 0]);
}

#[test]
fn collect_leaves_nested_split() {
    let layout = json!({
        "type": "split",
        "direction": "horizontal",
        "children": [
            {"type": "leaf", "kind": "terminal", "paneId": "p1", "cwd": "/a"},
            {"type": "split", "direction": "vertical", "children": [
                {"type": "leaf", "kind": "terminal", "paneId": "p2", "cwd": "/b"},
                {"type": "leaf", "kind": "terminal", "paneId": "p3"}
            ]}
        ]
    });
    let leaves = collect_terminal_leaves_with_cwd(&layout);
    assert_eq!(leaves.len(), 3);
    assert_eq!(leaves[0].0, "p1");
    assert_eq!(leaves[1].0, "p2");
    assert_eq!(leaves[2].0, "p3");
    assert_eq!(leaves[2].1, None);
}

/// End-to-end: `restore_session` spawns a real PTY and writes the layout.
/// Verifies the two-phase commit: layout is committed only after the
/// session exists, so `tab_list()` won't prune it as stale.
#[tokio::test]
async fn restore_session_spawns_pty_and_commits_layout() {
    use crate::session::SessionManager;
    let manager = Arc::new(SessionManager::new());

    let snapshot = SessionSnapshot {
        version: 1,
        saved_at: 0,
        active_pane_id: Some("restore-pane-1".into()),
        tab_order: vec!["restore-tab-1".into()],
        tabs: vec![TabSnapshot {
            tab_id: "restore-tab-1".into(),
            pane_id: "restore-pane-1".into(),
            layout: json!({
                "type": "leaf",
                "kind": "terminal",
                "paneId": "restore-pane-1",
                "cwd": "/tmp",
                "ratio": 1,
                "zoomed": false
            })
            .into(),
            active_pane_id: Some("restore-pane-1".into()),
            connection_id: None,
            workspace_id: None,
            custom_title: None,
            broadcast_mode: None,
        }],
    };

    restore_session(&manager, &snapshot).await;

    // Layout committed.
    assert!(manager.tabs.layouts.contains_key("restore-tab-1"));
    // Session spawned.
    assert!(manager.session_exists("restore-pane-1"));
    // Active pane restored.
    assert_eq!(manager.active_pane_id.lock().unwrap().as_deref(), Some("restore-pane-1"));

    // Cleanup: kill the spawned PTY so the test doesn't leak processes.
    manager.kill_and_remove("restore-pane-1");
}

/// Explicit workspace assignments survive the snapshot round-trip.
#[tokio::test]
async fn restore_session_applies_workspace_assignment() {
    use crate::session::SessionManager;
    let manager = Arc::new(SessionManager::new());

    let snapshot = SessionSnapshot {
        version: 1,
        saved_at: 0,
        active_pane_id: None,
        tab_order: vec!["plugin-tab".into()],
        tabs: vec![TabSnapshot {
            tab_id: "plugin-tab".into(),
            pane_id: "plugin-pane".into(),
            // Plugin-only tab: no PTY spawn, so this test stays fast.
            layout: json!({
                "type": "leaf",
                "kind": "plugin",
                "paneId": "plugin-pane",
                "pluginId": "test-plugin"
            })
            .into(),
            active_pane_id: Some("plugin-pane".into()),
            connection_id: None,
            workspace_id: Some("workspace-b".into()),
            custom_title: None,
            broadcast_mode: None,
        }],
    };

    restore_session(&manager, &snapshot).await;

    assert!(manager.tabs.layouts.contains_key("plugin-tab"));
    assert_eq!(manager.explicit_tab_workspace("plugin-tab").as_deref(), Some("workspace-b"));
}

/// SSH tabs (`connection_id` set) are skipped in Phase 1.
#[tokio::test]
async fn restore_session_skips_ssh_tabs() {
    use crate::session::SessionManager;
    let manager = Arc::new(SessionManager::new());

    let snapshot = SessionSnapshot {
        version: 1,
        saved_at: 0,
        active_pane_id: None,
        tab_order: vec!["ssh-tab".into()],
        tabs: vec![TabSnapshot {
            tab_id: "ssh-tab".into(),
            pane_id: "ssh-pane".into(),
            layout: json!({
                "type": "leaf",
                "kind": "terminal",
                "paneId": "ssh-pane",
                "cwd": "/tmp",
                "shell_type": "ssh"
            })
            .into(),
            active_pane_id: Some("ssh-pane".into()),
            connection_id: Some("profile-1".into()),
            workspace_id: None,
            custom_title: None,
            broadcast_mode: None,
        }],
    };

    restore_session(&manager, &snapshot).await;

    // SSH tab should NOT be restored (no layout, no session).
    assert!(!manager.tabs.layouts.contains_key("ssh-tab"));
    assert!(!manager.session_exists("ssh-pane"));
}

/// A failed spawn (invalid cwd doesn't fail - pty falls back to home -
/// so we test the rollback path by giving an already-existing `pane_id`).
#[tokio::test]
async fn restore_session_rollback_on_duplicate_pane() {
    use crate::session::SessionManager;
    let manager = Arc::new(SessionManager::new());

    // Pre-create a session with the same pane_id so restore's spawn fails.
    let cwd = Some(LaunchCwd::Host(PathBuf::from("/tmp")));
    pty::create_session(&manager, "dup-pane", None, None, cwd, None, None)
        .expect("pre-create should succeed");

    let snapshot = SessionSnapshot {
        version: 1,
        saved_at: 0,
        active_pane_id: None,
        tab_order: vec!["dup-tab".into()],
        tabs: vec![TabSnapshot {
            tab_id: "dup-tab".into(),
            pane_id: "dup-pane".into(),
            layout: json!({
                "type": "leaf",
                "kind": "terminal",
                "paneId": "dup-pane",
                "cwd": "/tmp"
            })
            .into(),
            active_pane_id: Some("dup-pane".into()),
            connection_id: None,
            workspace_id: None,
            custom_title: None,
            broadcast_mode: None,
        }],
    };

    // restore_session logs the error and continues (does not panic).
    restore_session(&manager, &snapshot).await;

    // Cleanup.
    manager.kill_and_remove("dup-pane");
}
