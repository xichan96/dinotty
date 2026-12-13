//! PTY lifecycle commands and the Tauri-side client plumbing (output
//! forwarder, write task, reconnect handshake).

use std::sync::Arc;

use dinotty_server::session::{
    CloseReason, SessionClientEvent, SessionManager, SessionStatus, TauriOnExit,
};
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

#[derive(Clone, Serialize)]
struct PtyOutput {
    pane_id: String,
    data: String,
}

#[derive(Clone, Serialize)]
struct PtyResize {
    pane_id: String,
    cols: u16,
    rows: u16,
}

#[derive(Clone, Serialize)]
struct PtyExit {
    pane_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    exit_code: Option<i32>,
}

/// DEC mode 2026 transaction boundary marker. `active: true` = `SyncBegin`,
/// `active: false` = `SyncEnd`. Emitted to the frontend as `pty-sync` event.
#[derive(Clone, Serialize)]
struct PtySyncControl {
    pane_id: String,
    active: bool,
}

fn spawn_tauri_output_forwarder(
    app: AppHandle,
    pane_id: &str,
    session: &Arc<dinotty_server::session::Session>,
) {
    let pane_id = pane_id.to_string();
    let (client_id, mut rx) = session.add_client();
    *session.tauri_client_id.lock().unwrap_or_else(std::sync::PoisonError::into_inner) =
        Some(client_id);
    // Same liveness net as the WebSocket path: a Tauri client that never sends
    // pty_snapshot_request (or whose request fails) must not leave the pane
    // blank while every Output chunk is discarded. Use Tauri's runtime handle:
    // pty_spawn is a sync command and may not be on a Tokio runtime thread.
    {
        let watchdog_session = Arc::clone(session);
        let watchdog_pane = pane_id.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(
                dinotty_server::session::SNAPSHOT_WATCHDOG_MS,
            ))
            .await;
            if watchdog_session.recover_snapshot_if_pending(client_id) {
                tracing::warn!(
                    pane = %watchdog_pane,
                    client_id,
                    "snapshot watchdog: Tauri client still pending; sent recovery snapshot"
                );
            }
        });
    }
    let fwd_session = Arc::clone(session);
    // Use a dedicated OS thread instead of tokio async task.
    // app.emit() may block when the WKWebView IPC queue is full — if this
    // happened on a tokio worker thread it would freeze the entire runtime,
    // killing all terminals and the embedded Axum server.
    let spawn_result =
        std::thread::Builder::new().name(format!("fwd-{pane_id}")).spawn(move || {
            let mut pending = None;
            while let Some(event) = pending.take().or_else(|| rx.blocking_recv()) {
                match event {
                    SessionClientEvent::Output(mut batch) => {
                        loop {
                            match rx.try_recv() {
                                Ok(SessionClientEvent::Output(data)) => batch.push_str(&data),
                                Ok(
                                    event @ (SessionClientEvent::Resize { .. }
                                    | SessionClientEvent::SessionExit { .. }
                                    | SessionClientEvent::SyncBegin
                                    | SessionClientEvent::SyncEnd
                                    | SessionClientEvent::ReplayBegin { .. }
                                    | SessionClientEvent::ReplayEnd),
                                ) => {
                                    pending = Some(event);
                                    break;
                                }
                                Err(_) => break,
                            }
                        }
                        if app
                            .emit("pty-output", PtyOutput { pane_id: pane_id.clone(), data: batch })
                            .is_err()
                        {
                            break;
                        }
                    }
                    SessionClientEvent::Resize { cols, rows } => {
                        if app
                            .emit("pty-resize", PtyResize { pane_id: pane_id.clone(), cols, rows })
                            .is_err()
                        {
                            break;
                        }
                    }
                    SessionClientEvent::SessionExit { pane_id: exit_pane_id, exit_code } => {
                        let _ = app.emit("pty-exit", PtyExit { pane_id: exit_pane_id, exit_code });
                        break;
                    }
                    SessionClientEvent::SyncBegin => {
                        let _ = app.emit(
                            "pty-sync",
                            PtySyncControl { pane_id: pane_id.clone(), active: true },
                        );
                    }
                    SessionClientEvent::SyncEnd => {
                        let _ = app.emit(
                            "pty-sync",
                            PtySyncControl { pane_id: pane_id.clone(), active: false },
                        );
                    }
                    SessionClientEvent::ReplayBegin { cols, rows } => {
                        let _ = app.emit(
                            "pty-replay-begin",
                            serde_json::json!({ "pane_id": pane_id, "cols": cols, "rows": rows }),
                        );
                    }
                    SessionClientEvent::ReplayEnd => {
                        let _ =
                            app.emit("pty-replay-end", serde_json::json!({ "pane_id": pane_id }));
                    }
                }
            }
            fwd_session.remove_client(client_id);
            fwd_session.clear_tauri_client_if(client_id);
        });
    if spawn_result.is_err() {
        session.remove_client(client_id);
        session.clear_tauri_client_if(client_id);
    }
}

/// Spawn a dedicated write task for the session that reads from the input channel
/// and writes to the PTY. This avoids the thread-leak problem where each `pty_write`
/// command spawned a `spawn_blocking` with a timeout — if `write_all` blocked (PTY
/// input buffer full), the timeout fired but the thread was never reclaimed.
fn spawn_tauri_write_task(session: &Arc<dinotty_server::session::Session>, pane_id: &str) {
    let mut input_rx = session.replace_input_channel();
    let write_session = Arc::clone(session);
    let write_pane = pane_id.to_string();
    tauri::async_runtime::spawn(async move {
        let is_ssh = write_session.is_ssh();
        while let Some(first) = input_rx.recv().await {
            if write_session.is_exited() {
                break;
            }
            // Batch: drain all pending messages to minimize lock acquisitions
            let mut batch = first;
            while let Ok(data) = input_rx.try_recv() {
                batch.push_str(&data);
            }
            let batch_len = batch.len();
            let result = if is_ssh {
                write_session.write_input_async(batch.as_bytes()).await
            } else {
                let ws = Arc::clone(&write_session);
                tokio::task::spawn_blocking(move || ws.write_input_blocking(batch.as_bytes()))
                    .await
                    .unwrap_or_else(|e| Err(e.to_string()))
            };
            match result {
                Ok(()) => {}
                Err(e) => {
                    tracing::error!("PTY write error ({}B): {}, pane={}", batch_len, e, write_pane);
                    break;
                }
            }
        }
        tracing::info!("PTY write task exited, pane={}", write_pane);
    });
}

/// Emit `pty-reconnected` only — does NOT push a snapshot. The frontend will
/// converge its layout, fit once, then invoke `pty_snapshot_request` to get
/// the scrollback+snapshot via the replay transaction (pty-replay-begin →
/// pty-output chunks → pty-replay-end). This is the Tauri side of the
/// fit-then-snapshot handshake (proposal 3), mirroring ws/mod.rs.
fn emit_reconnected(
    app: &AppHandle,
    pane_id: &str,
    session: &Arc<dinotty_server::session::Session>,
) {
    let (cols, rows) = *session.size.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let _ = app.emit(
        "pty-reconnected",
        serde_json::json!({ "pane_id": pane_id, "cols": cols, "rows": rows }),
    );
}

#[derive(Debug, serde::Serialize)]
pub(crate) struct PtySpawnError {
    code: String,
}

impl PtySpawnError {
    fn new(code: impl Into<String>) -> Self {
        Self { code: code.into() }
    }
}

fn session_for_tauri_attach(
    manager: &SessionManager,
    pane_id: &str,
) -> Result<Arc<dinotty_server::session::Session>, PtySpawnError> {
    // Tabs and PTYs are created by the HTTP API; IPC must never resurrect a closed pane.
    manager.session_for_attach(pane_id).ok_or_else(|| PtySpawnError::new("session_unavailable"))
}

#[tauri::command]
#[allow(
    clippy::needless_pass_by_value,
    reason = "tauri command arguments are deserialized by value"
)]
pub(crate) fn pty_spawn(
    pane_id: String,
    app: AppHandle,
    state: State<'_, Arc<SessionManager>>,
) -> Result<String, PtySpawnError> {
    let manager = state.inner().clone();
    let app_cb = app.clone();
    let exit_cb: TauriOnExit = Arc::new(move |pid: String, exit_code: Option<i32>| {
        let _ = app_cb.emit("pty-exit", PtyExit { pane_id: pid, exit_code });
    });

    let session = session_for_tauri_attach(&manager, &pane_id)?;
    // Publish the reap veto before lifecycle membership revalidation.
    session.set_status(SessionStatus::Connected);
    if !manager.is_current_session(&pane_id, &session) {
        session.mark_failed_attach();
        return Err(PtySpawnError::new("session_unavailable"));
    }
    manager.register_singleton_tab(&pane_id, &session, &session.shell_type);
    {
        let mut g = session.tauri_on_exit.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if g.is_none() {
            *g = Some(Arc::clone(&exit_cb));
        }
    }
    // Remove only the prior Tauri forwarder; WebSocket clients remain attached.
    if let Some(client_id) =
        session.tauri_client_id.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take()
    {
        session.remove_client(client_id);
    }
    // Spawn forwarder BEFORE emit_reconnected so the new client
    // (snapshot_pending=true via add_client) is registered before the
    // frontend receives pty-reconnected and (after converging) calls
    // pty_snapshot_request. The snapshot_pending flag drops live Output
    // for this client until ReplayEnd is enqueued.
    spawn_tauri_output_forwarder(app.clone(), &pane_id, &session);
    emit_reconnected(&app, &pane_id, &session);
    // Set up channel-based write task (replaces old input channel, if any)
    spawn_tauri_write_task(&session, &pane_id);

    Ok(session.shell_type.clone())
}

#[tauri::command]
pub(crate) async fn pty_write(
    pane_id: String,
    data: String,
    claim_cols: Option<u16>,
    claim_rows: Option<u16>,
    state: State<'_, Arc<SessionManager>>,
) -> Result<(), String> {
    let session = state.session(&pane_id).ok_or("session not found")?;
    if session.is_exited() {
        return Err("session exited".into());
    }
    // Apply the ownership claim before enqueueing the keystroke, so Tauri IPC
    // gets the same resize-then-write ordering as the WebSocket path.
    if let (Some(cols), Some(rows)) = (claim_cols, claim_rows) {
        let origin_id = session
            .tauri_client_id
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .ok_or("tauri client not connected")?;
        session
            .claim_and_resize(origin_id, cols, rows)
            .await
            .map_err(|e| format!("claim failed: {e}"))?;
    }
    // Send through the input channel — the dedicated write task handles the actual
    // PTY write. This avoids the old pattern of spawn_blocking + timeout which leaked
    // a thread per call when write_all blocked (PTY input buffer full).
    let tx = session.input_tx.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(tx) = tx.as_ref() {
        tx.send(data).map_err(|_| "input channel closed".to_string())?;
        Ok(())
    } else {
        Err("input channel not initialized".to_string())
    }
}

#[tauri::command]
pub(crate) async fn pty_claim(
    pane_id: String,
    cols: u16,
    rows: u16,
    state: State<'_, Arc<SessionManager>>,
) -> Result<(), String> {
    let session = state.session(&pane_id).ok_or("session not found")?;
    let origin_id = session
        .tauri_client_id
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .ok_or("tauri client not connected")?;
    session.claim_and_resize(origin_id, cols, rows).await
}

#[tauri::command]
#[allow(
    clippy::needless_pass_by_value,
    reason = "tauri command arguments are deserialized by value"
)]
pub(crate) fn pty_resize(
    pane_id: String,
    cols: u16,
    rows: u16,
    state: State<'_, Arc<SessionManager>>,
) -> Result<(), String> {
    let session = state.session(&pane_id).ok_or("session not found")?;
    // Use debounced resize to coalesce rapid resize events (e.g. window drag)
    // and avoid blocking the Tauri command thread on the screen mutex.
    let origin_id = session
        .tauri_client_id
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .ok_or("tauri client not connected")?;
    session.resize_debounced(origin_id, cols, rows);
    Ok(())
}

/// Fit-then-snapshot handshake (proposal 3): client converged its local layout,
/// fit once, and is now asking the server to resize PTY+screen to (cols, rows)
/// and emit the scrollback+snapshot as a replay transaction. Server runs the
/// atomic resize+snapshot in one critical section and emits `pty-replay-begin`
/// → `pty-output` (scrollback+snapshot chunks via `SessionClientEvent::Output`) →
/// `pty-replay-end`, then clears the client's `snapshot_pending` so future live
/// Output is delivered normally. Mirrors the WS path in `ws/mod.rs`.
#[tauri::command]
pub(crate) async fn pty_snapshot_request(
    pane_id: String,
    cols: u16,
    rows: u16,
    claim: Option<bool>,
    app: AppHandle,
    state: State<'_, Arc<SessionManager>>,
) -> Result<(), String> {
    let session = state.session(&pane_id).ok_or("session not found")?;
    let origin_id = session
        .tauri_client_id
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .ok_or("tauri client not connected")?;
    // atomic_resize_and_snapshot_for_client enqueues ReplayBegin/End via the
    // session's per-client mpsc channel; the Tauri output forwarder task
    // (spawn_tauri_output_forwarder) consumes the channel and emits the
    // corresponding pty-* events. So we just call it and let the forwarder
    // handle the wire events.
    session
        .atomic_resize_and_snapshot_for_client(origin_id, cols, rows, claim.unwrap_or(false))
        .await
        .map_err(|e| {
            tracing::warn!("pty_snapshot_request failed: {e}, pane={pane_id}");
            e
        })?;
    let _ = app; // app not needed — forwarder emits events
    Ok(())
}

#[tauri::command]
#[allow(
    clippy::needless_pass_by_value,
    reason = "tauri command arguments are deserialized by value"
)]
pub(crate) fn pty_kill(pane_id: String, state: State<'_, Arc<SessionManager>>) {
    state.close_session(&pane_id, CloseReason::Explicit, true, None);
}

#[tauri::command]
#[allow(
    clippy::needless_pass_by_value,
    reason = "tauri command arguments are deserialized by value"
)]
pub(crate) fn pty_detach(pane_id: String, state: State<'_, Arc<SessionManager>>) {
    if let Some(session) = state.session(&pane_id) {
        // The main window is unmounting, possibly before a detached window
        // attaches over WebSocket. Release only the Tauri IPC forwarder; the
        // PTY and any remaining WebSocket clients keep running.
        if session.release_tauri_client() {
            session.set_status(SessionStatus::Detached { since: std::time::Instant::now() });
        }
    }
}

#[cfg(test)]
mod pty_spawn_tests {
    use super::*;

    #[test]
    fn unknown_pane_is_rejected_instead_of_recreated() {
        let manager = SessionManager::new();

        let error = session_for_tauri_attach(&manager, "closed-pane")
            .err()
            .expect("an unknown pane must not be recreated");

        assert_eq!(error.code, "session_unavailable");
        assert_eq!(manager.session_count(), 0);
        assert_eq!(manager.tab_count(), 0);
    }
}
