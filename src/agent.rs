#![allow(
    clippy::too_many_lines,
    clippy::unused_async,
    clippy::needless_pass_by_value,
    clippy::missing_errors_doc,
    clippy::missing_panics_doc,
    clippy::must_use_candidate,
    clippy::manual_let_else
)]
use crate::audit::AuditState;
use crate::error::AppError;
use crate::session::SessionManager;
use crate::settings::SettingsState;
use crate::token::{TokenInfo, TokenState};
use axum::{
    extract::{
        ws::{Message, WebSocket},
        ConnectInfo, Query, State, WebSocketUpgrade,
    },
    http::{HeaderName, HeaderValue, StatusCode},
    response::IntoResponse,
    Json,
};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::{mpsc, RwLock};

/// Maximum concurrent run requests per token.
const MAX_CONCURRENT_RUNS: usize = 10;
/// Default timeout for agent run (5 minutes).
const DEFAULT_TIMEOUT_MS: u64 = 300_000;
/// Maximum timeout (1 hour).
const MAX_TIMEOUT_MS: u64 = 3_600_000;

/// Shared state for tracking concurrent runs per token.
pub type AgentRunLimiter = Arc<RwLock<HashMap<String, usize>>>;

#[derive(Clone)]
pub struct AgentState {
    pub manager: Arc<SessionManager>,
    pub settings: SettingsState,
    pub tokens: TokenState,
    pub audit: AuditState,
    pub run_limiter: AgentRunLimiter,
}

// ── Request/Response Types ──

#[derive(Deserialize)]
pub struct AgentRunRequest {
    pub command: String,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub env: Option<HashMap<String, String>>,
    #[serde(default)]
    pub timeout: Option<u64>,
    #[serde(default)]
    pub pane_id: Option<String>,
    #[serde(default = "default_true")]
    pub strip_ansi: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Serialize)]
pub struct AgentRunResponse {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub duration: u64,
    pub pane_id: String,
    pub method: String,
}

#[derive(Serialize)]
pub struct AgentErrorResponse {
    pub error: AgentError,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub partial_stdout: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pane_id: Option<String>,
}

#[derive(Serialize)]
pub struct AgentError {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<serde_json::Value>,
}

#[derive(Deserialize)]
pub struct AgentSendRequest {
    pub command: String,
    #[serde(default)]
    pub pane_id: Option<String>,
}

#[derive(Deserialize)]
pub struct AgentReadQuery {
    #[serde(default = "default_active")]
    pub pane_id: String,
    #[serde(default)]
    pub scrollback: Option<usize>,
    #[serde(default = "default_true")]
    pub strip_ansi: bool,
}

fn default_active() -> String {
    "active".into()
}

#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize)]
pub struct AgentReadResponse {
    pub pane_id: String,
    pub lines: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typegen", ts(optional))]
    pub scrollback: Option<Vec<String>>,
    pub cursor: CursorInfo,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typegen", ts(optional))]
    pub cwd: Option<String>,
}

#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize)]
pub struct AgentSendResponse {
    pub ok: bool,
    pub pane_id: String,
}

#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize)]
pub struct CursorInfo {
    #[cfg_attr(feature = "typegen", ts(type = "number"))]
    pub row: usize,
    #[cfg_attr(feature = "typegen", ts(type = "number"))]
    pub col: usize,
}

// ── Helper: resolve pane_id ──

fn resolve_pane_id(requested: Option<&str>, manager: &SessionManager) -> Option<String> {
    match requested {
        Some("auto") | None => {
            // Use active pane or first available
            manager
                .active_pane_id
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone()
                .filter(|id| manager.session_exists(id))
                .or_else(|| manager.session_ids().into_iter().next())
        }
        Some(id) if manager.session_exists(id) => Some(id.to_string()),
        _ => None,
    }
}

fn resolve_pane_id_from_str(requested: &str, manager: &SessionManager) -> Option<String> {
    if requested == "active" || requested.is_empty() {
        resolve_pane_id(None, manager)
    } else {
        resolve_pane_id(Some(requested), manager)
    }
}

/// Strip ANSI escape sequences from a string.
#[must_use]
pub fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            // Skip escape sequence
            if chars.peek() == Some(&'[') {
                chars.next();
                while let Some(&nc) = chars.peek() {
                    if nc.is_ascii_alphabetic() || nc == 'm' {
                        chars.next();
                        break;
                    }
                    chars.next();
                }
            } else if chars.peek() == Some(&']') {
                // OSC sequence — skip until ST or BEL
                chars.next();
                while let Some(nc) = chars.next() {
                    if nc == '\x07' || nc == '\u{009c}' {
                        break;
                    }
                    if nc == '\x1b' && chars.peek() == Some(&'\\') {
                        chars.next();
                        break;
                    }
                }
            } else if chars.peek().is_some_and(|&c| matches!(c, 'P' | 'X' | '^' | '_')) {
                // DCS/SOS/PM/APC string — only ST terminates it. BEL is not a
                // valid terminator for these (that xterm extension is OSC-only).
                chars.next();
                while let Some(nc) = chars.next() {
                    if nc == '\u{009c}' {
                        break;
                    }
                    if nc == '\x1b' && chars.peek() == Some(&'\\') {
                        chars.next();
                        break;
                    }
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

// ── POST /api/sessions/:pane_id/run ──

#[expect(clippy::expect_used, reason = "serializing an agent response is infallible")]
pub async fn sessions_run(
    State(state): State<AgentState>,
    axum::Extension(token_info): axum::Extension<TokenInfo>,
    Json(req): Json<AgentRunRequest>,
) -> impl IntoResponse {
    // Check open_api setting
    {
        let s = state.settings.read().await;
        if !s.open_api.enabled {
            return error_response(
                StatusCode::FORBIDDEN,
                "CAPABILITY_DENIED",
                "Agent API is disabled. Enable open_api in settings.",
            );
        }
    }

    // Check capability
    if !token_info.has_capability("terminal:write") {
        return error_response(
            StatusCode::FORBIDDEN,
            "CAPABILITY_DENIED",
            "Token lacks terminal:write capability",
        );
    }

    // Validate timeout
    let timeout = req.timeout.unwrap_or(DEFAULT_TIMEOUT_MS).min(MAX_TIMEOUT_MS);
    if req.timeout.is_some_and(|t| t > MAX_TIMEOUT_MS) {
        return error_response(
            StatusCode::BAD_REQUEST,
            "INVALID_REQUEST",
            &format!("timeout exceeds maximum of {MAX_TIMEOUT_MS}ms"),
        );
    }

    // Resolve pane
    let pane_id = match resolve_pane_id(req.pane_id.as_deref(), &state.manager) {
        Some(id) => id,
        None => {
            return error_response(StatusCode::NOT_FOUND, "NOT_FOUND", "No active terminal session")
        }
    };

    if !token_info.check_scope("terminal:write", &pane_id) {
        return error_response(
            StatusCode::FORBIDDEN,
            "SCOPE_DENIED",
            &format!("Token terminal:write scope does not include pane {pane_id}"),
        );
    }

    // Acquire run slot
    {
        let mut limiter = state.run_limiter.write().await;
        let count = limiter.entry("default".into()).or_insert(0);
        if *count >= MAX_CONCURRENT_RUNS {
            return error_response_with_headers(
                StatusCode::TOO_MANY_REQUESTS,
                "RATE_LIMITED",
                &format!("Maximum {MAX_CONCURRENT_RUNS} concurrent runs"),
                vec![("Retry-After", "5")],
            );
        }
        *count += 1;
    }

    // Execute the command
    let result = execute_command(&state, &pane_id, &req.command, timeout).await;

    // Release run slot
    {
        let mut limiter = state.run_limiter.write().await;
        if let Some(count) = limiter.get_mut("default") {
            *count = count.saturating_sub(1);
        }
    }

    match result {
        Ok(resp) => {
            // Audit log (only for agent tokens; global/session-cookie callers are trusted UI users)
            if !token_info.is_global {
                state.audit.record(
                    "agent",
                    "terminal:execute",
                    &pane_id,
                    serde_json::json!({
                        "command": req.command,
                        "exit_code": resp.exit_code,
                        "duration": resp.duration,
                    }),
                );
            }
            (
                StatusCode::OK,
                Json(serde_json::to_value(&resp).expect("serialization is infallible")),
            )
                .into_response()
        }
        Err((status, err)) => error_response(status, &err.code, &err.message),
    }
}

async fn execute_command(
    state: &AgentState,
    pane_id: &str,
    command: &str,
    timeout_ms: u64,
) -> Result<AgentRunResponse, (StatusCode, AgentError)> {
    let session = state.manager.session(pane_id).ok_or_else(|| {
        (
            StatusCode::NOT_FOUND,
            AgentError {
                code: "NOT_FOUND".into(),
                message: "Pane not found".into(),
                details: None,
            },
        )
    })?;

    // Send command + newline
    {
        // Clear any pending command tracking and start fresh
        session
            .screen
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .begin_command_tracking();

        let cmd = format!("{command}\n");
        session.write_input_sync(cmd.as_bytes()).map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                AgentError {
                    code: "INTERNAL_ERROR".into(),
                    message: format!("Failed to write to PTY: {e}"),
                    details: None,
                },
            )
        })?;
    }

    // Wait for command completion via OSC 133 or timeout
    let start = Instant::now();
    let timeout = std::time::Duration::from_millis(timeout_ms);
    let poll_interval = std::time::Duration::from_millis(50);

    loop {
        tokio::time::sleep(poll_interval).await;

        // Check for command results from OSC 133
        let results = session
            .screen
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .drain_command_results();
        if let Some(result) = results.into_iter().next() {
            let stdout = session
                .screen
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take_command_output();
            return Ok(AgentRunResponse {
                exit_code: result.exit_code,
                stdout,
                stderr: String::new(),
                duration: result.duration_ms,
                pane_id: pane_id.to_string(),
                method: result.method,
            });
        }

        // Check for prompt detection fallback (after 100ms silence)
        {
            let mut screen =
                session.screen.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if screen.should_check_prompt() {
                if let Some(result) = screen.detect_prompt() {
                    let stdout = screen.take_command_output();
                    return Ok(AgentRunResponse {
                        exit_code: result.exit_code,
                        stdout,
                        stderr: String::new(),
                        duration: result.duration_ms,
                        pane_id: pane_id.to_string(),
                        method: result.method,
                    });
                }
            }
        }

        // Check timeout
        if start.elapsed() >= timeout {
            // Force-finish command tracking
            let (stdout, result) = session
                .screen
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .finish_command_tracking(-1);

            return Ok(AgentRunResponse {
                exit_code: -1,
                stdout,
                stderr: String::new(),
                duration: result.duration_ms,
                pane_id: pane_id.to_string(),
                method: "timeout".into(),
            });
        }
    }
}

// ── POST /api/sessions/:pane_id/send ──

pub async fn sessions_send(
    State(state): State<AgentState>,
    axum::Extension(token_info): axum::Extension<TokenInfo>,
    Json(req): Json<AgentSendRequest>,
) -> impl IntoResponse {
    {
        let s = state.settings.read().await;
        if !s.open_api.enabled {
            return error_response(
                StatusCode::FORBIDDEN,
                "CAPABILITY_DENIED",
                "Agent API is disabled",
            );
        }
    }

    if !token_info.has_capability("terminal:write") {
        return error_response(
            StatusCode::FORBIDDEN,
            "CAPABILITY_DENIED",
            "Token lacks terminal:write capability",
        );
    }

    let pane_id = match resolve_pane_id(req.pane_id.as_deref(), &state.manager) {
        Some(id) => id,
        None => {
            return error_response(StatusCode::NOT_FOUND, "NOT_FOUND", "No active terminal session")
        }
    };

    if !token_info.check_scope("terminal:write", &pane_id) {
        return error_response(
            StatusCode::FORBIDDEN,
            "SCOPE_DENIED",
            &format!("Token terminal:write scope does not include pane {pane_id}"),
        );
    }

    match state.manager.session(&pane_id) {
        Some(session) => {
            let cmd = format!("{}\n", req.command);
            if let Err(e) = session.write_input_sync(cmd.as_bytes()) {
                return error_response(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "INTERNAL_ERROR",
                    &format!("Write failed: {e}"),
                );
            }
            if !token_info.is_global {
                state.audit.record(
                    "agent",
                    "terminal:send",
                    &pane_id,
                    serde_json::json!({"command": req.command}),
                );
            }
            (StatusCode::OK, Json(AgentSendResponse { ok: true, pane_id })).into_response()
        }
        None => error_response(StatusCode::NOT_FOUND, "NOT_FOUND", "Pane not found"),
    }
}

// ── GET /api/sessions/:pane_id/read ──

pub async fn sessions_read(
    State(state): State<AgentState>,
    axum::Extension(token_info): axum::Extension<TokenInfo>,
    Query(q): Query<AgentReadQuery>,
) -> impl IntoResponse {
    {
        let s = state.settings.read().await;
        if !s.open_api.enabled {
            return error_response(
                StatusCode::FORBIDDEN,
                "CAPABILITY_DENIED",
                "Agent API is disabled",
            );
        }
    }

    if !token_info.has_capability("terminal:read") {
        return error_response(
            StatusCode::FORBIDDEN,
            "CAPABILITY_DENIED",
            "Token lacks terminal:read capability",
        );
    }

    let pane_id = match resolve_pane_id_from_str(&q.pane_id, &state.manager) {
        Some(id) => id,
        None => {
            return error_response(StatusCode::NOT_FOUND, "NOT_FOUND", "No active terminal session")
        }
    };

    if !token_info.check_scope("terminal:read", &pane_id) {
        return error_response(
            StatusCode::FORBIDDEN,
            "SCOPE_DENIED",
            &format!("Token terminal:read scope does not include pane {pane_id}"),
        );
    }

    match state.manager.session(&pane_id) {
        Some(session) => {
            let screen = session.screen.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let lines_raw = screen.snapshot_plain();
            let lines = if q.strip_ansi { strip_ansi(&lines_raw) } else { lines_raw };
            let lines: Vec<String> = lines.split('\n').map(String::from).collect();

            let scrollback = q.scrollback.map(|n| {
                let raw = screen.snapshot_scrollback_plain(Some(n.min(10000)));
                if q.strip_ansi {
                    raw.iter().map(|s| strip_ansi(s)).collect()
                } else {
                    raw
                }
            });

            let (cols, rows) =
                *session.size.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let _ = (cols, rows);

            let cursor = {
                let (row, col) = screen.cursor_position();
                CursorInfo { row, col }
            };

            let cwd = session.cwd_for_workspace().and_then(|path| path.to_str().map(String::from));

            (StatusCode::OK, Json(AgentReadResponse { pane_id, lines, scrollback, cursor, cwd }))
                .into_response()
        }
        None => error_response(StatusCode::NOT_FOUND, "NOT_FOUND", "Pane not found"),
    }
}

// ── WS /ws/events ──

pub async fn events_ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<AgentState>,
    State(settings): State<SettingsState>,
    axum::Extension(token_info): axum::Extension<TokenInfo>,
    ConnectInfo(addr): ConnectInfo<std::net::SocketAddr>,
    headers: axum::http::HeaderMap,
) -> impl IntoResponse {
    let s = settings.read().await;
    let allowed_origins = s.auth.allowed_origins.clone();
    let trusted_proxies = s.auth.trusted_proxies.clone();
    drop(s);
    let real_ip = crate::auth::real_client_ip(&headers, addr.ip(), &trusted_proxies);
    if !crate::auth::check_ws_origin(&headers, &allowed_origins, real_ip, &trusted_proxies) {
        return StatusCode::FORBIDDEN.into_response();
    }
    ws.on_upgrade(move |socket| handle_agent_ws(socket, state, token_info)).into_response()
}

/// Only events the token could otherwise read (via `terminal:read` pane scopes
/// or `workspace:read` path scopes) are forwarded. Events without a pane or
/// path subject — auth codes, login failures, plugin events — stay with the
/// global token and session-cookie clients.
fn event_visible_to_token(event: &crate::events::BusEvent, token: &TokenInfo) -> bool {
    use crate::events::BusEvent;
    if token.is_global {
        return true;
    }
    match event {
        BusEvent::CommandFinished { pane_id, .. }
        | BusEvent::SessionCreated { pane_id, .. }
        | BusEvent::SessionClosed { pane_id, .. }
        | BusEvent::Notify { pane_id, .. }
        | BusEvent::TabCreated { pane_id, .. } => token.check_scope("terminal:read", pane_id),
        BusEvent::FileChanged { path, .. } => {
            let path = std::path::Path::new(path);
            let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
            token.check_path_scope("workspace:read", &canonical)
        }
        BusEvent::TabClosed { .. }
        | BusEvent::VerificationCode { .. }
        | BusEvent::VerificationCodeConsumed { .. }
        | BusEvent::AuthLoginFailed { .. }
        | BusEvent::Custom { .. }
        | BusEvent::ProcessExited { .. }
        | BusEvent::PluginChanged { .. } => false,
    }
}

/// The WebSocket `run` message executes in a pane just like
/// `POST /api/sessions/:pane_id/run`, so it needs the same capability and
/// `terminal:write` pane scope.
fn authorize_ws_run(token_info: &TokenInfo, pane_id: &str) -> Result<(), (&'static str, String)> {
    if !token_info.has_capability("terminal:write") {
        return Err(("CAPABILITY_DENIED", "Token lacks terminal:write capability".into()));
    }
    if !token_info.check_scope("terminal:write", pane_id) {
        return Err((
            "SCOPE_DENIED",
            format!("Token terminal:write scope does not include pane {pane_id}"),
        ));
    }
    Ok(())
}

#[expect(clippy::expect_used, reason = "serializing an agent event is infallible")]
async fn handle_agent_ws(socket: WebSocket, state: AgentState, token_info: TokenInfo) {
    let (ws_tx, mut ws_rx) = socket.split();
    let (ws_out_tx, mut ws_out_rx) = mpsc::unbounded_channel::<Message>();

    // Writer task
    let writer_task = tokio::spawn(async move {
        let mut ws_tx = ws_tx;
        while let Some(msg) = ws_out_rx.recv().await {
            if ws_tx.send(msg).await.is_err() {
                break;
            }
        }
    });

    // Ping task
    let ping_tx = ws_out_tx.clone();
    let ping_task = tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(30));
        interval.tick().await;
        loop {
            interval.tick().await;
            if ping_tx.send(Message::Ping(vec![])).is_err() {
                break;
            }
        }
    });

    // Subscribe to event bus
    let mut event_rx = state.manager.event_bus.subscribe();

    // Event forwarding task
    let evt_ws_out = ws_out_tx.clone();
    let evt_token = token_info.clone();
    let evt_task = tokio::spawn(async move {
        while let Ok(event) = event_rx.recv().await {
            if !event_visible_to_token(&event, &evt_token) {
                continue;
            }
            let msg = serde_json::json!({
                "type": "event",
                "event": event,
            });
            if evt_ws_out
                .send(Message::Text(
                    serde_json::to_string(&msg).expect("serialization is infallible"),
                ))
                .is_err()
            {
                break;
            }
        }
    });

    // Track running commands for this connection
    let running_commands: Arc<RwLock<HashMap<String, bool>>> =
        Arc::new(RwLock::new(HashMap::new()));

    // Process incoming messages
    while let Some(Ok(msg)) = ws_rx.next().await {
        match msg {
            Message::Text(text) => {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) {
                    let msg_type = val.get("type").and_then(|v| v.as_str()).unwrap_or("");
                    match msg_type {
                        "run" => {
                            let id =
                                val.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
                            let command = val
                                .get("command")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string();
                            let timeout = val
                                .get("timeout")
                                .and_then(serde_json::Value::as_u64)
                                .unwrap_or(DEFAULT_TIMEOUT_MS)
                                .min(MAX_TIMEOUT_MS);

                            let ws_out = ws_out_tx.clone();
                            let st = state.clone();
                            let running = running_commands.clone();
                            let id_clone = id.clone();
                            let run_token = token_info.clone();

                            tokio::spawn(async move {
                                running.write().await.insert(id_clone.clone(), true);

                                let pane_id = if let Some(p) = resolve_pane_id(None, &st.manager) {
                                    p
                                } else {
                                    let err = serde_json::json!({"type": "error", "id": id_clone, "error": {"code": "NOT_FOUND", "message": "No active session"}});
                                    let _ = ws_out.send(Message::Text(err.to_string()));
                                    running.write().await.remove(&id_clone);
                                    return;
                                };

                                if let Err((code, message)) = authorize_ws_run(&run_token, &pane_id)
                                {
                                    let err = serde_json::json!({
                                        "type": "error",
                                        "id": id_clone,
                                        "error": {"code": code, "message": message},
                                    });
                                    let _ = ws_out.send(Message::Text(err.to_string()));
                                    running.write().await.remove(&id_clone);
                                    return;
                                }

                                match execute_command(&st, &pane_id, &command, timeout).await {
                                    Ok(resp) => {
                                        let result = serde_json::json!({
                                            "type": "result",
                                            "id": id_clone,
                                            "exit_code": resp.exit_code,
                                            "stdout": resp.stdout,
                                            "stderr": resp.stderr,
                                            "duration": resp.duration,
                                            "pane_id": resp.pane_id,
                                            "method": resp.method,
                                        });
                                        let _ = ws_out.send(Message::Text(result.to_string()));
                                    }
                                    Err((_, err)) => {
                                        let msg = serde_json::json!({"type": "error", "id": id_clone, "error": err});
                                        let _ = ws_out.send(Message::Text(msg.to_string()));
                                    }
                                }
                                running.write().await.remove(&id_clone);
                            });
                        }
                        "subscribe" => {
                            // Client subscribes to specific events — already handled by event forwarding
                            let ack = serde_json::json!({"type": "subscribed"});
                            let _ = ws_out_tx.send(Message::Text(ack.to_string()));
                        }
                        "ping" => {
                            let _ = ws_out_tx.send(Message::Text(r#"{"type":"pong"}"#.to_string()));
                        }
                        _ => {}
                    }
                }
            }
            Message::Ping(data) => {
                let _ = ws_out_tx.send(Message::Pong(data));
            }
            Message::Close(_) => break,
            _ => {}
        }
    }

    writer_task.abort();
    ping_task.abort();
    evt_task.abort();
}

// ── Error helpers ──

fn error_response(status: StatusCode, code: &str, message: &str) -> axum::response::Response {
    AppError::new(status, code, message).into_response()
}

fn error_response_with_headers(
    status: StatusCode,
    code: &str,
    message: &str,
    headers: Vec<(&str, &str)>,
) -> axum::response::Response {
    let mut error = AppError::new(status, code, message);
    for (name, value) in headers {
        if let (Ok(name), Ok(value)) =
            (HeaderName::from_bytes(name.as_bytes()), HeaderValue::from_str(value))
        {
            error = error.with_header(name, value);
        }
    }
    error.into_response()
}

#[cfg(test)]
mod tests {
    use super::{
        authorize_ws_run, error_response, error_response_with_headers, event_visible_to_token,
        strip_ansi,
    };
    use crate::events::BusEvent;
    use crate::token::TokenInfo;
    use std::collections::{HashMap, HashSet};

    fn scoped_token(cap: &str, scopes: Vec<(&str, Vec<&str>)>) -> TokenInfo {
        TokenInfo {
            token_id: "test".into(),
            is_global: false,
            capabilities: HashSet::from([cap.to_string()]),
            scopes: scopes
                .into_iter()
                .map(|(name, entries)| {
                    (name.to_string(), entries.into_iter().map(str::to_string).collect())
                })
                .collect::<HashMap<_, _>>(),
        }
    }

    fn command_finished(pane_id: &str) -> BusEvent {
        BusEvent::CommandFinished {
            pane_id: pane_id.into(),
            command: "true".into(),
            exit_code: 0,
            duration_ms: 1,
            stdout: "sensitive output".into(),
            method: "shell_integration".into(),
        }
    }

    #[test]
    fn pane_events_follow_terminal_read_scope() {
        let token = scoped_token("terminal:read", vec![("terminal:read", vec!["pane-1"])]);

        assert!(event_visible_to_token(&command_finished("pane-1"), &token));
        assert!(!event_visible_to_token(&command_finished("pane-2"), &token));
        assert!(event_visible_to_token(
            &BusEvent::SessionCreated { pane_id: "pane-1".into(), shell_type: "zsh".into() },
            &token
        ));
        assert!(!event_visible_to_token(
            &BusEvent::SessionClosed { pane_id: "pane-2".into(), exit_code: None },
            &token
        ));
        assert!(event_visible_to_token(
            &BusEvent::TabCreated { tab_id: "tab-1".into(), pane_id: "pane-1".into() },
            &token
        ));
        assert!(!event_visible_to_token(
            &BusEvent::Notify {
                pane_id: "pane-2".into(),
                title: None,
                body: "other pane".into(),
                notification_type: "notify".into(),
                severity: "info".into(),
                occurred_at: 1,
            },
            &token
        ));
    }

    #[test]
    fn unscoped_events_stay_with_global_tokens() {
        let global = TokenInfo::global();
        let agent = scoped_token("terminal:read", vec![]);
        let events = [
            BusEvent::TabClosed { tab_id: "tab-1".into() },
            BusEvent::VerificationCode {
                request_id: "req".into(),
                code: "123456".into(),
                occurred_at: 1,
            },
            BusEvent::VerificationCodeConsumed {
                request_id: "req".into(),
                ip: "127.0.0.1".into(),
                user_agent: None,
                occurred_at: 1,
            },
            BusEvent::AuthLoginFailed {
                ip: "127.0.0.1".into(),
                reason: "bad token".into(),
                attempt_count: 1,
                locked_until: None,
            },
            BusEvent::Custom {
                plugin_id: "plugin".into(),
                event_name: "custom".into(),
                data: serde_json::json!({"secret": 1}),
            },
            BusEvent::ProcessExited { plugin_id: "plugin".into(), pid: 1, exit_code: Some(0) },
            BusEvent::PluginChanged { plugin_id: "plugin".into(), change: "installed".into() },
        ];

        for event in events {
            assert!(event_visible_to_token(&event, &global), "global token must see {event:?}");
            assert!(!event_visible_to_token(&event, &agent), "agent token must not see {event:?}");
        }
    }

    #[test]
    fn file_events_follow_workspace_scope() {
        let cwd = std::env::current_dir().unwrap().canonicalize().unwrap();
        let inside = cwd.join("Cargo.toml");
        assert!(inside.exists(), "test expects to run inside the crate root");
        let token =
            scoped_token("workspace:read", vec![("workspace:read", vec![cwd.to_str().unwrap()])]);

        assert!(event_visible_to_token(
            &BusEvent::FileChanged {
                path: inside.to_string_lossy().into(),
                change_type: "changed".into(),
            },
            &token
        ));
        assert!(!event_visible_to_token(
            &BusEvent::FileChanged {
                path: "/definitely/outside/the/scope/file".into(),
                change_type: "changed".into(),
            },
            &token
        ));
    }

    #[test]
    fn ws_run_requires_write_capability_and_pane_scope() {
        let read_only = scoped_token("terminal:read", vec![]);
        assert_eq!(authorize_ws_run(&read_only, "pane-1").unwrap_err().0, "CAPABILITY_DENIED");

        let scoped = scoped_token("terminal:write", vec![("terminal:write", vec!["pane-1"])]);
        assert!(authorize_ws_run(&scoped, "pane-1").is_ok());
        assert_eq!(authorize_ws_run(&scoped, "pane-2").unwrap_err().0, "SCOPE_DENIED");

        assert!(authorize_ws_run(&TokenInfo::global(), "pane-2").is_ok());
    }

    #[tokio::test]
    async fn a_rate_limit_keeps_its_retry_after_under_the_envelope() {
        let response = error_response_with_headers(
            axum::http::StatusCode::TOO_MANY_REQUESTS,
            "RATE_LIMITED",
            "Maximum 4 concurrent runs",
            vec![("Retry-After", "5")],
        );
        assert_eq!(response.status(), axum::http::StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(response.headers().get("retry-after").unwrap(), "5");
        let body = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["error"]["code"], "RATE_LIMITED");
        assert_eq!(body["error"]["message"], "Maximum 4 concurrent runs");
    }

    #[tokio::test]
    async fn an_agent_refusal_uses_the_envelope() {
        let response =
            error_response(axum::http::StatusCode::FORBIDDEN, "CAPABILITY_DENIED", "denied");
        let body = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["error"]["code"], "CAPABILITY_DENIED");
        assert_eq!(body["error"]["message"], "denied");
    }

    #[test]
    fn strip_ansi_removes_apc_payload_terminated_by_st() {
        assert_eq!(strip_ansi("a\u{1b}_pi:c\u{1b}\\b"), "ab");
        assert_eq!(strip_ansi("a\u{1b}_pi:c\u{009c}b"), "ab");
    }

    #[test]
    fn strip_ansi_does_not_treat_bel_as_a_string_terminator() {
        // BEL only ends OSC; an APC payload runs until ST.
        assert_eq!(strip_ansi("a\u{1b}_pi:c\x07b"), "a");
        assert_eq!(strip_ansi("a\u{1b}_pi:c\x07b\u{1b}\\c"), "ac");
    }

    #[test]
    fn strip_ansi_removes_dcs_sos_pm_payloads() {
        assert_eq!(strip_ansi("a\u{1b}P1;2|dcs\u{1b}\\b"), "ab");
        assert_eq!(strip_ansi("a\u{1b}Xsos\u{1b}\\b"), "ab");
        assert_eq!(strip_ansi("a\u{1b}^pm\u{1b}\\b"), "ab");
    }

    #[test]
    fn strip_ansi_still_accepts_bel_for_osc() {
        assert_eq!(strip_ansi("a\u{1b}]0;title\x07b"), "ab");
    }
}
