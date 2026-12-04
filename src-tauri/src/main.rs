#![cfg_attr(all(not(debug_assertions), windows), windows_subsystem = "windows")]
#![cfg_attr(
    test,
    allow(
        clippy::expect_used,
        clippy::needless_pass_by_value,
        clippy::redundant_closure,
        clippy::redundant_closure_for_method_calls,
        clippy::too_many_lines,
        clippy::uninlined_format_args,
        clippy::unwrap_used
    )
)]

use base64::Engine;
use dinotty_server::session::{
    CloseReason, SessionClientEvent, SessionManager, SessionStatus, TauriOnExit,
};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, OnceLock,
};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut};

mod autostart;
mod detached_windows;
mod embedded_server;
mod pointer_state;
mod preview_windows;
mod shutdown;
mod tray;
mod update_download;
mod window_actions;
mod window_geometry;
mod window_host;

static EMBEDDED_HTTP_PORT: OnceLock<u16> = OnceLock::new();
const BUILT_IN_DEFAULT_PORT: u16 = 8999;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum LaunchIntent {
    Interactive,
    Background,
    Server,
    Invalid,
}

impl LaunchIntent {
    fn parse(args: &[String]) -> Self {
        let background_count =
            args.iter().filter(|argument| argument.as_str() == "--background").count();
        let server_count = args.iter().filter(|argument| argument.as_str() == "--server").count();
        match (background_count, server_count) {
            (0, 0) => Self::Interactive,
            (1, 0) => Self::Background,
            (0, 1) => Self::Server,
            _ => Self::Invalid,
        }
    }
}

#[derive(Default)]
struct StartupExitState(AtomicBool);

impl StartupExitState {
    fn exit(&self, app: &AppHandle, code: i32) {
        self.0.store(true, Ordering::SeqCst);
        app.exit(code);
    }

    fn is_exiting(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

fn default_port() -> u16 {
    option_env!("DINOTTY_DEFAULT_PORT")
        .and_then(|s| s.parse().ok())
        .unwrap_or(BUILT_IN_DEFAULT_PORT)
}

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
struct PtySpawnError {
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
fn pty_spawn(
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
async fn pty_write(
    pane_id: String,
    data: String,
    claim_cols: Option<u16>,
    claim_rows: Option<u16>,
    state: State<'_, Arc<SessionManager>>,
) -> Result<(), String> {
    let session = state.sessions.get(&pane_id).ok_or("session not found")?.value().clone();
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
async fn pty_claim(
    pane_id: String,
    cols: u16,
    rows: u16,
    state: State<'_, Arc<SessionManager>>,
) -> Result<(), String> {
    let session = state.sessions.get(&pane_id).ok_or("session not found")?.value().clone();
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
fn pty_resize(
    pane_id: String,
    cols: u16,
    rows: u16,
    state: State<'_, Arc<SessionManager>>,
) -> Result<(), String> {
    let sessions = &state.sessions;
    let session = sessions.get(&pane_id).ok_or("session not found")?;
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
async fn pty_snapshot_request(
    pane_id: String,
    cols: u16,
    rows: u16,
    claim: Option<bool>,
    app: AppHandle,
    state: State<'_, Arc<SessionManager>>,
) -> Result<(), String> {
    let session = state.sessions.get(&pane_id).ok_or("session not found")?.value().clone();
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
fn pty_kill(pane_id: String, state: State<'_, Arc<SessionManager>>) {
    state.close_session(&pane_id, CloseReason::Explicit, true, None);
}

#[tauri::command]
#[allow(
    clippy::needless_pass_by_value,
    reason = "tauri command arguments are deserialized by value"
)]
fn pty_detach(pane_id: String, state: State<'_, Arc<SessionManager>>) {
    if let Some(entry) = state.sessions.get(&pane_id) {
        let session = Arc::clone(entry.value());
        // The main window is unmounting, possibly before a detached window
        // attaches over WebSocket. Release only the Tauri IPC forwarder; the
        // PTY and any remaining WebSocket clients keep running.
        if session.release_tauri_client() {
            session.set_status(SessionStatus::Detached { since: std::time::Instant::now() });
        }
    }
}

#[tauri::command]
fn embedded_http_origin() -> String {
    let port = EMBEDDED_HTTP_PORT.get().copied().unwrap_or_else(default_port);
    format!("http://127.0.0.1:{port}")
}

#[derive(Serialize)]
struct FetchResponse {
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
}

#[tauri::command]
async fn tauri_fetch(
    url: String,
    method: String,
    headers: Vec<(String, String)>,
    body: Option<String>,
) -> Result<FetchResponse, String> {
    let client = reqwest::Client::new();
    let method: Method = method.parse().map_err(|_| "invalid method")?;
    let mut req = client.request(method, &url);
    for (k, v) in headers {
        req = req.header(k, v);
    }
    if let Some(b) = body {
        req = req.body(b);
    }
    let resp = req.send().await.map_err(|e| e.to_string())?;
    let status = resp.status().as_u16();
    let headers: Vec<(String, String)> = resp
        .headers()
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_str().unwrap_or("").to_string()))
        .collect();
    let body = resp.text().await.map_err(|e| e.to_string())?;
    Ok(FetchResponse { status, headers, body })
}

#[derive(Deserialize)]
struct UploadFile {
    name: String,
    path: String,
    data: String, // base64-encoded
}

#[tauri::command]
async fn tauri_read_file(path: String) -> Result<String, String> {
    let bytes = tokio::fs::read(&path).await.map_err(|e| format!("read {path}: {e}"))?;
    Ok(base64::engine::general_purpose::STANDARD.encode(&bytes))
}

#[tauri::command]
async fn tauri_download(
    url: String,
    filename: String,
    headers: Vec<(String, String)>,
) -> Result<(), String> {
    let client = reqwest::Client::new();
    let mut req = client.get(&url);
    for (k, v) in headers {
        req = req.header(k, v);
    }
    let resp = req.send().await.map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    let bytes = resp.bytes().await.map_err(|e| e.to_string())?;

    let dialog =
        rfd::AsyncFileDialog::new().set_title("Save File").set_file_name(&filename).save_file();
    let file = dialog.await.ok_or("cancelled")?;
    tokio::fs::write(file.path(), &bytes).await.map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
async fn tauri_save_text(filename: String, content: String) -> Result<(), String> {
    let dialog =
        rfd::AsyncFileDialog::new().set_title("Save File").set_file_name(&filename).save_file();
    let file = dialog.await.ok_or("cancelled")?;
    tokio::fs::write(file.path(), content.as_bytes()).await.map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
async fn pick_upload_dir() -> Option<String> {
    rfd::AsyncFileDialog::new()
        .pick_folder()
        .await
        .map(|folder| folder.path().to_string_lossy().into_owned())
}

#[tauri::command]
async fn pick_workspace_dir(base: Option<String>) -> Option<String> {
    let mut dialog = rfd::AsyncFileDialog::new();
    let resolved = base
        .and_then(|base| {
            if let Some(rest) = base.strip_prefix("~/") {
                std::env::var_os("HOME").map(|home| std::path::PathBuf::from(home).join(rest))
            } else if base == "~" {
                std::env::var_os("HOME").map(std::path::PathBuf::from)
            } else {
                Some(std::path::PathBuf::from(base))
            }
        })
        .and_then(|path| path.canonicalize().ok().map(|c| dunce::simplified(&c).to_path_buf()))
        .filter(|path| path.is_dir())
        .or_else(|| {
            std::env::var_os("HOME").map(std::path::PathBuf::from).filter(|path| path.is_dir())
        });
    if let Some(dir) = resolved {
        dialog = dialog.set_directory(dir);
    }
    dialog
        .pick_folder()
        .await
        .map(|folder| dunce::simplified(folder.path()).to_string_lossy().into_owned())
}

#[tauri::command]
async fn tauri_upload(
    pane_id: String,
    dir: String,
    files: Vec<UploadFile>,
    cwd: Option<String>,
    token: Option<String>,
) -> Result<FetchResponse, String> {
    let port = EMBEDDED_HTTP_PORT.get().copied().unwrap_or_else(default_port);
    let mut url = format!(
        "http://127.0.0.1:{port}/api/workspace/upload?pane_id={}&dir={}",
        urlencoding::encode(&pane_id),
        urlencoding::encode(&dir),
    );
    if let Some(c) = cwd.as_deref().filter(|c| !c.is_empty()) {
        url.push_str("&cwd=");
        url.push_str(&urlencoding::encode(c));
    }

    let client = reqwest::Client::new();
    let mut form = reqwest::multipart::Form::new();

    for f in &files {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(&f.data)
            .map_err(|e| format!("base64 decode error for {}: {e}", f.name))?;
        let file_part = reqwest::multipart::Part::bytes(bytes)
            .file_name(f.name.clone())
            .mime_str("application/octet-stream")
            .map_err(|e| e.to_string())?;
        // path must precede file: backend reads fields in order and pairs
        // each path with the next file field.
        form = form.text("path", f.path.clone());
        form = form.part("file", file_part);
    }

    let mut req = client.post(&url).multipart(form);
    if let Some(t) = token {
        req = req.header("Authorization", format!("Bearer {t}"));
    }
    let resp = req.send().await.map_err(|e| e.to_string())?;
    let status = resp.status().as_u16();
    let headers: Vec<(String, String)> = resp
        .headers()
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_str().unwrap_or("").to_string()))
        .collect();
    let body = resp.text().await.map_err(|e| e.to_string())?;
    Ok(FetchResponse { status, headers, body })
}

/// macOS-only: read file paths from the drag pasteboard (`NSDragPboard`).
/// `WKWebView`'s HTML5 `DataTransfer` hides non-text types from JS, so we read
/// the OS pasteboard directly during a drop event to recover file paths
/// (e.g. `VSCode`'s tree-view drags put `public.file-url` + text here).
#[cfg(target_os = "macos")]
#[tauri::command]
#[allow(deprecated)] // NSFilenamesPboardType is deprecated but still the most reliable Finder signal
fn tauri_read_drag_pboard() -> Vec<String> {
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject};
    use objc2::ClassType;
    use objc2_app_kit::{
        NSFilenamesPboardType, NSPasteboard, NSPasteboardNameDrag, NSPasteboardTypeString,
    };
    use objc2_foundation::{NSArray, NSString, NSURL};

    // SAFETY: extern statics (NSPasteboardNameDrag, NSFilenamesPboardType,
    // NSPasteboardTypeString) come from AppKit and are valid for the program's
    // lifetime; `readObjectsForClasses:options:` with `[NSURL]` is a safe read.
    unsafe {
        let pb = NSPasteboard::pasteboardWithName(NSPasteboardNameDrag);
        let mut paths: Vec<String> = Vec::new();

        // 1. NSURL via readObjectsForClasses:options: — works for any app that
        //    provides public.file-url / public.url items (Finder, VSCode, etc.).
        let classes: Retained<NSArray<AnyClass>> = NSArray::from_slice(&[NSURL::class()]);
        if let Some(arr) = pb.readObjectsForClasses_options(&classes, None) {
            for obj in arr.to_vec() {
                if let Ok(url) = obj.downcast::<NSURL>() {
                    if url.isFileURL() {
                        if let Some(path) = url.to_file_path() {
                            let s = path.to_string_lossy().into_owned();
                            if !s.is_empty() {
                                paths.push(s);
                            }
                        }
                    }
                }
            }
        }

        // 2. NSFilenamesPboardType (deprecated but still used by Finder as a
        //    property list of path strings).
        if paths.is_empty() {
            if let Some(plist) = pb.propertyListForType(NSFilenamesPboardType) {
                if let Ok(arr) = plist.downcast::<NSArray<AnyObject>>() {
                    for item in arr.to_vec() {
                        if let Ok(s) = item.downcast::<NSString>() {
                            let p = s.to_string();
                            if !p.is_empty() {
                                paths.push(p);
                            }
                        }
                    }
                }
            }
        }

        // 3. text/plain fallback (some apps write the absolute path here and
        //    nothing else; WKWebView also hides this from JS in some cases).
        if paths.is_empty() {
            if let Some(s) = pb.stringForType(NSPasteboardTypeString) {
                let p = s.to_string();
                if !p.is_empty() {
                    paths.push(p);
                }
            }
        }

        paths
    }
}

#[cfg(not(target_os = "macos"))]
#[tauri::command]
fn tauri_read_drag_pboard() -> Vec<String> {
    Vec::new()
}

#[tauri::command]
#[allow(
    clippy::needless_pass_by_value,
    reason = "tauri command arguments are deserialized by value"
)]
fn set_window_title(title: String, window: tauri::Window) -> Result<(), String> {
    window.set_title(&title).map_err(|e| e.to_string())
}

/// Opens an absolute local path from the terminal context menu. Unlike
/// `update_download::reveal_downloaded_file` this accepts directories too —
/// terminal output names both files and directories. A directory opens itself
/// (revealing it would only select it inside its parent); a file is revealed
/// selected in its containing folder.
#[tauri::command]
#[allow(
    clippy::needless_pass_by_value,
    reason = "tauri command arguments are deserialized by value"
)]
fn reveal_path(path: String) -> Result<(), String> {
    let path = std::path::Path::new(&path);
    if !path.is_absolute() || !path.exists() {
        return Err("not_found".into());
    }
    if path.is_dir() {
        return update_download::open_path(path).map_err(|e| e.to_string());
    }
    dinotty_server::workspace::reveal_in_file_manager(path).map_err(|e| e.to_string())
}

#[allow(
    clippy::too_many_lines,
    reason = "process bootstrap keeps argument parsing, server mode and Tauri setup in launch order"
)]
fn main() {
    #[cfg(target_os = "macos")]
    dinotty_server::platform::terminal_env::prime_direct_command_path();
    let _log_guard = dinotty_server::settings::init_logging();

    let args: Vec<String> = std::env::args().collect();
    let launch_intent = LaunchIntent::parse(&args);
    let requested_port = parse_port(&args);
    let port = if requested_port == 0 {
        let port = match default_port() {
            0 => BUILT_IN_DEFAULT_PORT,
            port => port,
        };
        tracing::warn!("Port 0 is not supported; falling back to default port {port}");
        port
    } else {
        requested_port
    };
    let _ = EMBEDDED_HTTP_PORT.set(port);

    let manager = Arc::new(SessionManager::new());
    let shell_probe = Arc::new(dinotty_server::platform::shell_probe::ShellProbeService::new());
    if launch_intent == LaunchIntent::Server {
        dinotty_server::session::ledger::boot_sweep();
        let Ok(rt) = tokio::runtime::Runtime::new() else {
            tracing::error!("failed to create tokio runtime for server mode");
            return;
        };
        let mgr = Arc::clone(&manager);
        rt.block_on(async move {
            let listener = embedded_server::bind_listener(port)
                .unwrap_or_else(|e| panic!("failed to bind embedded server on port {port}: {e}"));
            // The reaper must run unconditionally — a bind failure or notifier-registration
            // ordering issue must never suppress it. Notification GC simply no-ops until
            // run_server registers a notifier.
            mgr.start_cleanup_task();
            embedded_server::run_server(listener, mgr, shell_probe).await;
        });
        return;
    }

    let Ok(runtime) = tokio::runtime::Runtime::new() else {
        tracing::error!("failed to create tokio runtime");
        return;
    };
    let _runtime_enter = runtime.enter();

    let mut context = tauri::generate_context!();
    if launch_intent != LaunchIntent::Interactive {
        for window in &mut context.config_mut().app.windows {
            if window.label == "main" {
                window.create = false;
            }
        }
    }

    tauri::Builder::default()
        // Keep one desktop instance so a second launch focuses the hidden/tray window instead
        // of racing the first process for the same port and global shortcut.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            match LaunchIntent::parse(&args) {
                LaunchIntent::Interactive => {
                    tracing::info!("Second interactive Dinotty launch detected");
                    window_actions::request_main_window(app, "second_instance");
                }
                LaunchIntent::Background => {
                    tracing::info!("Secondary background launch ignored");
                }
                LaunchIntent::Server | LaunchIntent::Invalid => {
                    tracing::warn!(?args, "Secondary launch has invalid desktop mode arguments");
                }
            }
        }))
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_clipboard_manager::init())
        .manage(manager.clone())
        .manage(shell_probe.clone())
        .manage(autostart::AutostartController::default())
        .manage(tray::state::TrayCapabilityState::default())
        .manage(tray::state::TrayMenuState::default())
        .manage(window_actions::MainWindowState::default())
        .manage(detached_windows::DetachedTabWindows::default())
        .manage(preview_windows::PreviewWindows::default())
        .manage(update_download::UpdateDownloadState::default())
        .manage(StartupExitState::default())
        .manage(shutdown::ShutdownCoordinator::new(manager.clone()))
        .setup(move |app| {
            if launch_intent == LaunchIntent::Invalid {
                tracing::error!(?args, "Invalid launch mode: mode flags must appear exactly once");
                app.state::<StartupExitState>().exit(app.handle(), 2);
                return Ok(());
            }
            if launch_intent == LaunchIntent::Background
                && !autostart::background_package_supported()
            {
                tracing::warn!("Background launch is unsupported for this package or location");
                app.state::<StartupExitState>().exit(app.handle(), 0);
                return Ok(());
            }

            #[cfg(target_os = "macos")]
            if launch_intent == LaunchIntent::Background {
                app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            }

            window_actions::initialize_existing_main_window(app.handle());
            let tray_capability = tray::install_tray(app);
            if launch_intent == LaunchIntent::Background && !tray_capability.is_available() {
                tracing::warn!(
                    "Background launch is exiting because the system tray is unavailable"
                );
                app.state::<StartupExitState>().exit(app.handle(), 0);
                return Ok(());
            }

            dinotty_server::session::ledger::boot_sweep();
            let mgr = Arc::clone(&manager);
            mgr.start_cleanup_task();
            match embedded_server::bind_listener(port) {
                Ok(listener) => {
                    let Ok(local_addr) = listener.local_addr() else {
                        tracing::error!("Bound embedded server listener has no address");
                        return Ok(());
                    };
                    let actual = local_addr.port();
                    // Redundant-by-design: run_server() also sets notify_port from its own
                    // local_addr once its future is first polled. We set it here too — synchronously,
                    // before spawn — so a Tauri `pty_spawn` IPC that fires before the spawned task's
                    // first poll still reads the real port (not 0). Do NOT remove either set.
                    mgr.set_notify_port(actual);
                    tauri::async_runtime::spawn(embedded_server::run_server(
                        listener,
                        mgr,
                        shell_probe.clone(),
                    ));
                    tracing::info!("Desktop mode: embedded server on port {}", actual);
                }
                Err(e) => {
                    tracing::error!(
                        "Failed to bind embedded server on port {}: {}; notifications disabled",
                        port,
                        e
                    );
                }
            }

            // Register global shortcut for Quake-mode toggle (Ctrl+Shift+`)
            if let Err(error) = app.global_shortcut().on_shortcut(
                Shortcut::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::Backquote),
                move |app, _shortcut, event| {
                    if event.state == tauri_plugin_global_shortcut::ShortcutState::Pressed {
                        if let Err(error) = window_actions::toggle_main_window_checked(app) {
                            tracing::warn!(%error, "global shortcut window toggle failed");
                        }
                    }
                },
            ) {
                tracing::warn!(%error, "global shortcut registration failed");
            }

            Ok(())
        })
        .on_window_event(|window, event| {
            // Detached tab windows have their own lifecycle: closing one
            // returns the tab to the main window and never triggers the quit
            // dialog. Main-window behavior below stays untouched.
            if detached_windows::handle_detached_window_event(window, event) {
                return;
            }
            // Preview windows close like detached ones: no server state to
            // prompt about, so keep the main window's quit dialog out of it.
            if preview_windows::handle_preview_window_event(window, event) {
                return;
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.app_handle().state::<shutdown::ShutdownCoordinator>().is_finalizing() {
                    return;
                }
                api.prevent_close();
                let _ = window.emit("window-close-requested", ());
            }
        })
        .invoke_handler(tauri::generate_handler![
            pty_spawn,
            pty_write,
            pty_resize,
            pty_claim,
            pty_snapshot_request,
            pty_kill,
            pty_detach,
            embedded_http_origin,
            tauri_fetch,
            tauri_upload,
            tauri_read_file,
            tauri_download,
            tauri_save_text,
            tauri_read_drag_pboard,
            pick_upload_dir,
            pick_workspace_dir,
            update_download::download_update_asset,
            update_download::cancel_update_download,
            update_download::reveal_downloaded_file,
            update_download::open_downloaded_file,
            shutdown::request_desktop_quit,
            shutdown::desktop_quit_ack,
            window_actions::desktop_capabilities,
            window_actions::hide_main_window,
            detached_windows::open_tab_window,
            detached_windows::focus_tab_window,
            detached_windows::list_detached_tab_windows,
            detached_windows::close_tab_window,
            preview_windows::open_preview_window,
            preview_windows::close_preview_window,
            pointer_state::pointer_buttons_down,
            window_actions::open_system_tray_settings,
            autostart::autostart_status,
            autostart::set_autostart,
            set_window_title,
            reveal_path,
        ])
        .build(context)
        .unwrap_or_else(|error| {
            tracing::error!(%error, "error building tauri application");
            std::process::exit(1)
        })
        .run(move |app_handle, event| {
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = &event {
                window_actions::reveal_main_window(app_handle);
            }

            match event {
                tauri::RunEvent::ExitRequested { code, api, .. } => {
                    if code == Some(tauri::RESTART_EXIT_CODE) {
                        return;
                    }
                    if app_handle.state::<StartupExitState>().is_exiting() {
                        return;
                    }
                    let coordinator = app_handle.state::<shutdown::ShutdownCoordinator>();
                    if !coordinator.is_finalizing() {
                        api.prevent_exit();
                        coordinator.request_quit(app_handle, "system");
                    }
                }
                tauri::RunEvent::Exit => {
                    app_handle.state::<shutdown::ShutdownCoordinator>().force_cleanup();
                }
                _ => {}
            }

            #[cfg(not(target_os = "macos"))]
            let _ = app_handle;
        });
}

fn parse_port(args: &[String]) -> u16 {
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--port" | "-p" => {
                if let Some(v) = args.get(i + 1) {
                    return v.parse().unwrap_or_else(|_| default_port());
                }
            }
            s if s.starts_with("--port=") => {
                return s[7..].parse().unwrap_or_else(|_| default_port());
            }
            _ => {}
        }
        i += 1;
    }
    default_port()
}

#[cfg(test)]
mod launch_tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn launch_intent_is_orthogonal_to_port_arguments() {
        assert_eq!(LaunchIntent::parse(&args(&["dinotty"])), LaunchIntent::Interactive);
        assert_eq!(
            LaunchIntent::parse(&args(&["dinotty", "--background", "--port", "9000"])),
            LaunchIntent::Background
        );
        assert_eq!(
            LaunchIntent::parse(&args(&["dinotty", "-p", "9000", "--server"])),
            LaunchIntent::Server
        );
    }

    #[test]
    fn repeated_or_conflicting_mode_flags_are_invalid() {
        assert_eq!(
            LaunchIntent::parse(&args(&["dinotty", "--background", "--background"])),
            LaunchIntent::Invalid
        );
        assert_eq!(
            LaunchIntent::parse(&args(&["dinotty", "--server", "--server"])),
            LaunchIntent::Invalid
        );
        assert_eq!(
            LaunchIntent::parse(&args(&["dinotty", "--background", "--server"])),
            LaunchIntent::Invalid
        );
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
        assert!(manager.sessions.is_empty());
        assert!(manager.tab_layouts.is_empty());
    }
}
