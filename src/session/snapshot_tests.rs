use super::*;
use tempfile::tempdir;

fn fresh_store() -> SessionSnapshotStore {
    let dir = tempdir().unwrap().keep();
    SessionSnapshotStore::new_with_base(dir)
}

#[test]
fn load_missing_returns_empty_default() {
    let store = fresh_store();
    let snap = store.load();
    assert!(snap.tabs.is_empty());
    assert_eq!(snap.tab_order, [] as [String; 0]);
    assert_eq!(snap.version, 0);
}

#[test]
fn save_load_roundtrip() {
    let store = fresh_store();
    let snap = SessionSnapshot {
        version: SNAPSHOT_VERSION,
        saved_at: 12345,
        active_pane_id: Some("pane-1".into()),
        tab_order: vec!["tab-1".into()],
        tabs: vec![TabSnapshot {
            tab_id: "tab-1".into(),
            pane_id: "pane-1".into(),
            layout: serde_json::json!({
                "type": "leaf",
                "paneId": "pane-1",
                "shell_type": "zsh",
                "cwd": "/tmp",
                "ratio": 1,
                "zoomed": false
            })
            .into(),
            active_pane_id: Some("pane-1".into()),
            connection_id: None,
            workspace_id: Some("ws-1".into()),
            custom_title: None,
            broadcast_mode: None,
        }],
    };
    store.save(&snap).expect("save should succeed");
    let loaded = store.load();
    assert_eq!(loaded.version, SNAPSHOT_VERSION);
    assert_eq!(loaded.saved_at, 12345);
    assert_eq!(loaded.active_pane_id.as_deref(), Some("pane-1"));
    assert_eq!(loaded.tab_order, vec!["tab-1".to_string()]);
    assert_eq!(loaded.tabs.len(), 1);
    assert_eq!(loaded.tabs[0].tab_id, "tab-1");
    assert_eq!(loaded.tabs[0].workspace_id.as_deref(), Some("ws-1"));
}

#[test]
fn build_snapshot_includes_explicit_workspace() {
    let manager = crate::session::SessionManager::new();
    manager.insert_tab(
        "t1".into(),
        serde_json::json!({
            "layout": {"type": "leaf", "kind": "terminal", "paneId": "p1"},
            "active_pane_id": "p1",
        }),
    );
    assert!(manager.set_tab_workspace("t1", Some("ws-1".into())));

    let snap = build_snapshot(&manager);

    assert_eq!(snap.tabs.len(), 1);
    assert_eq!(snap.tabs[0].workspace_id.as_deref(), Some("ws-1"));
}

#[test]
fn snapshot_without_workspace_id_still_loads() {
    // Old snapshots predate `workspace_id`; serde(default) must keep them loadable.
    let legacy = serde_json::json!({
        "version": SNAPSHOT_VERSION,
        "saved_at": 1,
        "active_pane_id": null,
        "tab_order": ["t1"],
        "tabs": [{
            "tab_id": "t1",
            "pane_id": "p1",
            "layout": {"type": "leaf", "kind": "terminal", "paneId": "p1"},
            "active_pane_id": "p1"
        }]
    });

    let snap: SessionSnapshot = serde_json::from_value(legacy).expect("legacy snapshot loads");

    assert_eq!(snap.tabs.len(), 1);
    assert_eq!(snap.tabs[0].workspace_id, None);
}

#[test]
fn corrupt_file_is_quarantined_and_returns_default() {
    let store = fresh_store();
    let path = store.path();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, b"not valid json").unwrap();
    let snap = store.load();
    assert!(snap.tabs.is_empty());
    assert!(!path.exists(), "corrupt file should be moved aside");
    let quarantined: Vec<String> = std::fs::read_dir(path.parent().unwrap())
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.contains(".corrupt-"))
        .collect();
    assert_eq!(quarantined.len(), 1, "expected one quarantined file: {quarantined:?}");
}

#[test]
fn v1_snapshot_layout_loads_typed() {
    let legacy = serde_json::json!({
        "version": 1,
        "saved_at": 1,
        "active_pane_id": "p1",
        "tab_order": ["t1"],
        "tabs": [{
            "tab_id": "t1",
            "pane_id": "p1",
            "layout": {"type": "leaf", "paneId": "p1", "title": "Terminal"},
            "active_pane_id": "p1"
        }]
    });

    let snap: SessionSnapshot = serde_json::from_value(legacy).expect("v1 snapshot loads");
    let parsed = snap.tabs[0].layout.parsed().expect("legacy layout parses");
    let crate::session::PaneLayout::Leaf(leaf) = parsed else {
        panic!("expected leaf");
    };
    assert_eq!(leaf.kind, Some(crate::session::PaneKind::Terminal));
}

#[test]
fn a_v1_file_loads_as_the_current_version() {
    let store = fresh_store();
    let v1 = serde_json::json!({
        "version": 1,
        "saved_at": 1,
        "active_pane_id": "p1",
        "tab_order": ["t1"],
        "tabs": [{
            "tab_id": "t1",
            "pane_id": "p1",
            "layout": {"type": "leaf", "paneId": "p1", "title": "Terminal"},
            "active_pane_id": "p1"
        }]
    });
    std::fs::write(store.path(), v1.to_string()).unwrap();

    let loaded = store.load();

    assert_eq!(loaded.version, SNAPSHOT_VERSION);
    assert_eq!(loaded.tabs.len(), 1);
    assert!(loaded.tabs[0].layout.parsed().is_some());
}

#[test]
fn a_newer_snapshot_is_isolated_not_read_or_overwritten() {
    let store = fresh_store();
    let future = serde_json::json!({
        "version": SNAPSHOT_VERSION + 1,
        "saved_at": 1,
        "active_pane_id": null,
        "tab_order": [],
        "tabs": []
    });
    let path = store.path();
    std::fs::write(&path, future.to_string()).unwrap();

    let loaded = store.load();

    assert!(loaded.tabs.is_empty());
    assert!(!path.exists(), "the newer file must be moved aside, not consumed");
    let quarantined: Vec<String> = std::fs::read_dir(path.parent().unwrap())
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.contains(".corrupt-"))
        .collect();
    assert_eq!(quarantined.len(), 1, "expected one quarantined file: {quarantined:?}");
}

#[test]
fn enrich_leaf_cwd_skips_missing_sessions() {
    let manager = crate::session::SessionManager::new();
    let layout = serde_json::json!({
        "type": "split",
        "direction": "horizontal",
        "children": [
            {"type": "leaf", "kind": "terminal", "paneId": "missing", "ratio": 0.5},
            {"type": "leaf", "kind": "plugin", "paneId": "p2", "ratio": 0.5}
        ]
    });
    let enriched = enrich_leaf_cwd(&layout, &manager);
    let children = enriched.get("children").unwrap().as_array().unwrap();
    assert!(children[0].get("cwd").is_none());
    assert!(children[1].get("cwd").is_none());
}

#[test]
fn build_snapshot_from_empty_manager() {
    let manager = crate::session::SessionManager::new();
    let store = fresh_store();
    store.build_and_save(&manager).expect("save should succeed");
    let loaded = store.load();
    assert!(loaded.tabs.is_empty());
    assert_eq!(loaded.tab_order, [] as [String; 0]);
    assert_eq!(loaded.version, SNAPSHOT_VERSION);
}
