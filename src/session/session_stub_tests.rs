/// Session regressions that use a stub with `SessionBackend::Exited` to avoid
/// spawning a real PTY/child process.
use super::test_support::{add_ready_client, stub_session};
use super::*;
use crate::notification::NotificationBroadcast;
use std::sync::mpsc as std_mpsc;
use std::time::Duration;

fn assert_output(event: SessionClientEvent, expected: &str) {
    match event {
        SessionClientEvent::Output(output) => assert_eq!(output, expected),
        _ => panic!("expected Output event"),
    }
}

#[test]
fn layoutless_session_registration_adds_terminal_leaf_and_broadcasts() {
    let manager = SessionManager::new();
    let pane_id = "fallback-pane";
    let session = stub_session();
    manager.insert_session(pane_id, Arc::clone(&session));
    let (_client_id, mut rx) = manager.add_sync_client();

    assert!(manager.register_singleton_tab(pane_id, &session, &session.shell_type));

    let layout = manager
        .tab_layout_entry(pane_id)
        .expect("singleton tab must be registered")
        .layout_json()
        .expect("singleton tab must contain a layout");
    assert_eq!(collect_terminal_leaf_pane_ids(&layout), vec![pane_id]);
    assert_eq!(first_leaf_id(&layout).as_deref(), Some(pane_id));

    let created: serde_json::Value =
        serde_json::from_str(&rx.try_recv().expect("tab_created must be broadcast")).unwrap();
    assert_eq!(created["type"], "tab_created");
    assert_eq!(created["tab_id"], pane_id);
    assert_eq!(created["pane_id"], pane_id);

    assert!(
        !manager.register_singleton_tab(pane_id, &session, &session.shell_type),
        "an existing terminal-leaf reference must not be duplicated"
    );
    assert!(rx.try_recv().is_err(), "no duplicate tab_created should be broadcast");

    assert!(manager.remove_tab(pane_id));
    assert!(
        manager.register_singleton_tab(pane_id, &session, &session.shell_type),
        "a live session missing its terminal-leaf reference must be repaired"
    );
    let repaired: serde_json::Value =
        serde_json::from_str(&rx.try_recv().expect("repair must broadcast tab_created")).unwrap();
    assert_eq!(repaired["type"], "tab_created");
}

#[test]
fn close_session_removes_singleton_tab_without_ghost() {
    let manager = SessionManager::new();
    let pane_id = "fallback-pane";
    let session = stub_session();
    manager.insert_session(pane_id, Arc::clone(&session));
    let (_client_id, mut rx) = manager.add_sync_client();
    assert!(manager.register_singleton_tab(pane_id, &session, &session.shell_type));
    let _created = rx.try_recv().expect("tab_created must be broadcast");

    assert!(manager.close_session(pane_id, CloseReason::NaturalExit, false, Some(0)));
    assert!(!manager.sessions.contains_key(pane_id));
    assert!(!manager.tabs.layouts.contains_key(pane_id));
    assert!(!manager
        .tabs
        .order
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .any(|tab_id| tab_id == pane_id));

    let closed: serde_json::Value =
        serde_json::from_str(&rx.try_recv().expect("tab_closed must be broadcast")).unwrap();
    assert_eq!(closed["type"], "tab_closed");
    assert_eq!(closed["pane_id"], pane_id);
    assert!(rx.try_recv().is_err(), "no ghost-tab layout update should follow closure");
}

#[test]
fn reap_claim_removes_exact_detached_generation_under_lifecycle() {
    let manager = SessionManager::new();
    let pane_id = "reap-pane";
    let session = stub_session();
    assert!(manager.insert_session(pane_id, Arc::clone(&session)));
    session.set_status(SessionStatus::Detached { since: std::time::Instant::now() });
    let since = std::time::Instant::now()
        .checked_sub(Duration::from_secs(61))
        .expect("Instant can subtract 61s within monotonic range");
    manager.age_unowned_for_test(pane_id, since);

    assert!(manager.try_reap_session_for_test(pane_id, &session, since + Duration::from_secs(61)));
    assert!(!manager.sessions.contains_key(pane_id));
}

#[test]
fn layout_only_close_prunes_non_terminal_leaves_and_broadcasts() {
    let manager = SessionManager::new();
    let tab_id = "tools-tab";
    manager.update_layout(
        tab_id.to_string(),
        serde_json::json!({
            "layout": {
                "type": "split",
                "direction": "horizontal",
                "children": [
                    {"type": "leaf", "paneId": "plugin-pane", "kind": "plugin"},
                    {"type": "leaf", "paneId": "web-pane", "kind": "web"}
                ]
            },
            "active_pane_id": "plugin-pane"
        }),
        Some("plugin-pane".to_string()),
    );
    let (_client_id, mut rx) = manager.add_sync_client();

    assert!(manager.close_pane("plugin-pane"));
    let updated: serde_json::Value =
        serde_json::from_str(&rx.try_recv().expect("layout_updated must be broadcast")).unwrap();
    assert_eq!(updated["type"], "layout_updated");
    assert_eq!(updated["pane_id"], tab_id);
    assert_eq!(updated["active_pane_id"], "web-pane");
    assert_eq!(
        manager.active_pane_id.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_deref(),
        None
    );

    assert!(manager.close_pane("web-pane"));
    let closed: serde_json::Value =
        serde_json::from_str(&rx.try_recv().expect("tab_closed must be broadcast")).unwrap();
    assert_eq!(closed["type"], "tab_closed");
    assert_eq!(closed["pane_id"], tab_id);
    assert!(!manager.tabs.layouts.contains_key(tab_id));
}

#[test]
fn stale_generation_cannot_replace_or_close_current_session() {
    let manager = Arc::new(SessionManager::new());
    let pane_id = "generation-pane";
    let current = stub_session();
    let stale = stub_session();
    let reservation = manager.reserve_session(pane_id).unwrap();
    assert!(manager.reserve_session(pane_id).is_err());
    assert!(!manager.insert_session(pane_id, Arc::clone(&stale)));
    assert!(reservation.publish(Arc::clone(&current)));
    assert!(!manager.insert_session(pane_id, Arc::clone(&stale)));

    assert!(!manager.close_session_for_session(
        pane_id,
        &stale,
        CloseReason::NaturalExit,
        false,
        Some(0)
    ));
    assert!(manager
        .sessions
        .get(pane_id)
        .is_some_and(|session| Arc::ptr_eq(session.value(), &current)));
}

#[test]
fn flush_sync_buffer_preserves_multibyte_across_chunk_boundary() {
    let session = stub_session();
    let (_id, mut rx) = add_ready_client(&session);

    // 65535 'a's + `界` (3 bytes) + "tail" = 65542 bytes.
    // FLUSH_CHUNK_SIZE (65536) splits `界` mid-character.
    let input = format!("{}界tail", "a".repeat(FLUSH_CHUNK_SIZE - 1));
    {
        let mut sync = session.sync.lock().unwrap();
        sync.buffer.push(input.clone());
        sync.bytes += input.len();
    }

    session.flush_sync_buffer();

    let received: String = std::iter::from_fn(|| rx.try_recv().ok())
        .filter_map(|event| match event {
            SessionClientEvent::Output(data) => Some(data),
            _ => None,
        })
        .collect();
    assert!(!received.contains('\u{FFFD}'), "flushed output contains U+FFFD replacement character");
    assert_eq!(received, input);
}

#[test]
fn sync_wire_order_is_begin_buffer_end_live() {
    let session = stub_session();
    let (_id, mut rx) = add_ready_client(&session);

    session.set_sync_mode(true);
    session.broadcast("BUF");
    session.set_sync_mode(false);
    session.broadcast("LIVE");

    assert!(matches!(rx.try_recv(), Ok(SessionClientEvent::SyncBegin)));
    assert_output(rx.try_recv().expect("buffered output"), "BUF");
    assert!(matches!(rx.try_recv(), Ok(SessionClientEvent::SyncEnd)));
    assert_output(rx.try_recv().expect("live output"), "LIVE");
    assert!(matches!(rx.try_recv(), Err(mpsc::error::TryRecvError::Empty)));
}

#[test]
fn sync_teardown_blocks_concurrent_broadcast_until_after_sync_end() {
    let session = stub_session();
    let (_id, mut rx) = add_ready_client(&session);
    session.set_sync_mode(true);
    session.broadcast("BUF");

    let weak_session = Arc::downgrade(&session);
    let (started_tx, started_rx) = std_mpsc::channel();
    let (finished_tx, finished_rx) = std_mpsc::channel();
    let thread_handle = Arc::new(Mutex::new(None));
    let hook_thread_handle = Arc::clone(&thread_handle);
    *session.sync_disable_hook.lock().unwrap_or_else(std::sync::PoisonError::into_inner) =
        Some(Box::new(move || {
            let broadcast_session = weak_session.upgrade().expect("session remains alive");
            let handle = std::thread::spawn(move || {
                started_tx.send(()).expect("teardown hook remains alive");
                broadcast_session.broadcast("LIVE");
                let _ = finished_tx.send(());
            });
            *hook_thread_handle.lock().unwrap_or_else(std::sync::PoisonError::into_inner) =
                Some(handle);

            started_rx
                .recv_timeout(Duration::from_secs(1))
                .expect("concurrent broadcaster must start");
            assert!(
                matches!(
                    finished_rx.recv_timeout(Duration::from_millis(100)),
                    Err(std_mpsc::RecvTimeoutError::Timeout)
                ),
                "concurrent broadcast passed the sync guard before teardown completed"
            );
        }));

    session.set_sync_mode(false);
    thread_handle
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take()
        .expect("hook spawned broadcaster")
        .join()
        .expect("concurrent broadcaster completed");

    assert!(matches!(rx.try_recv(), Ok(SessionClientEvent::SyncBegin)));
    assert_output(rx.try_recv().expect("buffered output"), "BUF");
    assert!(matches!(rx.try_recv(), Ok(SessionClientEvent::SyncEnd)));
    assert_output(rx.try_recv().expect("live output"), "LIVE");
    assert!(matches!(rx.try_recv(), Err(mpsc::error::TryRecvError::Empty)));
}

#[test]
fn double_sync_disable_emits_exactly_one_sync_end() {
    let session = stub_session();
    let (_id, mut rx) = add_ready_client(&session);

    session.set_sync_mode(true);
    session.set_sync_mode(false);
    session.set_sync_mode(false);

    assert!(matches!(rx.try_recv(), Ok(SessionClientEvent::SyncBegin)));
    assert!(matches!(rx.try_recv(), Ok(SessionClientEvent::SyncEnd)));
    assert!(matches!(rx.try_recv(), Err(mpsc::error::TryRecvError::Empty)));
}

#[test]
fn double_sync_enable_emits_exactly_one_sync_begin() {
    let session = stub_session();
    let (_id, mut rx) = add_ready_client(&session);

    session.set_sync_mode(true);
    session.set_sync_mode(true);
    session.set_sync_mode(false);

    assert!(matches!(rx.try_recv(), Ok(SessionClientEvent::SyncBegin)));
    assert!(matches!(rx.try_recv(), Ok(SessionClientEvent::SyncEnd)));
    assert!(matches!(rx.try_recv(), Err(mpsc::error::TryRecvError::Empty)));
}

/// Runs bytes through the real `VirtualScreen` performer and applies the
/// resulting `SyncEvent`s exactly as the PTY read loop does (`src/pty.rs`).
fn drive_screen_sync(session: &Session, bytes: &[u8]) {
    let events = {
        let mut screen = session.screen.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        screen.feed(bytes);
        screen.drain_sync_events()
    };
    for event in events {
        match event {
            crate::vt_screen::SyncEvent::Start => session.set_sync_mode(true),
            crate::vt_screen::SyncEvent::Stop => session.set_sync_mode(false),
        }
    }
}

fn count_sync_events(rx: &mut mpsc::Receiver<SessionClientEvent>) -> (usize, usize) {
    let (mut begins, mut ends) = (0, 0);
    while let Ok(event) = rx.try_recv() {
        match event {
            SessionClientEvent::SyncBegin => begins += 1,
            SessionClientEvent::SyncEnd => ends += 1,
            _ => {}
        }
    }
    (begins, ends)
}

/// Issue #318: the Codex CLI 0.156.0 launch frame opens with a nested
/// `CSI ?2026h` pair.
/// The performer faithfully emits Start for every occurrence, so without an
/// idempotent enable the wire carried `begin, begin, end` and the frontend's
/// depth counter ended at 1 - holding every later write in its transaction
/// buffer and freezing the pane permanently.
#[test]
fn nested_sync_enable_emits_exactly_one_sync_begin() {
    let session = stub_session();
    let (_id, mut rx) = add_ready_client(&session);

    drive_screen_sync(&session, b"\x1b[?2026h\x1b[?2026hX\x1b[?2026l\x1b[?2026l");

    assert_eq!(count_sync_events(&mut rx), (1, 1));
}

/// Same wedge, second path: `CSI ?2026;2026h` carries the mode twice in one
/// sequence, and the performer's `for &p in &ps` loop pushes a Start per param.
#[test]
fn multi_param_sync_enable_emits_exactly_one_sync_begin() {
    let session = stub_session();
    let (_id, mut rx) = add_ready_client(&session);

    drive_screen_sync(&session, b"\x1b[?2026;2026h");

    assert_eq!(count_sync_events(&mut rx), (1, 0));
}

#[tokio::test]
async fn kill_and_remove_notifies_attention_ledger_with_a_single_removal_delta() {
    let manager = Arc::new(SessionManager::new());
    let notifier = Arc::new(NotificationBroadcast::new(
        Arc::clone(&manager.sync_clients),
        manager.event_bus.clone(),
    ));
    manager.register_notifier(Arc::clone(&notifier));

    let pane_id = "stub-pane";
    manager.insert_session(pane_id, stub_session());
    // Seed the ledger with an event for the pane so pane_closed produces a removal delta.
    notifier.send_bell(pane_id);

    let (client_id, mut rx) = manager.add_sync_client();
    notifier.register_client(&client_id);
    // Drain the initial snapshot so the next message we read is the removal delta.
    let snapshot_msg = rx.recv().await.expect("snapshot must arrive on register");
    let snapshot_value: serde_json::Value = serde_json::from_str(&snapshot_msg).unwrap();
    assert_eq!(snapshot_value["type"], "snapshot");

    assert!(manager.kill_and_remove(pane_id));

    let msg = rx.recv().await.expect("removal delta must be broadcast");
    let delta_value: serde_json::Value = serde_json::from_str(&msg).unwrap();
    assert_eq!(
        delta_value["type"], "state_delta",
        "expected exactly one removal delta, got {delta_value:?}"
    );
    let panes = delta_value["panes"].as_array().expect("panes array");
    assert!(
        panes.iter().any(|p| p["paneId"] == pane_id && p["removed"] == true),
        "expected a removal delta for {pane_id}, got {panes:?}"
    );
    // Unified close also emits the layoutless TabClosed fallback, but the
    // attention ledger still emits exactly one removal delta.
    let tab_closed: serde_json::Value =
        serde_json::from_str(&rx.try_recv().expect("tab_closed must follow")).unwrap();
    assert_eq!(tab_closed["type"], "tab_closed");
    assert!(rx.try_recv().is_err(), "no further messages expected after the removal delta");
}

// ── OSC notification detection → broadcast pipeline ─────────────────────────

fn osc_broadcast_setup(
) -> (Arc<SessionManager>, Arc<NotificationBroadcast>, mpsc::UnboundedReceiver<String>) {
    let manager = Arc::new(SessionManager::new());
    let notifier = Arc::new(NotificationBroadcast::new(
        Arc::clone(&manager.sync_clients),
        manager.event_bus.clone(),
    ));
    manager.register_notifier(Arc::clone(&notifier));
    let (client_id, mut rx) = manager.add_sync_client();
    notifier.register_client(&client_id);
    // Drain the initial snapshot so only post-setup traffic is counted.
    let _ = rx.try_recv();
    (manager, notifier, rx)
}

fn drain_message_count(rx: &mut mpsc::UnboundedReceiver<String>) -> usize {
    let mut n = 0;
    while rx.try_recv().is_ok() {
        n += 1;
    }
    n
}

#[test]
fn osc_notify_debounce_drops_duplicate_content_within_window() {
    let (_manager, notifier, mut rx) = osc_broadcast_setup();

    // Same pane + same payload twice: the second is a debounce duplicate and
    // must be suppressed before the ledger (no StateDelta, no Notify).
    notifier.send_notify("osc-pane", None, "task done", "info");
    notifier.send_notify("osc-pane", None, "task done", "info");

    // One accepted notify broadcasts exactly StateDelta + Notify.
    assert_eq!(drain_message_count(&mut rx), 2);
}

#[test]
fn osc_notify_uses_pane_decoupled_notif_path() {
    let (_manager, notifier, mut rx) = osc_broadcast_setup();

    notifier.send_notify("osc-pane", Some("Task done title"), "task done", "info");

    let mut messages = Vec::new();
    while let Ok(msg) = rx.try_recv() {
        messages.push(msg);
    }
    let notify = messages
        .iter()
        .map(|m| serde_json::from_str::<serde_json::Value>(m).expect("valid json"))
        .find(|v| v["type"] == "notify")
        .expect("notify message must be broadcast");
    // OSC 9/777 are explicit notify requests: they ride the notif path (empty
    // pane_id + notifId) so client-side focused-pane suppression never applies.
    assert_eq!(notify["pane_id"], "");
    assert!(notify["notifId"].as_str().is_some_and(|id| !id.is_empty()));
    assert_eq!(notify["title"], "Task done title");
    assert_eq!(notify["body"], "task done");
}

#[test]
fn osc_notify_keeps_attribution_alongside_the_decoupled_pane_id() {
    let (_manager, notifier, mut rx) = osc_broadcast_setup();

    notifier.send_notify("osc-pane", Some("Task done title"), "task done", "info");

    let mut messages = Vec::new();
    while let Ok(msg) = rx.try_recv() {
        messages.push(msg);
    }
    let notify = messages
        .iter()
        .map(|m| serde_json::from_str::<serde_json::Value>(m).expect("valid json"))
        .find(|v| v["type"] == "notify")
        .expect("notify message must be broadcast");

    // The two fields must disagree, and that disagreement *is* the contract.
    // `pane_id` stays empty so the client's focused-pane rules cannot suppress
    // presentation; `sourcePaneId` names the producer so an external
    // supervisor can route without polling every pane. Collapsing either one
    // into the other breaks a consumer: filling `pane_id` reintroduces
    // suppression, and dropping `sourcePaneId` makes an OSC-only watcher blind
    // to *which* pane spoke.
    assert_eq!(notify["pane_id"], "");
    assert_eq!(notify["sourcePaneId"], "osc-pane");
}

#[test]
fn osc_notify_debounce_allows_different_content_in_same_window() {
    let (_manager, notifier, mut rx) = osc_broadcast_setup();

    notifier.send_notify("osc-pane", None, "permission needed", "info");
    notifier.send_notify("osc-pane", None, "turn complete", "info");

    // Both accepted: 2 x (StateDelta + Notify).
    assert_eq!(drain_message_count(&mut rx), 4);
}

#[test]
fn detected_bell_flood_is_capped_by_osc_window() {
    let (_manager, notifier, mut rx) = osc_broadcast_setup();

    // Simulate binary 0x07 flood: repeated detected bells within the debounce
    // window must produce at most one bell event (StateDelta + Bell).
    notifier.send_detected_bell("osc-pane");
    notifier.send_detected_bell("osc-pane");
    notifier.send_detected_bell("osc-pane");

    assert_eq!(drain_message_count(&mut rx), 2);
}

#[test]
fn detected_bell_passes_through_to_bell_pipeline_when_window_elapsed_content_differs() {
    // Distinct panes have distinct debounce keys, so bells on different panes
    // do not starve each other.
    let (_manager, notifier, mut rx) = osc_broadcast_setup();

    notifier.send_detected_bell("osc-pane-a");
    notifier.send_detected_bell("osc-pane-b");

    assert_eq!(drain_message_count(&mut rx), 4);
}

#[test]
fn release_tauri_client_ends_the_forwarder_thread_and_reports_no_clients() {
    let session = stub_session();
    let (client_id, mut rx) = session.add_client();
    *session.tauri_client_id.lock().unwrap() = Some(client_id);

    // Stand-in for spawn_tauri_output_forwarder: it blocks on the client
    // channel until the endpoint is removed.
    let (done_tx, done_rx) = std_mpsc::channel();
    let forwarder = std::thread::spawn(move || {
        while rx.blocking_recv().is_some() {}
        let _ = done_tx.send(());
    });

    assert!(session.release_tauri_client(), "no clients should remain");
    assert!(session.tauri_client_id.lock().unwrap().is_none());
    done_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("removing the client must terminate the forwarder thread");
    forwarder.join().unwrap();
    assert!(!session.has_clients());
    assert!(matches!(*session.status.lock().unwrap(), SessionStatus::Connected));
}

#[test]
fn release_tauri_client_keeps_websocket_clients_attached() {
    let session = stub_session();
    let (tauri_id, mut tauri_rx) = session.add_client();
    let (ws_id, _ws_rx) = session.add_client();
    *session.tauri_client_id.lock().unwrap() = Some(tauri_id);

    assert!(!session.release_tauri_client(), "a WebSocket client remains");
    assert!(session.tauri_client_id.lock().unwrap().is_none());
    assert!(tauri_rx.blocking_recv().is_none());
    assert!(session.has_clients());
    assert_eq!(session.clients.lock().unwrap().len(), 1);
    assert_eq!(session.clients.lock().unwrap()[0].id, ws_id);
}

#[test]
fn release_tauri_client_is_idempotent_without_a_tauri_client() {
    let session = stub_session();
    assert!(session.release_tauri_client());
    assert!(session.release_tauri_client());
}
