//! WebSocket ↔ language-server stdio bridge.
//!
//! The browser owns the LSP session (`monaco.lsp.MonacoLspClient`); this
//! module owns the process and the security boundary. One socket maps to one
//! server process. Messages are validated before they reach the server:
//! methods are whitelisted, document URIs must stay inside the pane root, and
//! server-initiated requests that Monaco's client does not implement are
//! answered here so servers such as pyright/clangd do not stall.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock};

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use dashmap::mapref::entry::Entry;
use dashmap::DashMap;
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::mpsc;
use tracing::{debug, warn};

use crate::error::AppError;
use crate::platform::process::CommandNoWindowExt;
use crate::session::SessionManager;
use crate::settings::SettingsState;
use crate::workspace::util::{get_root, path_must_be_under, rel_from_root, ssh_session};

use super::protocol::{read_frame, write_frame};
use super::registry;
use super::uri::{file_uri_to_path, path_to_file_uri};

const MAX_OPEN_SESSIONS: usize = 4;
const MAX_WS_TEXT_BYTES: usize = 8 * 1024 * 1024;
const MAX_OUTBOUND_QUEUE: usize = 256;

static ACTIVE_SESSIONS: LazyLock<DashMap<(String, String), ()>> = LazyLock::new(DashMap::new);
static SESSION_COUNT: AtomicUsize = AtomicUsize::new(0);

#[derive(Deserialize)]
pub struct LspWsQuery {
    pub pane_id: String,
    pub language: String,
}

#[derive(Deserialize)]
pub struct LspResolveQuery {
    pub pane_id: String,
    pub uri: String,
}

/// `GET /api/workspace/lsp/ws?pane_id=…&language=…`
pub async fn lsp_handler(
    ws: WebSocketUpgrade,
    State(manager): State<Arc<SessionManager>>,
    State(settings): State<SettingsState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Query(query): Query<LspWsQuery>,
    headers: axum::http::HeaderMap,
) -> Response {
    let (allowed_origins, trusted_proxies) = {
        let settings = settings.read().await;
        (settings.auth.allowed_origins.clone(), settings.auth.trusted_proxies.clone())
    };
    let real_ip = crate::auth::real_client_ip(&headers, addr.ip(), &trusted_proxies);
    if !crate::auth::check_ws_origin(&headers, &allowed_origins, real_ip, &trusted_proxies) {
        return json_error(StatusCode::FORBIDDEN, "forbidden origin");
    }

    if ssh_session(&manager, &query.pane_id).is_some() {
        return json_error(StatusCode::BAD_REQUEST, "lsp not supported for SSH sessions");
    }
    let root = match get_root(&manager, &query.pane_id) {
        Ok(root) => root,
        Err(response) => return response,
    };
    if registry::candidates(&query.language).is_none() {
        return json_error(StatusCode::BAD_REQUEST, "unsupported language");
    }
    let Some(resolved) = registry::resolve(&query.language, &root) else {
        return AppError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "lsp_server_missing",
            "no language server is installed for this language",
        )
        .with_details(json!({
            "language": query.language,
            "program": registry::program_hint(&query.language),
        }))
        .into_response();
    };
    let Some(root_uri) = path_to_file_uri(dunce::simplified(&root)) else {
        return json_error(StatusCode::INTERNAL_SERVER_ERROR, "cannot encode workspace uri");
    };
    let guard = match acquire_session(&root, &query.language) {
        Ok(guard) => guard,
        Err(response) => return response,
    };

    let language = query.language.clone();
    ws.on_upgrade(move |socket| handle_socket(socket, resolved, root, root_uri, language, guard))
        .into_response()
}

/// Response of `GET /api/workspace/lsp/resolve`.
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(serde::Serialize)]
pub struct LspResolveResponse {
    pub path: String,
}

/// `GET /api/workspace/lsp/resolve?pane_id=…&uri=…`
///
/// Maps a definition target back to a workspace-relative path. The browser
/// uses this instead of decoding the URI locally, so a macOS client driving a
/// Windows/Linux server never has to guess the server's path flavour.
pub async fn lsp_resolve(
    State(manager): State<Arc<SessionManager>>,
    Query(query): Query<LspResolveQuery>,
) -> Response {
    if ssh_session(&manager, &query.pane_id).is_some() {
        return json_error(StatusCode::BAD_REQUEST, "lsp not supported for SSH sessions");
    }
    let root = match get_root(&manager, &query.pane_id) {
        Ok(root) => root,
        Err(response) => return response,
    };
    let Some(path) = file_uri_to_path(&query.uri) else {
        return json_error(StatusCode::BAD_REQUEST, "unsupported uri");
    };
    let Ok(canonical) = dunce::canonicalize(&path) else {
        return json_error(StatusCode::NOT_FOUND, "path not found");
    };
    if let Err(response) = path_must_be_under(&root, &canonical) {
        return response;
    }
    let Some(relative) = rel_from_root(&root, &canonical) else {
        return json_error(StatusCode::BAD_REQUEST, "bad path");
    };
    Json(LspResolveResponse { path: relative }).into_response()
}

#[allow(clippy::too_many_lines)]
async fn handle_socket(
    socket: WebSocket,
    resolved: registry::Resolved,
    root: PathBuf,
    root_uri: String,
    language: String,
    _guard: LspSessionGuard,
) {
    let root_name = root
        .file_name()
        .map_or_else(|| root.display().to_string(), |name| name.to_string_lossy().into_owned());
    let mut child = match spawn_server(&resolved, &root) {
        Ok(child) => child,
        Err(error) => {
            warn!(program = %resolved.program.display(), %error, "failed to spawn language server");
            return;
        }
    };
    debug!(
        target: "dinotty::lsp",
        program = %resolved.program.display(),
        root = %root.display(),
        "language server spawned"
    );
    let Some(mut stdin) = child.stdin.take() else { return };
    let Some(stdout) = child.stdout.take() else { return };
    let Some(stderr) = child.stderr.take() else { return };

    let (mut ws_tx, mut ws_rx) = socket.split();
    let (to_server_tx, mut to_server_rx) = mpsc::channel::<Vec<u8>>(MAX_OUTBOUND_QUEUE);
    let (to_ws_tx, mut to_ws_rx) = mpsc::channel::<Message>(MAX_OUTBOUND_QUEUE);

    let writer_task = tokio::spawn(async move {
        while let Some(payload) = to_server_rx.recv().await {
            if write_frame(&mut stdin, &payload).await.is_err() {
                break;
            }
        }
    });
    let ws_writer_task = tokio::spawn(async move {
        while let Some(message) = to_ws_rx.recv().await {
            if ws_tx.send(message).await.is_err() {
                break;
            }
        }
    });
    let stderr_task = tokio::spawn(async move {
        let mut lines = BufReader::new(stderr).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            if !line.is_empty() {
                debug!(target: "dinotty::lsp", "{}", truncate_log(&line));
            }
        }
    });
    let mut stdout_task = tokio::spawn(server_to_client(
        stdout,
        to_ws_tx.clone(),
        to_server_tx.clone(),
        root_uri.clone(),
        root_name.clone(),
    ));
    let mut wait_task = tokio::spawn(async move { child.wait().await });

    loop {
        tokio::select! {
            incoming = ws_rx.next() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        if text.len() > MAX_WS_TEXT_BYTES {
                            let _ = to_ws_tx.send(Message::Close(None)).await;
                            break;
                        }
                        let message: Value = match serde_json::from_str(&text) {
                            Ok(message) => message,
                            Err(_) => continue,
                        };
                        if let Err(reason) = handle_client_message(
                            &message,
                            &root,
                            &root_uri,
                            &root_name,
                            &language,
                            &to_server_tx,
                        ).await {
                            if let Some(id) = message.get("id") {
                                let response = error_response(id, -32601, &reason);
                                let _ = to_ws_tx.send(Message::Text(response.to_string())).await;
                            } else {
                                debug!(target: "dinotty::lsp", "dropped client notification: {reason}");
                            }
                        }
                    }
                    Some(Ok(Message::Ping(payload))) => {
                        let _ = to_ws_tx.send(Message::Pong(payload)).await;
                    }
                    Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                    _ => {}
                }
            }
            _ = &mut stdout_task => break,
            _ = &mut wait_task => break,
        }
    }

    drop(to_ws_tx);
    drop(to_server_tx);
    stdout_task.abort();
    ws_writer_task.abort();
    writer_task.abort();
    stderr_task.abort();
    wait_task.abort();
}

fn spawn_server(resolved: &registry::Resolved, root: &Path) -> std::io::Result<Child> {
    let mut command = Command::new(&resolved.program);
    // The no-window call sits next to `Command::new` on purpose:
    // tests/server_smoke.rs looks for it within six lines.
    command
        .no_window_with_stdio()
        .args(&resolved.args)
        .current_dir(root)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    for key in crate::pty::claude_session_env_keys_to_strip() {
        command.env_remove(key);
    }
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("DINOTTY_") {
            command.env_remove(key);
        }
    }
    if let Some(path) = registry::environment_path() {
        command.env("PATH", path);
    }
    command.spawn()
}

async fn server_to_client(
    stdout: tokio::process::ChildStdout,
    to_ws: mpsc::Sender<Message>,
    to_server: mpsc::Sender<Vec<u8>>,
    root_uri: String,
    root_name: String,
) {
    let mut reader = BufReader::new(stdout);
    loop {
        let Ok(Some(frame)) = read_frame(&mut reader).await else {
            break;
        };
        let Ok(message) = serde_json::from_slice::<Value>(&frame) else {
            debug!(target: "dinotty::lsp", "unparseable server frame");
            continue;
        };
        let log_method = message.get("method").and_then(|value| value.as_str()).unwrap_or("");
        let log_id = message.get("id").cloned().unwrap_or(Value::Null);
        debug!(
            target: "dinotty::lsp",
            method = log_method,
            id = %log_id,
            "server -> client"
        );
        if let (Some(method), Some(id)) =
            (message.get("method").and_then(Value::as_str), message.get("id"))
        {
            if let Some(answer) = answer_server_request(method, &message, &root_uri, &root_name) {
                let response = match answer {
                    Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
                    Err((code, message)) => {
                        json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
                    }
                };
                if let Ok(bytes) = serde_json::to_vec(&response) {
                    if to_server.send(bytes).await.is_err() {
                        break;
                    }
                }
                continue;
            }
        }
        // Monaco's client only implements `publishDiagnostics` among server
        // notifications; anything else (window/logMessage, $/progress,
        // experimental/serverStatus, telemetry) would reach an unhandled typed
        // channel. Drop them here and keep the log for diagnostics.
        if message.get("id").is_none() {
            let method = message.get("method").and_then(Value::as_str).unwrap_or("");
            if method != "textDocument/publishDiagnostics" {
                let detail =
                    message.pointer("/params/message").and_then(Value::as_str).unwrap_or("");
                debug!(
                    target: "dinotty::lsp",
                    method,
                    detail,
                    "dropped server notification"
                );
                continue;
            }
        }
        if to_ws.send(Message::Text(String::from_utf8_lossy(&frame).into_owned())).await.is_err() {
            break;
        }
    }
}

async fn handle_client_message(
    message: &Value,
    root: &Path,
    root_uri: &str,
    root_name: &str,
    language: &str,
    to_server: &mpsc::Sender<Vec<u8>>,
) -> Result<(), String> {
    // A response to a server-initiated request (forwarded e.g.
    // client/registerCapability) has no `method`; pass it straight through.
    let Some(method) = message.get("method").and_then(Value::as_str) else {
        let log_id = message.get("id").cloned().unwrap_or(Value::Null);
        debug!(target: "dinotty::lsp", id = %log_id, "client -> server response");
        return send_to_server(message, to_server).await;
    };
    let log_id = message.get("id").cloned().unwrap_or(Value::Null);
    debug!(
        target: "dinotty::lsp",
        method,
        id = %log_id,
        "client -> server"
    );
    if is_blocked_method(method) {
        return Err(format!("method not allowed: {method}"));
    }
    if !is_allowed_method(method) {
        return Err(format!("unsupported method: {method}"));
    }

    // didClose may name a file that no longer exists; closing an unknown
    // document is a no-op on the server, so it needs no path check.
    if method != "textDocument/didClose" {
        if let Some(uri) = message.pointer("/params/textDocument/uri").and_then(Value::as_str) {
            validate_uri(uri, root, true)?;
        }
        if let Some(uri) = message.pointer("/params/uri").and_then(Value::as_str) {
            validate_uri(uri, root, true)?;
        }
    }

    let mut message = message.clone();
    if method == "initialize" {
        rewrite_initialize(&mut message, root, root_uri, root_name, language);
    }
    send_to_server(&message, to_server).await
}

async fn send_to_server(message: &Value, to_server: &mpsc::Sender<Vec<u8>>) -> Result<(), String> {
    let bytes = serde_json::to_vec(message).map_err(|error| error.to_string())?;
    to_server.send(bytes).await.map_err(|_| "language server is not running".to_string())
}

fn rewrite_initialize(
    message: &mut Value,
    root: &Path,
    root_uri: &str,
    root_name: &str,
    language: &str,
) {
    let Some(params) = message.get_mut("params") else {
        return;
    };
    params["rootUri"] = json!(root_uri);
    params["rootPath"] = json!(root.to_string_lossy());
    params["processId"] = json!(std::process::id());
    params["workspaceFolders"] = json!([{ "uri": root_uri, "name": root_name }]);
    if params.get("clientInfo").is_none() {
        params["clientInfo"] = json!({
            "name": "dinotty",
            "version": env!("CARGO_PKG_VERSION"),
        });
    }

    if !params.get("capabilities").is_some_and(Value::is_object) {
        params["capabilities"] = json!({});
    }
    let Some(capabilities) = params.get_mut("capabilities").and_then(Value::as_object_mut) else {
        return;
    };
    let workspace = capabilities.entry("workspace".to_string()).or_insert_with(|| json!({}));
    if !workspace.is_object() {
        *workspace = json!({});
    }
    let Some(workspace) = workspace.as_object_mut() else {
        return;
    };
    // Client capability: a boolean. The {supported, changeNotifications}
    // object shape belongs to *server* capabilities; sending it here makes
    // rust-analyzer reject InitializeParams ("invalid type: map, expected a
    // boolean") and exit before Monaco can register any provider.
    workspace.insert("workspaceFolders".to_string(), json!(true));
    workspace.insert("configuration".to_string(), json!(true));

    // rust-analyzer's full workspace load (build scripts + proc-macro server +
    // flycheck) can take minutes on a large repo, during which every hover and
    // definition returns null. Navigation does not need any of it. A future
    // settings override can opt back in.
    if language == "rust" && params.get("initializationOptions").is_none() {
        params["initializationOptions"] = json!({
            "cargo": { "buildScripts": { "enable": false }, "checkOnSave": false },
            "check": { "onSave": false },
            "procMacro": { "enable": false }
        });
    }
}

fn answer_server_request(
    method: &str,
    message: &Value,
    root_uri: &str,
    root_name: &str,
) -> Option<Result<Value, (i64, String)>> {
    match method {
        // Monaco's client implements these itself; let it answer.
        "client/registerCapability" | "client/unregisterCapability" => None,
        "workspace/configuration" => {
            let count =
                message.pointer("/params/items").and_then(Value::as_array).map_or(0, Vec::len);
            Some(Ok(Value::Array(vec![Value::Null; count])))
        }
        "workspace/workspaceFolders" => Some(Ok(json!([{ "uri": root_uri, "name": root_name }]))),
        "window/workDoneProgress/create"
        | "window/showMessageRequest"
        | "workspace/codeLens/refresh"
        | "workspace/semanticTokens/refresh"
        | "workspace/inlayHint/refresh"
        | "workspace/diagnostic/refresh" => Some(Ok(Value::Null)),
        "workspace/applyEdit" => Some(Ok(json!({
            "applied": false,
            "failureReason": "dinotty is read-only",
        }))),
        "window/showDocument" => Some(Ok(json!({ "success": false }))),
        _ => Some(Err((-32601, format!("method not supported: {method}")))),
    }
}

fn is_allowed_method(method: &str) -> bool {
    method == "initialize"
        || method == "initialized"
        || method == "$/cancelRequest"
        || method == "workspace/didChangeConfiguration"
        || method == "workspace/didChangeWatchedFiles"
        || method.starts_with("textDocument/")
}

fn is_blocked_method(method: &str) -> bool {
    matches!(
        method,
        "workspace/executeCommand"
            | "workspace/applyEdit"
            | "workspace/willCreateFiles"
            | "workspace/willRenameFiles"
            | "workspace/willDeleteFiles"
            | "workspace/didCreateFiles"
            | "workspace/didRenameFiles"
            | "workspace/didDeleteFiles"
    ) || method.starts_with("window/")
}

fn validate_uri(uri: &str, root: &Path, must_exist: bool) -> Result<(), String> {
    let path = file_uri_to_path(uri).ok_or_else(|| "unsupported uri".to_string())?;
    let root = dunce::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    if must_exist {
        let canonical = dunce::canonicalize(&path).map_err(|_| "path not found".to_string())?;
        if !canonical.starts_with(&root) {
            return Err("outside workspace".to_string());
        }
    } else {
        let canonical = dunce::canonicalize(&path).unwrap_or(path);
        if !canonical.starts_with(&root) {
            return Err("outside workspace".to_string());
        }
    }
    Ok(())
}

fn error_response(id: &Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message },
    })
}

fn json_error(status: StatusCode, message: &str) -> Response {
    AppError::from_status(status, message).into_response()
}

fn truncate_log(line: &str) -> &str {
    const MAX: usize = 4096;
    if line.len() <= MAX {
        return line;
    }
    let mut end = MAX;
    while !line.is_char_boundary(end) {
        end -= 1;
    }
    &line[..end]
}

struct LspSessionGuard {
    key: (String, String),
}

impl Drop for LspSessionGuard {
    fn drop(&mut self) {
        ACTIVE_SESSIONS.remove(&self.key);
        SESSION_COUNT.fetch_sub(1, Ordering::AcqRel);
    }
}

#[allow(clippy::result_large_err)]
fn acquire_session(root: &Path, language: &str) -> Result<LspSessionGuard, Response> {
    let key = (root.to_string_lossy().into_owned(), language.to_string());
    match ACTIVE_SESSIONS.entry(key.clone()) {
        Entry::Occupied(_) => Err(json_error(StatusCode::CONFLICT, "lsp_already_active")),
        Entry::Vacant(entry) => {
            if SESSION_COUNT.fetch_add(1, Ordering::AcqRel) >= MAX_OPEN_SESSIONS {
                SESSION_COUNT.fetch_sub(1, Ordering::AcqRel);
                return Err(json_error(StatusCode::SERVICE_UNAVAILABLE, "lsp_busy"));
            }
            entry.insert(());
            Ok(LspSessionGuard { key })
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use serde_json::json;

    use super::*;
    use crate::lsp::uri::path_to_file_uri;

    static UNIQUE: AtomicUsize = AtomicUsize::new(0);

    fn temp_dir(label: &str) -> PathBuf {
        let id = UNIQUE.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("dinotty-lsp-{label}-{}-{id}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn initialize_gets_the_pane_root() {
        let mut message = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": { "capabilities": {} },
        });
        rewrite_initialize(
            &mut message,
            Path::new("/tmp/project"),
            "file:///tmp/project",
            "project",
            "rust",
        );

        assert_eq!(message.pointer("/params/rootUri").unwrap(), "file:///tmp/project");
        assert_eq!(message.pointer("/params/workspaceFolders/0/name").unwrap(), "project");
        assert!(message.pointer("/params/processId").unwrap().is_u64());
        assert_eq!(
            message.pointer("/params/capabilities/workspace/configuration").unwrap(),
            &json!(true)
        );
        assert_eq!(
            message.pointer("/params/capabilities/workspace/workspaceFolders").unwrap(),
            &json!(true)
        );
    }

    #[test]
    fn server_requests_are_answered_locally() {
        let message = json!({ "params": { "items": [{}, {}, {}] } });
        let answer = answer_server_request(
            "workspace/configuration",
            &message,
            "file:///tmp/project",
            "project",
        )
        .unwrap()
        .unwrap();
        assert_eq!(answer, json!([null, null, null]));

        let folders = answer_server_request(
            "workspace/workspaceFolders",
            &json!({}),
            "file:///tmp/project",
            "project",
        )
        .unwrap()
        .unwrap();
        assert_eq!(folders[0]["uri"], "file:///tmp/project");

        let edit = answer_server_request(
            "workspace/applyEdit",
            &json!({}),
            "file:///tmp/project",
            "project",
        )
        .unwrap()
        .unwrap();
        assert_eq!(edit["applied"], json!(false));

        let unknown = answer_server_request(
            "workspace/somethingNew",
            &json!({}),
            "file:///tmp/project",
            "project",
        )
        .unwrap();
        assert!(unknown.is_err());
    }

    #[test]
    fn capability_registration_is_left_to_monaco() {
        assert!(answer_server_request(
            "client/registerCapability",
            &json!({}),
            "file:///tmp/project",
            "project",
        )
        .is_none());
    }

    #[test]
    fn command_execution_is_blocked() {
        assert!(is_blocked_method("workspace/executeCommand"));
        assert!(is_blocked_method("window/showMessageRequest"));
        assert!(!is_blocked_method("textDocument/definition"));
        assert!(is_allowed_method("textDocument/didChange"));
        assert!(is_allowed_method("$/cancelRequest"));
    }

    #[test]
    fn document_uris_must_stay_inside_the_root() {
        let root = temp_dir("inside");
        let inside = root.join("main.rs");
        std::fs::write(&inside, "fn main() {}").unwrap();
        let inside_uri = path_to_file_uri(&inside).unwrap();
        assert!(validate_uri(&inside_uri, &root, true).is_ok());

        let outside = temp_dir("outside").join("secret.rs");
        std::fs::write(&outside, "secret").unwrap();
        let outside_uri = path_to_file_uri(&outside).unwrap();
        assert!(validate_uri(&outside_uri, &root, true).is_err());

        let _ = std::fs::remove_dir_all(&root);
        if let Some(parent) = outside.parent() {
            let _ = std::fs::remove_dir_all(parent);
        }
    }
}
