use super::*;
use portable_pty::{Child, ChildKiller, ExitStatus, NativePtySystem, PtySize, PtySystem};
use std::io;

use super::layout_tests::{leaf, split};

#[derive(Debug)]
struct TestChild;

impl ChildKiller for TestChild {
    fn kill(&mut self) -> io::Result<()> {
        Ok(())
    }

    fn clone_killer(&self) -> Box<dyn ChildKiller + Send + Sync> {
        Box::new(Self)
    }
}

impl Child for TestChild {
    fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        Ok(None)
    }

    fn wait(&mut self) -> io::Result<ExitStatus> {
        Ok(ExitStatus::with_exit_code(0))
    }

    fn process_id(&self) -> Option<u32> {
        None
    }

    #[cfg(windows)]
    fn as_raw_handle(&self) -> Option<std::os::windows::io::RawHandle> {
        None
    }
}

fn local_session_for_write_input() -> Arc<Session> {
    local_session_with_launch(crate::platform::shell::ShellLaunchKind::Native)
}

fn local_session_with_launch(
    shell_launch_kind: crate::platform::shell::ShellLaunchKind,
) -> Arc<Session> {
    let pair = NativePtySystem::default()
        .openpty(PtySize { rows: 24, cols: 80, pixel_width: 0, pixel_height: 0 })
        .unwrap();
    drop(pair.slave);

    let (resize_tx, _resize_rx) = watch::channel(None);
    let (output_tx, output_rx) = mpsc::unbounded_channel();
    Arc::new(Session {
        backend: tokio::sync::Mutex::new(SessionBackend::Local {
            writer: Box::new(io::sink()),
            master: pair.master,
            child: Box::new(TestChild),
        }),
        ssh_params: None,
        screen: Mutex::new(VirtualScreen::new(80, 24)),
        clients: Mutex::new(Vec::new()),
        next_client_id: AtomicU64::new(1),
        tauri_client_id: Mutex::new(None),
        input_tx: Mutex::new(None),
        status: Mutex::new(SessionStatus::Connected),
        is_connected: AtomicBool::new(true),
        size: Mutex::new((80, 24)),
        size_owner: Mutex::new(None),
        resize_gate: tokio::sync::Mutex::new(()),
        exited: Mutex::new(false),
        shell_type: "test".to_string(),
        tauri_on_exit: Mutex::new(None),
        shell_launch_kind,
        cwd_state: Mutex::new(CwdState {
            cwd: PathBuf::from("/"),
            host_cwd: Some(PathBuf::from("/")),
            sniff_buf: Vec::new(),
        }),
        sync: Mutex::new(SyncState::default()),
        sync_disable_hook: Mutex::new(None),
        resize_tx,
        ssh_cmd_tx: Mutex::new(None),
        ssh_handle: tokio::sync::Mutex::new(None),
        sftp_session: Mutex::new(None),
        remote_home: Mutex::new(None),
        remote_user: Mutex::new(None),
        output_tx,
        output_rx: Mutex::new(Some(output_rx)),
        pending_results: Mutex::new(Vec::new()),
    })
}

#[test]
fn kill_child_releases_local_backend_resources() {
    let session = local_session_for_write_input();

    session.kill_child();

    assert!(session.is_exited());
    assert!(matches!(
        *session.backend.try_lock().expect("backend lock remains available"),
        SessionBackend::Exited
    ));
}

/// Reproduction for PR #196: `write_input_sync` uses `try_lock` and reports
/// routine contention as a fatal error. The four long-lived writer tasks
/// treat any `Err` as fatal and `break`, so one unlucky moment kills the
/// keyboard for that pane permanently. This test pins the root cause:
/// when the backend lock is held (as happens every 200ms per pane during
/// child polling, and during resize), `write_input_sync` returns
/// `Err("backend lock held")`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn write_input_sync_errors_on_backend_contention() {
    let session = local_session_for_write_input();
    let _backend = session.backend.lock().await;

    let write_session = Arc::clone(&session);
    let result = tokio::task::spawn_blocking(move || write_session.write_input_sync(b"x"))
        .await
        .expect("spawn_blocking panicked");

    assert_eq!(result, Err("backend lock held".to_string()));
}

/// PR #196 fix: `write_input_blocking` uses `blocking_lock` so that routine
/// contention becomes a short wait instead of a fatal error. While the
/// backend lock is held, the call must NOT return within 50ms; once the
/// lock is released, it must complete with `Ok(())`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn write_input_blocking_waits_for_backend_lock() {
    let session = local_session_for_write_input();
    let backend = session.backend.lock().await;

    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let write_session = Arc::clone(&session);
    let mut writer = tokio::task::spawn_blocking(move || {
        let _ = started_tx.send(());
        write_session.write_input_blocking(b"blocking")
    });
    started_rx.await.unwrap();

    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(50), &mut writer).await.is_err(),
        "write_input_blocking returned while backend lock was held"
    );

    drop(backend);
    assert_eq!(writer.await.expect("spawn_blocking panicked"), Ok(()));
}

// ── SessionManager tab operations ───────────────────────────────

#[test]
fn insert_tab_and_list() {
    let manager = SessionManager::new();
    manager
        .insert_tab("t1".into(), serde_json::json!({"layout": leaf("p1"), "active_pane_id": "p1"}));
    manager
        .insert_tab("t2".into(), serde_json::json!({"layout": leaf("p2"), "active_pane_id": "p2"}));

    // tab_layouts should have both
    assert!(manager.tabs.layouts.contains_key("t1"));
    assert!(manager.tabs.layouts.contains_key("t2"));

    // tab_order should have both in insertion order
    let order = manager.tabs.order.lock().unwrap();
    assert_eq!(*order, vec!["t1", "t2"]);
    drop(order);
}

#[test]
fn insert_tab_idempotent() {
    let manager = SessionManager::new();
    manager.insert_tab("t1".into(), serde_json::json!({"layout": leaf("p1")}));
    manager.insert_tab("t1".into(), serde_json::json!({"layout": leaf("p1-updated")}));

    // Should not have duplicate entries in order
    let order = manager.tabs.order.lock().unwrap();
    assert_eq!(order.len(), 1);
    drop(order);

    // Layout should be updated
    let layout = manager.tab_layout_entry("t1").unwrap().layout_json().unwrap();
    assert_eq!(layout["paneId"], "p1-updated");
}

#[test]
fn remove_tab_cleans_up() {
    let manager = SessionManager::new();
    manager.insert_tab("t1".into(), serde_json::json!({"layout": leaf("p1")}));
    manager.insert_tab("t2".into(), serde_json::json!({"layout": leaf("p2")}));
    manager.remove_tab("t1");

    assert!(!manager.tabs.layouts.contains_key("t1"));
    let order = manager.tabs.order.lock().unwrap();
    assert_eq!(*order, vec!["t2"]);
}

#[test]
fn reorder_tabs_drops_unknown_ids_and_appends_missing_tabs() {
    let manager = SessionManager::new();
    for tab in ["t1", "t2", "t3"] {
        manager.insert_tab(
            tab.into(),
            serde_json::json!({"layout": leaf("p"), "active_pane_id": "p"}),
        );
    }

    // An unknown id is dropped; a known tab left out keeps its relative
    // position, appended after the listed ones. A repeated id appears once.
    assert_eq!(
        manager.reorder_tabs(&["t2".into(), "ghost".into()]),
        Some(vec!["t2".to_string(), "t1".to_string(), "t3".to_string()])
    );
    assert_eq!(
        manager.reorder_tabs(&["t3".into(), "t3".into(), "t1".into()]),
        Some(vec!["t3".to_string(), "t1".to_string(), "t2".to_string()])
    );

    // A no-op order (the current one, an empty list, or only unknown ids)
    // returns None so the caller can skip the broadcast.
    assert_eq!(manager.reorder_tabs(&["t3".into(), "t1".into(), "t2".into()]), None);
    assert_eq!(manager.reorder_tabs(&[]), None);
    assert_eq!(manager.reorder_tabs(&["ghost".into()]), None);
}

/// A snapshot written while tabs are being removed must stay readable and must
/// never resurrect a tab that was already gone when the file was written.
#[test]
fn a_snapshot_built_during_tab_removal_stays_consistent() {
    use crate::session::snapshot::SessionSnapshotStore;

    let manager = Arc::new(super::SessionManager::new());
    for tab in ["t1", "t2", "t3"] {
        manager.insert_tab(
            tab.into(),
            serde_json::json!({"layout": leaf("p"), "active_pane_id": "p"}),
        );
    }
    let dir = tempfile::tempdir().unwrap().keep();
    let store = SessionSnapshotStore::new_with_base(dir);
    let writer_store = store.clone();
    let writer_manager = Arc::clone(&manager);

    let writer = std::thread::spawn(move || {
        for _ in 0..100 {
            writer_store.build_and_save(&writer_manager).expect("snapshot write");
        }
    });
    manager.remove_tab("t1");
    manager.remove_tab("t2");
    writer.join().unwrap();

    let loaded = store.load();
    assert!(
        loaded.tabs.iter().all(|tab| tab.tab_id == "t3"),
        "a removed tab reappeared: {:?}",
        loaded.tabs.iter().map(|tab| tab.tab_id.as_str()).collect::<Vec<_>>()
    );
}

#[test]
fn remove_nonexistent_tab_no_panic() {
    let manager = SessionManager::new();
    manager.remove_tab("nonexistent"); // should not panic
}

// ── SessionManager::purge_pane_from_layouts ─────────────────────

#[test]
fn purge_pane_removes_from_layout() {
    let manager = SessionManager::new();
    let layout = split("horizontal", vec![leaf("p1"), leaf("p2")]);
    manager.insert_tab(
        "t1".into(),
        serde_json::json!({
            "layout": layout,
            "active_pane_id": "p1",
        }),
    );

    let emptied = manager.purge_pane_from_layouts("p2");
    assert_eq!(emptied, [] as [String; 0]); // p1 still exists

    let remaining = manager.tab_layout_entry("t1").unwrap().leaf_ids();
    assert_eq!(remaining, vec!["p1"]);
}

#[test]
fn purge_last_pane_marks_tab_empty() {
    let manager = SessionManager::new();
    manager.insert_tab(
        "t1".into(),
        serde_json::json!({
            "layout": leaf("p1"),
            "active_pane_id": "p1",
        }),
    );

    let emptied = manager.purge_pane_from_layouts("p1");
    assert_eq!(emptied, vec!["t1"]);
    assert!(!manager.tabs.layouts.contains_key("t1"));
}

#[test]
fn purge_pane_ignores_tab_matching_pane_id() {
    // tab_layouts key == pane_id means it's a pseudo-tab from orphan sessions
    let manager = SessionManager::new();
    manager.insert_tab(
        "p1".into(),
        serde_json::json!({
            "layout": leaf("p1"),
        }),
    );

    let emptied = manager.purge_pane_from_layouts("p1");
    // The entry with key "p1" is skipped (tab_pane_id == pane_id guard)
    assert_eq!(emptied, [] as [String; 0]);
}

// ── SessionManager::broadcast_sync ──────────────────────────────

#[test]
fn broadcast_sync_delivers_to_clients() {
    let manager = SessionManager::new();
    let (id, mut rx) = manager.add_sync_client();
    assert_ne!(id, "");

    manager.broadcast_sync(&SyncMsg::TabActivated { pane_id: "p1".into() });

    let msg = rx.try_recv().unwrap();
    assert!(msg.contains("TabActivated") || msg.contains("tab_activated"));
}

#[test]
fn broadcast_sync_others_excludes_client() {
    let manager = SessionManager::new();
    let (id1, mut rx1) = manager.add_sync_client();
    let (_id2, mut rx2) = manager.add_sync_client();

    manager.broadcast_sync_others(&SyncMsg::TabActivated { pane_id: "p1".into() }, &id1);

    // id1 should NOT receive the message
    assert!(rx1.try_recv().is_err());
    // id2 SHOULD receive the message
    assert!(rx2.try_recv().is_ok());
}

#[test]
fn broadcast_sync_removes_closed_clients() {
    let manager = SessionManager::new();
    let (_id, rx) = manager.add_sync_client();
    drop(rx); // close the receiver

    manager.broadcast_sync(&SyncMsg::TabActivated { pane_id: "p1".into() });

    // Client should have been pruned
    let clients = manager.sync.clients.lock().unwrap();
    assert!(clients.is_empty());
}

// ── SessionManager::on_pty_exited ───────────────────────────────

#[test]
fn on_pty_exited_single_pane_removes_tab() {
    let manager = SessionManager::new();
    manager.insert_tab(
        "t1".into(),
        serde_json::json!({
            "layout": leaf("p1"),
            "active_pane_id": "p1",
        }),
    );

    let result = manager.on_pty_exited("p1");
    assert_eq!(result, Some("t1".into()));
    assert!(!manager.tabs.layouts.contains_key("t1"));
}

#[test]
fn on_pty_exited_multi_pane_updates_layout() {
    let manager = SessionManager::new();
    let layout = split("horizontal", vec![leaf("p1"), leaf("p2")]);
    manager.insert_tab(
        "t1".into(),
        serde_json::json!({
            "layout": layout,
            "active_pane_id": "p1",
        }),
    );

    let result = manager.on_pty_exited("p2");
    assert!(result.is_none()); // tab still exists

    let remaining = manager.tab_layout_entry("t1").unwrap().leaf_ids();
    assert_eq!(remaining, vec!["p1"]);
}

#[test]
fn on_pty_exited_unknown_pane_returns_none() {
    let manager = SessionManager::new();
    assert!(manager.on_pty_exited("nonexistent").is_none());
}

// ── Tab list operations ────────────────────────────────────────────

#[test]
fn tab_list_prunes_stale_tabs() {
    let manager = SessionManager::new();
    // Insert tab without a matching session - tab_list should prune it
    manager
        .insert_tab("t1".into(), serde_json::json!({"layout": leaf("p1"), "active_pane_id": "p1"}));
    let (tabs, _) = manager.tab_list();
    assert!(tabs.is_empty(), "tab without session should be pruned");
}

#[test]
fn tab_list_returns_empty_for_no_tabs() {
    let manager = SessionManager::new();
    let (tabs, active) = manager.tab_list();
    assert!(tabs.is_empty());
    assert!(active.is_none());
}

#[test]
fn tab_list_restores_ssh_workspace_assignment_from_session() {
    let manager = SessionManager::new();
    let mut session = local_session_for_write_input();
    Arc::get_mut(&mut session).unwrap().ssh_params = Some(SshSessionParams {
        host: "example.test".into(),
        port: 22,
        username: "user".into(),
        auth_method: crate::settings::SshAuthMethod::default(),
        default_command: None,
        profile_id: Some("shared-profile".into()),
        workspace_id: Some("workspace-b".into()),
        initial_cwd: Some("/srv/b".into()),
    });
    manager.sessions.insert_for_test("p1".into(), session);
    manager
        .insert_tab("t1".into(), serde_json::json!({"layout": leaf("p1"), "active_pane_id": "p1"}));

    let (tabs, _) = manager.tab_list();

    assert_eq!(tabs.len(), 1);
    assert_eq!(tabs[0].connection_id.as_deref(), Some("shared-profile"));
    assert_eq!(tabs[0].workspace_id.as_deref(), Some("workspace-b"));
}

fn ssh_session_with_workspace(profile: &str, workspace: &str) -> Arc<Session> {
    let mut session = local_session_for_write_input();
    Arc::get_mut(&mut session).unwrap().ssh_params = Some(SshSessionParams {
        host: "example.test".into(),
        port: 22,
        username: "user".into(),
        auth_method: crate::settings::SshAuthMethod::default(),
        default_command: None,
        profile_id: Some(profile.into()),
        workspace_id: Some(workspace.into()),
        initial_cwd: Some("/srv/b".into()),
    });
    session
}

#[test]
fn set_and_clear_tab_workspace() {
    let manager = SessionManager::new();
    manager
        .insert_tab("t1".into(), serde_json::json!({"layout": leaf("p1"), "active_pane_id": "p1"}));
    assert_eq!(manager.explicit_tab_workspace("t1"), None);

    assert!(manager.set_tab_workspace("t1", Some("workspace-a".into())));
    assert_eq!(manager.explicit_tab_workspace("t1").as_deref(), Some("workspace-a"));

    // Clearing removes the entry so derived attribution takes over again.
    assert!(manager.set_tab_workspace("t1", None));
    assert_eq!(manager.explicit_tab_workspace("t1"), None);

    // Unknown tabs are rejected and store nothing.
    assert!(!manager.set_tab_workspace("missing", Some("workspace-a".into())));
    assert_eq!(manager.explicit_tab_workspace("missing"), None);
}

#[test]
fn remove_tab_drops_workspace_assignment() {
    let manager = SessionManager::new();
    manager
        .insert_tab("t1".into(), serde_json::json!({"layout": leaf("p1"), "active_pane_id": "p1"}));
    assert!(manager.set_tab_workspace("t1", Some("workspace-a".into())));

    assert!(manager.remove_tab("t1"));
    assert_eq!(manager.explicit_tab_workspace("t1"), None);
}

#[test]
fn clear_tab_workspace_assignments_drops_only_matching_tabs() {
    let manager = SessionManager::new();
    for tab in ["t1", "t2", "t3"] {
        manager.insert_tab(
            tab.into(),
            serde_json::json!({"layout": leaf("p"), "active_pane_id": "p"}),
        );
    }
    manager.set_tab_workspace("t1", Some("workspace-a".into()));
    manager.set_tab_workspace("t2", Some("workspace-a".into()));
    manager.set_tab_workspace("t3", Some("workspace-b".into()));

    assert_eq!(
        manager.clear_tab_workspace_assignments("workspace-a"),
        vec!["t1".to_string(), "t2".to_string()]
    );
    assert_eq!(manager.explicit_tab_workspace("t1"), None);
    assert_eq!(manager.explicit_tab_workspace("t2"), None);
    assert_eq!(manager.explicit_tab_workspace("t3").as_deref(), Some("workspace-b"));

    // Nothing matches: no-op.
    assert_eq!(manager.clear_tab_workspace_assignments("workspace-a"), Vec::<String>::new());
}

#[test]
fn tab_list_prefers_explicit_workspace_over_ssh_params() {
    let manager = SessionManager::new();
    manager
        .sessions
        .insert_for_test("p1".into(), ssh_session_with_workspace("shared-profile", "workspace-b"));
    manager
        .insert_tab("t1".into(), serde_json::json!({"layout": leaf("p1"), "active_pane_id": "p1"}));

    assert!(manager.set_tab_workspace("t1", Some("workspace-a".into())));
    let (tabs, _) = manager.tab_list();
    assert_eq!(tabs[0].workspace_id.as_deref(), Some("workspace-a"));

    // Clearing falls back to the SSH params' workspace.
    assert!(manager.set_tab_workspace("t1", None));
    let (tabs, _) = manager.tab_list();
    assert_eq!(tabs[0].workspace_id.as_deref(), Some("workspace-b"));
}

#[test]
fn tab_list_serializes_absent_workspace_as_explicit_null() {
    // A full resync must be able to clear a stale client id, so an absent
    // explicit assignment is serialized as `null` rather than omitted.
    let msg = SyncMsg::TabList {
        tabs: vec![TabInfo {
            tab_id: "t1".into(),
            pane_id: "p1".into(),
            layout: None,
            active_pane_id: None,
            cwd: None,
            connection_id: None,
            workspace_id: None,
            title: None,
        }],
        active_pane_id: None,
    };
    let value = serde_json::to_value(msg).unwrap();
    let tab = value["tabs"][0].as_object().expect("tab object");
    assert!(tab.contains_key("workspace_id"), "workspace_id must be present");
    assert!(tab["workspace_id"].is_null());
}

#[test]
fn tab_workspace_updated_serializes_clear_as_null() {
    let msg = SyncMsg::TabWorkspaceUpdated { tab_id: "t1".into(), workspace_id: None };
    let value = serde_json::to_value(msg).unwrap();
    assert_eq!(value["type"], "tab_workspace_updated");
    assert_eq!(value["tab_id"], "t1");
    assert!(value["workspace_id"].is_null());

    let msg =
        SyncMsg::TabWorkspaceUpdated { tab_id: "t1".into(), workspace_id: Some("ws-a".into()) };
    let value = serde_json::to_value(msg).unwrap();
    assert_eq!(value["workspace_id"], "ws-a");
}

// ── CWD state tracking ─────────────────────────────────────────────

#[test]
fn wsl_output_does_not_replace_host_cwd_with_guest_path() {
    let session = local_session_with_launch(crate::platform::shell::ShellLaunchKind::Wsl {
        distro: Some("Ubuntu".to_string()),
    });

    session.on_pty_output(b"\x1b]0;user@host:/home/user/project\x07");

    assert_eq!(session.host_cwd(), Some(PathBuf::from("/")));
    let state = session.cwd_state.lock().unwrap();
    assert_eq!(state.sniff_buf, [] as [u8; 0]);
}

#[test]
fn tab_created_serializes_explicit_workspace_assignment() {
    let msg = SyncMsg::TabCreated {
        tab_id: "tab-1".into(),
        pane_id: "pane-1".into(),
        layout: None,
        cwd: None,
        connection_id: Some("shared-profile".into()),
        workspace_id: Some("workspace-b".into()),
    };

    let value = serde_json::to_value(msg).unwrap();

    assert_eq!(value["workspace_id"], "workspace-b");
}

#[test]
fn open_file_viewer_serializes_wire_shape() {
    let msg = SyncMsg::OpenFileViewer {
        request_id: "req-1".into(),
        pane_id: "pane-1".into(),
        path: "docs/design.md".into(),
        title: Some("design.md".into()),
    };

    let value = serde_json::to_value(msg).unwrap();

    assert_eq!(
        value,
        serde_json::json!({
            "type": "open_file_viewer",
            "request_id": "req-1",
            "pane_id": "pane-1",
            "path": "docs/design.md",
            "title": "design.md",
        })
    );
}

#[test]
fn sync_role_broadcast_counts_only_the_requested_role() {
    let manager = SessionManager::new();
    let (_, mut main_rx) = manager.add_sync_client();
    let (_, mut detached_rx) = manager.add_sync_client_with_role(SyncClientRole::Detached);
    let msg = SyncMsg::TabClosed { pane_id: "pane-1".into() };

    assert_eq!(manager.broadcast_sync_counted_role(&msg, SyncClientRole::Main), 1);

    let main_msg: serde_json::Value =
        serde_json::from_str(&main_rx.try_recv().expect("main client")).unwrap();
    assert_eq!(main_msg["type"], "tab_closed");
    assert!(detached_rx.try_recv().is_err(), "detached client is not a Main target");
}

#[test]
fn sync_role_broadcast_is_zero_when_the_main_client_is_gone() {
    let manager = SessionManager::new();
    let (_, main_rx) = manager.add_sync_client();
    drop(main_rx);
    let msg = SyncMsg::TabClosed { pane_id: "pane-1".into() };

    assert_eq!(manager.broadcast_sync_counted_role(&msg, SyncClientRole::Main), 0);
    assert!(
        manager.sync.clients.lock().unwrap_or_else(std::sync::PoisonError::into_inner).is_empty(),
        "closed clients are reaped by the broadcast"
    );
}

/// Closing a pane must not touch the other tabs. The purge that removes the
/// pane from every layout decides whether a tab changed by comparing the
/// stored layout with what the removal returns. A removal that normalized an
/// untouched layout therefore made every other tab look changed: each one was
/// rewritten without its title and broadcast to every client.
#[test]
fn closing_a_pane_leaves_the_other_tabs_alone() {
    let manager = SessionManager::new();
    // Exactly what a client sends: no `kind`, an integer ratio, a title.
    manager.insert_tab(
        "tab-b".to_owned(),
        serde_json::json!({
            "layout": {"type": "leaf", "paneId": "p-b", "title": "zsh", "ratio": 1, "zoomed": false},
            "active_pane_id": "p-b",
            "title": "keep me",
        }),
    );
    // No stored active pane either.
    manager.insert_tab(
        "tab-c".to_owned(),
        serde_json::json!({ "layout": {"type": "leaf", "paneId": "p-c"} }),
    );
    manager.insert_tab(
        "tab-a".to_owned(),
        serde_json::json!({"layout": {"type": "leaf", "paneId": "p-a"}, "active_pane_id": "p-a"}),
    );
    let others = ["tab-b", "tab-c"];
    let before: Vec<serde_json::Value> = others
        .iter()
        .map(|tab_id| manager.tab_layout_entry(tab_id).expect("the tab exists").to_value())
        .collect();
    let (_, mut observer) = manager.add_sync_client();

    manager.close_pane("p-a");

    for (tab_id, entry) in others.iter().zip(before) {
        assert_eq!(
            manager.tab_layout_entry(tab_id).expect("the other tab survives").to_value(),
            entry,
            "{tab_id} is left exactly as it was"
        );
    }
    let mut broadcasts = Vec::new();
    while let Ok(message) = observer.try_recv() {
        broadcasts.push(message);
    }
    assert_eq!(broadcasts.len(), 1, "only the closed tab is announced: {broadcasts:?}");
    assert!(broadcasts[0].contains("tab_closed") && broadcasts[0].contains("tab-a"));
}

/// Taking a pane out of a tab rewrites the tab's entry. That used to write
/// back only the layout and the active pane, so a title given with
/// `rename_tab` was lost the moment any pane in the tab closed.
#[test]
fn closing_a_pane_keeps_the_tabs_title() {
    let manager = SessionManager::new();
    manager.insert_tab(
        "tab-1".to_owned(),
        serde_json::json!({
            "layout": {
                "type": "split", "id": "s", "direction": "horizontal",
                "children": [{"type": "leaf", "paneId": "p1"}, {"type": "leaf", "paneId": "p2"}],
                "ratios": [0.5, 0.5]
            },
            "active_pane_id": "p1",
        }),
    );
    assert!(manager.rename_tab("tab-1", "build"));

    manager.close_pane("p2");

    let tab = manager.tab_layout_entry("tab-1").expect("the tab survives");
    assert_eq!(tab.title.as_deref(), Some("build"));
    assert_eq!(tab.leaf_ids(), ["p1"]);
    assert_eq!(tab.active_pane_id.as_deref(), Some("p1"), "an active pane that remains is kept");
}

/// The active pane falls back to the first leaf that is left when the pane
/// that was active is the one that closed.
#[test]
fn closing_the_active_pane_moves_the_focus_to_the_first_leaf_left() {
    let manager = SessionManager::new();
    manager.insert_tab(
        "tab-1".to_owned(),
        serde_json::json!({
            "layout": {
                "type": "split", "id": "s", "direction": "horizontal",
                "children": [{"type": "leaf", "paneId": "p1"}, {"type": "leaf", "paneId": "p2"}],
                "ratios": [0.5, 0.5]
            },
            "active_pane_id": "p2",
        }),
    );

    manager.close_pane("p2");

    let tab = manager.tab_layout_entry("tab-1").expect("the tab survives");
    assert_eq!(tab.active_pane_id.as_deref(), Some("p1"));
}

/// A layout the parser refuses is stored as it came, reads back as it came, and
/// is not touched when a pane somewhere else closes.
#[test]
fn an_unreadable_layout_is_stored_verbatim() {
    let raw = serde_json::json!({
        "type": "split", "direction": "left",
        "children": [{"type": "leaf", "paneId": "dup", "ratio": 1}, {"type": "leaf", "paneId": "dup", "ratio": 1}],
        "ratios": [0.5, 0.5]
    });
    let manager = SessionManager::new();
    manager.insert_tab(
        "tab-bad".to_owned(),
        serde_json::json!({ "layout": raw, "active_pane_id": "dup", "title": "odd" }),
    );
    manager.insert_tab(
        "tab-a".to_owned(),
        serde_json::json!({"layout": {"type": "leaf", "paneId": "p-a"}, "active_pane_id": "p-a"}),
    );

    manager.close_pane("p-a");

    let tab = manager.tab_layout_entry("tab-bad").expect("the tab is kept");
    assert_eq!(tab.layout_json(), Some(raw), "no kind filled in, direction as sent");
    assert_eq!(tab.title.as_deref(), Some("odd"));
    assert_eq!(tab.leaf_ids(), ["dup", "dup"], "its leaves can still be read");
}
