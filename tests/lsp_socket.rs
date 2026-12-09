#![cfg(unix)]

//! The language-server socket: everything that stands between the browser's
//! LSP client and a language-server process.
//!
//! The server under test runs against a scripted language server
//! (`tests/fixtures/fake-language-server.sh`), which writes down every message
//! it receives. That is how these tests tell what the bridge let through from
//! what it answered or dropped on the server's behalf.

mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use support::{create_dir, test_error, Server, TestResult, WebSocket, HOST, TOKEN};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::{header::COOKIE, HeaderValue, StatusCode};
use tokio_tungstenite::tungstenite::Message;

const WAIT: Duration = Duration::from_secs(20);

struct Fixture {
    /// Dropped first, before the home it runs with is removed.
    server: Server,
    /// The pane whose workspace root the language server is confined to.
    pane_id: String,
    /// The workspace root, as the server names it: canonical.
    root: PathBuf,
    /// The `file://` URI of the workspace root, as the server encodes it.
    root_uri: String,
    /// Where the scripted language server writes what it receives.
    events: PathBuf,
    /// Outlives the server: it holds the home of the server.
    _home: tempfile::TempDir,
}

impl Fixture {
    async fn start() -> TestResult<Self> {
        let home = tempfile::Builder::new().prefix("dinotty-lsp-socket-").tempdir()?;
        let bin = home.path().join("bin");
        create_dir(&bin)?;
        let program = bin.join("rust-analyzer");
        fs::write(&program, include_str!("fixtures/fake-language-server.sh"))?;
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755))?;
        let events = home.path().join("lsp-events");

        // The scripted server is the first `rust-analyzer` on the PATH, so it
        // is the one the bridge starts, whatever else this machine has.
        let path = std::env::join_paths([
            bin.as_path(),
            Path::new("/usr/local/bin"),
            Path::new("/usr/bin"),
            Path::new("/bin"),
            Path::new("/usr/sbin"),
            Path::new("/sbin"),
        ])?;
        let server = Server::start_with_env(
            &home,
            Some(Path::new("/bin/sh")),
            &[("PATH", &path.to_string_lossy()), ("FAKE_LSP_LOG", &events.to_string_lossy())],
        )
        .await?;

        let root = home.path().join("work");
        create_dir(&root)?;
        fs::write(root.join("main.rs"), "fn main() {\n    let answer = 42;\n}\n")?;
        let session = server.create_tab(&root).await?;
        // The server names a file by its canonical path (on macOS `/var` is a
        // symlink to `/private/var`), and its URIs are compared against that.
        let root = fs::canonicalize(&root)?;
        let root_uri = file_uri(&root)?;
        Ok(Self { server, pane_id: session.pane_id, root, root_uri, events, _home: home })
    }

    fn socket_path(&self, language: &str) -> String {
        format!("/api/workspace/lsp/ws?pane_id={}&language={language}", self.pane_id)
    }

    /// Opens the language-server socket for Rust, the way the editor does.
    async fn open(&self) -> TestResult<WebSocket> {
        open(&self.server, &self.socket_path("rust")).await
    }

    /// The lines the scripted server has written so far that start with
    /// `prefix`.
    fn events_starting_with(&self, prefix: &str) -> Vec<String> {
        let Ok(written) = fs::read_to_string(&self.events) else {
            return Vec::new();
        };
        written.lines().filter(|line| line.starts_with(prefix)).map(str::to_string).collect()
    }

    /// Waits until the scripted server has written a line starting with
    /// `prefix`, and returns it.
    async fn event(&self, prefix: &str) -> TestResult<String> {
        let deadline = tokio::time::Instant::now() + WAIT;
        loop {
            if let Some(line) = self.events_starting_with(prefix).into_iter().next() {
                return Ok(line);
            }
            if tokio::time::Instant::now() >= deadline {
                return Err(self.server.log.explain(format!(
                    "the language server never received a message starting with `{prefix}`; \
                     it received: {:?}",
                    self.events_starting_with("")
                )));
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// The methods of every message the scripted server has received, in
    /// order.
    fn received_methods(&self) -> Vec<String> {
        self.events_starting_with("")
            .iter()
            .filter_map(|line| {
                let message: Value = serde_json::from_str(line).ok()?;
                message.get("method")?.as_str().map(str::to_string)
            })
            .collect()
    }
}

fn file_uri(path: &Path) -> TestResult<String> {
    url::Url::from_file_path(path)
        .map(|url| url.to_string())
        .map_err(|()| test_error(format!("{} has no file URI", path.display())))
}

/// A file that exists outside any workspace root: its directory (kept alive
/// for the caller) and its URI. The file exists so that a refusal is about
/// the jail and not about a missing file.
fn file_outside_the_workspace() -> TestResult<(tempfile::TempDir, String)> {
    let dir = tempfile::Builder::new().prefix("dinotty-lsp-outside-").tempdir()?;
    let path = dir.path().join("secret.rs");
    fs::write(&path, "secret")?;
    let uri = file_uri(&fs::canonicalize(&path)?)?;
    Ok((dir, uri))
}

/// Opens the language-server socket at `path`, the way the editor does.
async fn open(server: &Server, path: &str) -> TestResult<WebSocket> {
    let cookie = server.login_cookie().await?;
    let mut request =
        format!("ws://{HOST}:{port}{path}", port = server.port).into_client_request()?;
    request.headers_mut().insert(COOKIE, HeaderValue::from_str(&cookie)?);
    let (socket, _) = tokio_tungstenite::connect_async(request)
        .await
        .map_err(|error| test_error(format!("the server did not open {path}: {error}")))?;
    Ok(socket)
}

async fn send(socket: &mut WebSocket, message: &Value) -> TestResult {
    Ok(socket.send(Message::Text(message.to_string().into())).await?)
}

/// The response to the request with id `id`, skipping anything else the
/// bridge sends first.
async fn response_to(socket: &mut WebSocket, id: u64) -> TestResult<Value> {
    let deadline = tokio::time::Instant::now() + WAIT;
    loop {
        let left = deadline.saturating_duration_since(tokio::time::Instant::now());
        let message = tokio::time::timeout(left, socket.next())
            .await
            .map_err(|_| test_error(format!("no response to request {id}")))?;
        match message {
            Some(Ok(Message::Text(text))) => {
                let value: Value = serde_json::from_str(&text)?;
                if value.get("method").is_none()
                    && value.get("id").and_then(Value::as_u64) == Some(id)
                {
                    return Ok(value);
                }
            }
            Some(Ok(Message::Close(_))) | None => {
                return Err(test_error(format!(
                    "the bridge closed the socket before answering {id}"
                )))
            }
            Some(Ok(_)) => {}
            Some(Err(error)) => return Err(error.into()),
        }
    }
}

/// Sends a request and returns the bridge's response to it.
async fn request(
    socket: &mut WebSocket,
    id: u64,
    method: &str,
    params: Value,
) -> TestResult<Value> {
    send(socket, &json!({ "id": id, "jsonrpc": "2.0", "method": method, "params": params }))
        .await?;
    response_to(socket, id).await
}

fn definition_of(uri: &str) -> Value {
    json!({ "textDocument": { "uri": uri }, "position": { "line": 1, "character": 8 } })
}

/// Waits until a websocket upgrade for `path` is no longer refused with
/// `status`.
async fn wait_until_not(server: &Server, path: &str, status: StatusCode) -> TestResult {
    let deadline = tokio::time::Instant::now() + WAIT;
    loop {
        let answer = server.refused_websocket(path).await?;
        if answer != status {
            return Ok(());
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(test_error(format!("{path} is still answered with {status}")));
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[tokio::test]
async fn initialize_reaches_the_server_with_the_pane_root() -> TestResult {
    let fixture = Fixture::start().await?;
    let mut socket = fixture.open().await?;

    // The client sends no root of its own; the bridge supplies the pane's.
    let reply =
        request(&mut socket, 1, "initialize", json!({ "capabilities": {}, "rootUri": null }))
            .await?;
    assert_eq!(reply.pointer("/result/capabilities/definitionProvider"), Some(&json!(true)));

    let line = fixture.event(r#"{"id":1,"jsonrpc":"2.0","method":"initialize","#).await?;
    let message: Value = serde_json::from_str(&line)?;
    assert_eq!(message.pointer("/params/rootUri"), Some(&json!(fixture.root_uri)));
    assert_eq!(message.pointer("/params/rootPath"), Some(&json!(fixture.root.to_string_lossy())));
    assert_eq!(
        message.pointer("/params/workspaceFolders"),
        Some(&json!([{ "uri": fixture.root_uri, "name": "work" }]))
    );
    assert!(
        message.pointer("/params/processId").is_some_and(Value::is_u64),
        "processId is not a number: {line}"
    );
    // Client capabilities, which are booleans; the object shape belongs to
    // the server's capabilities and makes rust-analyzer exit.
    assert_eq!(
        message.pointer("/params/capabilities/workspace/workspaceFolders"),
        Some(&json!(true))
    );
    assert_eq!(message.pointer("/params/capabilities/workspace/configuration"), Some(&json!(true)));
    socket.close(None).await?;
    Ok(())
}

#[tokio::test]
async fn requests_from_the_server_are_answered_by_the_bridge() -> TestResult {
    let fixture = Fixture::start().await?;
    let mut socket = fixture.open().await?;
    request(&mut socket, 1, "initialize", json!({ "capabilities": {} })).await?;
    send(&mut socket, &json!({ "jsonrpc": "2.0", "method": "initialized", "params": {} })).await?;

    // The scripted server asks for two configuration items. Monaco's client
    // does not implement that request, so the bridge answers it itself: the
    // client never sees it, and the server gets one `null` per item.
    fixture.event(r#"{"id":100,"jsonrpc":"2.0","result":[null,null]}"#).await?;
    socket.close(None).await?;
    Ok(())
}

#[tokio::test]
async fn only_permitted_messages_reach_the_server() -> TestResult {
    let fixture = Fixture::start().await?;
    let mut socket = fixture.open().await?;
    request(&mut socket, 1, "initialize", json!({ "capabilities": {} })).await?;

    let inside = format!("{}/main.rs", fixture.root_uri);
    let reply = request(&mut socket, 2, "textDocument/definition", definition_of(&inside)).await?;
    assert_eq!(reply.pointer("/result/uri"), Some(&json!(inside)));

    let reply = request(
        &mut socket,
        3,
        "workspace/executeCommand",
        json!({ "command": "cargo", "arguments": ["clean"] }),
    )
    .await?;
    assert_eq!(reply.pointer("/error/code"), Some(&json!(-32601)));
    let reason = reply.pointer("/error/message").and_then(Value::as_str).unwrap_or("");
    assert!(reason.contains("method not allowed"), "executeCommand was refused as `{reason}`");

    let (_outside, outside) = file_outside_the_workspace()?;
    let reply = request(&mut socket, 4, "textDocument/definition", definition_of(&outside)).await?;
    assert_eq!(reply.pointer("/error/message"), Some(&json!("outside workspace")));

    assert_eq!(
        fixture.received_methods(),
        ["initialize", "textDocument/definition"],
        "a refused message reached the language server"
    );
    socket.close(None).await?;
    Ok(())
}

#[tokio::test]
async fn there_is_one_session_per_root_and_language() -> TestResult {
    let fixture = Fixture::start().await?;
    let server = &fixture.server;
    let mut socket = fixture.open().await?;

    let status = server.refused_websocket(&fixture.socket_path("rust")).await?;
    assert_eq!(
        status,
        StatusCode::CONFLICT,
        "a second session was opened for the same root and language"
    );

    // Closing the socket ends the session, and the slot is free again.
    socket.close(None).await?;
    let _ = tokio::time::timeout(WAIT, socket.next()).await;
    wait_until_not(server, &fixture.socket_path("rust"), StatusCode::CONFLICT).await?;
    Ok(())
}

#[tokio::test]
async fn definition_targets_resolve_back_into_the_workspace() -> TestResult {
    let fixture = Fixture::start().await?;
    let server = &fixture.server;
    let inside = format!("{}/main.rs", fixture.root_uri);
    let resolve = |uri: &str| {
        format!(
            "/api/workspace/lsp/resolve?pane_id={}&uri={}",
            fixture.pane_id,
            urlencoding::encode(uri)
        )
    };

    // The editor opens the file under the URI the meta endpoint gave it, and
    // the language server answers with that same URI.
    let meta =
        server
            .checked(
                server
                    .http
                    .get(server.url(&format!(
                        "/api/workspace/meta?pane_id={}&path=main.rs",
                        fixture.pane_id
                    )))
                    .bearer_auth(TOKEN)
                    .send()
                    .await?,
            )
            .await?
            .json::<Value>()
            .await?;
    assert_eq!(meta["uri"], json!(inside), "meta does not name the file's URI");

    let response = server
        .checked(server.http.get(server.url(&resolve(&inside))).bearer_auth(TOKEN).send().await?)
        .await?
        .json::<Value>()
        .await?;
    assert_eq!(response, json!({ "path": "main.rs" }));

    let (_outside, outside) = file_outside_the_workspace()?;
    let response =
        server.http.get(server.url(&resolve(&outside))).bearer_auth(TOKEN).send().await?;
    assert!(
        !response.status().is_success(),
        "a definition target outside the workspace resolved to a path"
    );
    Ok(())
}

#[tokio::test]
async fn sockets_that_cannot_be_served_are_refused_before_the_upgrade() -> TestResult {
    let fixture = Fixture::start().await?;
    let server = &fixture.server;

    let status = server.refused_websocket(&fixture.socket_path("cobol")).await?;
    assert_eq!(status, StatusCode::BAD_REQUEST, "an unsupported language got a session");

    let status = server
        .refused_websocket("/api/workspace/lsp/ws?pane_id=no-such-pane&language=rust")
        .await?;
    assert!(!status.is_success(), "a pane that does not exist got a session");

    // The refusals cost nothing: nothing reached the language server, and the
    // slot for this root and language is still free.
    assert!(
        fixture.events_starting_with("").is_empty(),
        "a refused socket started a language server"
    );
    let mut socket = fixture.open().await?;
    socket.close(None).await?;
    Ok(())
}
