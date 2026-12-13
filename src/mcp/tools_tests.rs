//! Unit tests for MCP tool scope enforcement (pane + workspace path).

use super::server::{handle_request, JsonRpcRequest, McpServer};
use crate::session::test_support::stub_session;
use crate::session::SessionManager;
use crate::token::TokenInfo;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

fn make_server() -> McpServer {
    let manager = Arc::new(SessionManager::new());
    manager.insert_session_for_test("pane-1", stub_session());
    manager.insert_session_for_test("pane-2", stub_session());
    McpServer::new(
        manager,
        Arc::new(tokio::sync::RwLock::new(crate::settings::Settings::default())),
        Arc::new(crate::platform::shell_probe::ShellProbeService::new()),
    )
}

fn scoped_token(cap: &str, resources: Vec<String>) -> TokenInfo {
    let mut scopes: HashMap<String, Vec<String>> = HashMap::new();
    if !resources.is_empty() {
        scopes.insert(cap.into(), resources);
    }
    TokenInfo {
        token_id: "test".into(),
        is_global: false,
        capabilities: [cap].iter().map(|s| s.to_string()).collect::<HashSet<String>>(),
        scopes,
    }
}

async fn call_tool(
    server: &McpServer,
    name: &str,
    args: serde_json::Value,
    token: &TokenInfo,
) -> Result<String, String> {
    server.tools.call_tool(name, args, token).await
}

#[tokio::test]
async fn terminal_read_respects_pane_scope() {
    let server = make_server();
    let token = scoped_token("terminal:read", vec!["pane-1".into()]);

    let ok =
        call_tool(&server, "terminal_read", serde_json::json!({"pane_id": "pane-1"}), &token).await;
    assert!(ok.is_ok(), "in-scope read should succeed: {ok:?}");

    let denied =
        call_tool(&server, "terminal_read", serde_json::json!({"pane_id": "pane-2"}), &token).await;
    assert_eq!(denied.unwrap_err(), "Token terminal:read scope does not include pane pane-2");
}

#[tokio::test]
async fn terminal_send_and_execute_respect_pane_scope() {
    let server = make_server();
    let token = scoped_token("terminal:write", vec!["pane-1".into()]);

    let denied = call_tool(
        &server,
        "terminal_send",
        serde_json::json!({"command": "true", "pane_id": "pane-2"}),
        &token,
    )
    .await;
    assert_eq!(denied.unwrap_err(), "Token terminal:write scope does not include pane pane-2");

    // terminal_execute with explicit pane_id also goes through the scope check
    // (fails before any command is written to the PTY).
    let denied = call_tool(
        &server,
        "terminal_execute",
        serde_json::json!({"command": "true", "pane_id": "pane-2", "timeout": 500}),
        &token,
    )
    .await;
    assert_eq!(denied.unwrap_err(), "Token terminal:write scope does not include pane pane-2");
}

#[tokio::test]
async fn terminal_list_filters_out_of_scope_panes() {
    let server = make_server();

    let scoped = scoped_token("terminal:read", vec!["pane-1".into()]);
    let out = call_tool(&server, "terminal_list", serde_json::json!({}), &scoped).await.unwrap();
    let entries: Vec<serde_json::Value> = serde_json::from_str(&out).unwrap();
    let ids: Vec<&str> = entries.iter().filter_map(|e| e["pane_id"].as_str()).collect();
    assert_eq!(ids, vec!["pane-1"]);

    // No scope restriction: all panes listed.
    let unscoped = scoped_token("terminal:read", vec![]);
    let out = call_tool(&server, "terminal_list", serde_json::json!({}), &unscoped).await.unwrap();
    let entries: Vec<serde_json::Value> = serde_json::from_str(&out).unwrap();
    assert_eq!(entries.len(), 2);
}

struct HomeSandbox {
    root: std::path::PathBuf,
}

impl HomeSandbox {
    fn new(tag: &str) -> Self {
        let root = dirs::home_dir()
            .unwrap()
            .join(format!(".dinotty-mcp-scope-test-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(root.join("inside")).unwrap();
        std::fs::create_dir_all(root.join("outside")).unwrap();
        std::fs::write(root.join("inside/f.txt"), "hello").unwrap();
        std::fs::write(root.join("outside/f.txt"), "world").unwrap();
        Self { root }
    }
}

impl Drop for HomeSandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[tokio::test]
async fn file_tools_respect_path_scope() {
    // Hold the env lock: parallel tests mutate HOME (ssh/key_path tests),
    // which would make dirs::home_dir() unstable inside sandbox_path.
    let _env = crate::test_support::EnvGuard::new(&["HOME"]);
    let sandbox = HomeSandbox::new("files");
    let server = make_server();
    let token = scoped_token(
        "workspace:read",
        vec![sandbox.root.join("inside").to_string_lossy().into_owned()],
    );

    let inside = sandbox.root.join("inside/f.txt");
    let ok = call_tool(
        &server,
        "file_read",
        serde_json::json!({"path": inside.to_string_lossy()}),
        &token,
    )
    .await;
    assert_eq!(ok.unwrap(), "hello");

    let outside = sandbox.root.join("outside/f.txt");
    let denied = call_tool(
        &server,
        "file_read",
        serde_json::json!({"path": outside.to_string_lossy()}),
        &token,
    )
    .await;
    assert!(
        denied.unwrap_err().contains("scope does not include"),
        "out-of-scope read should be denied"
    );

    // file_write with workspace:write scope
    let token = scoped_token(
        "workspace:write",
        vec![sandbox.root.join("inside").to_string_lossy().into_owned()],
    );
    let target = sandbox.root.join("inside/w.txt");
    let ok = call_tool(
        &server,
        "file_write",
        serde_json::json!({"path": target.to_string_lossy(), "content": "x"}),
        &token,
    )
    .await;
    assert!(ok.is_ok(), "in-scope write of a new file failed: {ok:?}");

    let target = sandbox.root.join("outside/w.txt");
    let denied = call_tool(
        &server,
        "file_write",
        serde_json::json!({"path": target.to_string_lossy(), "content": "x"}),
        &token,
    )
    .await;
    assert!(
        denied.unwrap_err().contains("scope does not include"),
        "out-of-scope write should be denied"
    );
}

#[tokio::test]
async fn git_tools_require_workspace_read_scope() {
    // Hold the env lock for the same reason as the file-tool test: parallel
    // tests mutate HOME, which sandbox_path depends on.
    let _env = crate::test_support::EnvGuard::new(&["HOME"]);
    let sandbox = HomeSandbox::new("git-tools");
    let server = make_server();
    let inside = sandbox.root.join("inside/f.txt");
    let outside = sandbox.root.join("outside/f.txt");

    // A terminal-only token gets neither repository metadata nor diffs.
    let token = scoped_token("terminal:read", vec![]);
    let denied = call_tool(&server, "git_status", serde_json::json!({}), &token).await;
    assert_eq!(denied.unwrap_err(), "Token lacks workspace:read capability");
    let denied = call_tool(
        &server,
        "git_diff",
        serde_json::json!({"path": inside.to_string_lossy()}),
        &token,
    )
    .await;
    assert!(
        denied.unwrap_err().contains("scope does not include"),
        "terminal-only token must not read diffs"
    );

    // A workspace:read token scoped elsewhere is denied both the server-cwd
    // status and diffs of out-of-scope files.
    let token = scoped_token(
        "workspace:read",
        vec![sandbox.root.join("inside").to_string_lossy().into_owned()],
    );
    let denied = call_tool(&server, "git_status", serde_json::json!({}), &token).await;
    assert!(
        denied.unwrap_err().contains("scope does not include"),
        "git_status must respect the workspace scope of the server cwd"
    );
    let denied = call_tool(
        &server,
        "git_diff",
        serde_json::json!({"path": outside.to_string_lossy()}),
        &token,
    )
    .await;
    assert!(
        denied.unwrap_err().contains("scope does not include"),
        "git_diff must not skip the scope check on sandboxed paths"
    );
}

#[tokio::test]
async fn handle_request_passes_token_info_to_tools() {
    let server = make_server();
    let token = scoped_token("terminal:read", vec!["pane-1".into()]);

    let request = JsonRpcRequest {
        jsonrpc: "2.0".into(),
        id: Some(serde_json::json!(1)),
        method: "tools/call".into(),
        params: Some(serde_json::json!({
            "name": "terminal_read",
            "arguments": {"pane_id": "pane-2"}
        })),
    };

    let response = handle_request(&server, request, &token).await.expect("response");
    let error = response.error.expect("out-of-scope read must fail");
    assert!(
        error.message.contains("scope does not include pane pane-2"),
        "unexpected error message: {}",
        error.message
    );
}

#[tokio::test]
async fn list_tools_includes_tab_and_pane_tools() {
    let server = make_server();
    let names: Vec<String> = server.tools.list_tools().into_iter().map(|t| t.name).collect();
    assert!(names.contains(&"tab_create".to_string()), "tab_create missing from tools/list");
    assert!(names.contains(&"pane_split".to_string()), "pane_split missing from tools/list");
}

#[tokio::test]
async fn tab_create_denied_without_capability() {
    let server = make_server();
    let token = scoped_token("terminal:read", vec![]);

    let denied = call_tool(&server, "tab_create", serde_json::json!({}), &token).await;
    assert_eq!(denied.unwrap_err(), "Token lacks terminal:create capability");
}

#[tokio::test]
async fn tab_create_validation_rejects_bad_argv_and_cwd() {
    // All denials fire in validation, before any shell probe or PTY spawn.
    let server = make_server();
    // Pass the argv capability gate (covered separately) so the validation
    // errors below are reachable.
    let mut token = scoped_token("terminal:create", vec![]);
    token.capabilities.insert("terminal:write".into());

    let denied = call_tool(&server, "tab_create", serde_json::json!({"argv": []}), &token).await;
    assert_eq!(denied.unwrap_err(), "Invalid request: argv must be a non-empty array");

    let denied = call_tool(&server, "tab_create", serde_json::json!({"argv": [""]}), &token).await;
    assert_eq!(denied.unwrap_err(), "Invalid request: argv[0] must be a non-empty string");

    let denied = call_tool(
        &server,
        "tab_create",
        serde_json::json!({"cwd": "/definitely/not/a/dir"}),
        &token,
    )
    .await;
    assert_eq!(denied.unwrap_err(), "Invalid request: cwd must exist and be a directory");

    let denied =
        call_tool(&server, "tab_create", serde_json::json!({"argv": "not-an-array"}), &token).await;
    assert_eq!(denied.unwrap_err(), "argv must be an array of strings");
}

#[tokio::test]
async fn tab_create_argv_requires_unscoped_terminal_write() {
    let server = make_server();

    // terminal:create alone opens a shell; it must not run an arbitrary command.
    let create_only = scoped_token("terminal:create", vec![]);
    let denied = call_tool(
        &server,
        "tab_create",
        serde_json::json!({"argv": ["/bin/echo", "hi"]}),
        &create_only,
    )
    .await;
    assert_eq!(denied.unwrap_err(), "Token lacks terminal:write capability");

    // A scoped terminal:write grant cannot cover the not-yet-created pane.
    let mut scoped_write = scoped_token("terminal:create", vec![]);
    scoped_write.capabilities.insert("terminal:write".into());
    scoped_write.scopes.insert("terminal:write".into(), vec!["pane-1".into()]);
    let denied = call_tool(
        &server,
        "tab_create",
        serde_json::json!({"argv": ["/bin/echo", "hi"]}),
        &scoped_write,
    )
    .await;
    assert_eq!(
        denied.unwrap_err(),
        "Token terminal:write scope cannot cover a new pane; argv is not allowed"
    );
}

#[tokio::test]
async fn pane_split_denied_out_of_scope_pane() {
    let manager = Arc::new(SessionManager::new());
    manager.insert_session_for_test("pane-1", stub_session());
    manager.insert_session_for_test("pane-2", stub_session());
    manager.insert_tab(
        "tab-1".into(),
        serde_json::json!({
            "layout": {"type": "leaf", "paneId": "pane-1", "title": "t", "ratio": 1},
            "active_pane_id": "pane-1",
        }),
    );
    let server = McpServer::new(
        manager,
        Arc::new(tokio::sync::RwLock::new(crate::settings::Settings::default())),
        Arc::new(crate::platform::shell_probe::ShellProbeService::new()),
    );
    let token = scoped_token("terminal:create", vec!["pane-1".into()]);

    // Explicit out-of-scope source pane: denial fires before any session spawn.
    let denied = call_tool(
        &server,
        "pane_split",
        serde_json::json!({"tab_id": "tab-1", "pane_id": "pane-2"}),
        &token,
    )
    .await;
    assert_eq!(denied.unwrap_err(), "Token terminal:create scope does not include pane pane-2");

    // Missing tab: resolved before the scope check (pane id is needed first).
    let denied =
        call_tool(&server, "pane_split", serde_json::json!({"tab_id": "tab-x"}), &token).await;
    assert_eq!(denied.unwrap_err(), "tab not found: tab-x");
}

#[tokio::test]
async fn handle_request_gates_terminal_create() {
    let server = make_server();
    let token = scoped_token("terminal:read", vec![]);

    let request = JsonRpcRequest {
        jsonrpc: "2.0".into(),
        id: Some(serde_json::json!(1)),
        method: "tools/call".into(),
        params: Some(serde_json::json!({
            "name": "tab_create",
            "arguments": {}
        })),
    };

    let response = handle_request(&server, request, &token).await.expect("response");
    let error = response.error.expect("capability gate must reject tab_create");
    assert!(
        error.message.contains("Token lacks terminal:create capability"),
        "unexpected error message: {}",
        error.message
    );
}

async fn read_resource_request(
    server: &McpServer,
    uri: &str,
    token: &TokenInfo,
) -> crate::mcp::server::JsonRpcResponse {
    let request = JsonRpcRequest {
        jsonrpc: "2.0".into(),
        id: Some(serde_json::json!(1)),
        method: "resources/read".into(),
        params: Some(serde_json::json!({"uri": uri})),
    };
    handle_request(server, request, token).await.expect("response")
}

#[tokio::test]
async fn resources_read_requires_terminal_read_capability() {
    let server = make_server();
    // workspace:read alone must not expose terminal panes.
    let token = scoped_token("workspace:read", vec![]);

    let response = read_resource_request(&server, "terminal://pane-1/screen", &token).await;
    assert!(response.result.is_none());
    let error = response.error.expect("capability gate must reject resources/read");
    assert!(
        error.message.contains("Token lacks terminal:read capability"),
        "unexpected error message: {}",
        error.message
    );
}

#[tokio::test]
async fn resources_read_enforces_pane_scope() {
    let server = make_server();
    let token = scoped_token("terminal:read", vec!["pane-1".into()]);

    let allowed = read_resource_request(&server, "terminal://pane-1/screen", &token).await;
    assert!(allowed.error.is_none(), "in-scope read should succeed: {:?}", allowed.error);
    let allowed = read_resource_request(&server, "terminal://pane-1/scrollback", &token).await;
    assert!(allowed.error.is_none(), "in-scope read should succeed: {:?}", allowed.error);

    for uri in ["terminal://pane-2/screen", "terminal://pane-2/scrollback"] {
        let response = read_resource_request(&server, uri, &token).await;
        assert!(response.result.is_none(), "{uri} must not return out-of-scope content");
        let error = response.error.expect("scope gate must reject out-of-scope read");
        assert!(
            error.message.contains("does not include pane pane-2"),
            "unexpected error message for {uri}: {}",
            error.message
        );
    }
}

#[tokio::test]
async fn resources_sessions_are_filtered_by_scope() {
    let server = make_server();
    let token = scoped_token("terminal:read", vec!["pane-1".into()]);

    let response = read_resource_request(&server, "terminal://sessions", &token).await;
    let result = response.result.expect("sessions read should succeed");
    let text = result["contents"][0]["text"].as_str().expect("text content");
    let sessions: Vec<serde_json::Value> = serde_json::from_str(text).expect("sessions json");
    let pane_ids: Vec<&str> = sessions.iter().filter_map(|s| s["pane_id"].as_str()).collect();
    assert_eq!(pane_ids, vec!["pane-1"], "only in-scope panes should be listed");
}

fn viewer_server(root: &std::path::Path) -> (McpServer, Arc<SessionManager>) {
    let manager = Arc::new(SessionManager::new());
    manager.insert_session_for_test(
        "pane-1",
        crate::session::test_support::stub_session_with_cwd(root.to_path_buf()),
    );
    let server = McpServer::new(
        manager.clone(),
        Arc::new(tokio::sync::RwLock::new(crate::settings::Settings::default())),
        Arc::new(crate::platform::shell_probe::ShellProbeService::new()),
    );
    (server, manager)
}

#[tokio::test]
async fn file_viewer_open_is_listed_with_read_only_annotations() {
    let server = make_server();
    let tool = server
        .tools
        .list_tools()
        .into_iter()
        .find(|tool| tool.name == "file_viewer_open")
        .expect("file_viewer_open missing from tools/list");
    assert_eq!(tool.input_schema["required"], serde_json::json!(["path"]));
    let annotations = tool.annotations.expect("annotations");
    assert_eq!(annotations["readOnlyHint"], true);
    assert_eq!(annotations["idempotentHint"], true);
}

#[tokio::test]
async fn file_viewer_open_requires_workspace_read_capability() {
    let server = make_server();
    let token = scoped_token("terminal:read", vec![]);

    let request = JsonRpcRequest {
        jsonrpc: "2.0".into(),
        id: Some(serde_json::json!(1)),
        method: "tools/call".into(),
        params: Some(serde_json::json!({
            "name": "file_viewer_open",
            "arguments": {"pane_id": "pane-1", "path": "README.md"}
        })),
    };

    let response = handle_request(&server, request, &token).await.expect("response");
    let error = response.error.expect("missing capability must fail before the tool runs");
    assert!(error.message.contains("Token lacks workspace:read capability"), "{}", error.message);
}

#[tokio::test]
async fn file_viewer_open_respects_path_scope_and_delivers_to_main_clients() {
    let _env = crate::test_support::EnvGuard::new(&["HOME"]);
    let sandbox = HomeSandbox::new("viewer");
    let (server, manager) = viewer_server(&sandbox.root.join("inside"));

    // A disconnected UI cannot present the viewer.
    let token = scoped_token(
        "workspace:read",
        vec![sandbox.root.join("inside").to_string_lossy().into_owned()],
    );
    let denied =
        call_tool(&server, "file_viewer_open", serde_json::json!({"path": "f.txt"}), &token).await;
    assert_eq!(denied.unwrap_err(), "NO_UI_CLIENT: no connected main UI client");

    // Detached windows are not a presentation target either.
    let (_, _detached_rx) =
        manager.add_sync_client_with_role(crate::session::SyncClientRole::Detached);
    let denied =
        call_tool(&server, "file_viewer_open", serde_json::json!({"path": "f.txt"}), &token).await;
    assert_eq!(denied.unwrap_err(), "NO_UI_CLIENT: no connected main UI client");

    let (_, mut main_rx) = manager.add_sync_client();
    let out = call_tool(&server, "file_viewer_open", serde_json::json!({"path": "f.txt"}), &token)
        .await
        .unwrap();
    let value: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(value["ok"], true);
    assert_eq!(value["pane_id"], "pane-1");
    assert_eq!(value["path"], "f.txt");
    assert_eq!(value["title"], "f.txt");
    assert_eq!(value["delivered_clients"], 1);

    let msg: serde_json::Value =
        serde_json::from_str(&main_rx.try_recv().expect("main client")).unwrap();
    assert_eq!(msg["type"], "open_file_viewer");
    assert_eq!(msg["request_id"], value["request_id"]);
}

#[tokio::test]
async fn file_viewer_open_denied_outside_the_agent_scope() {
    let _env = crate::test_support::EnvGuard::new(&["HOME"]);
    let sandbox = HomeSandbox::new("viewer-scope");
    let (server, manager) = viewer_server(&sandbox.root.join("inside"));
    let (_, _main_rx) = manager.add_sync_client();
    let token = scoped_token(
        "workspace:read",
        vec![sandbox.root.join("outside").to_string_lossy().into_owned()],
    );

    let denied =
        call_tool(&server, "file_viewer_open", serde_json::json!({"path": "f.txt"}), &token).await;
    assert_eq!(denied.unwrap_err(), "SCOPE_DENIED: token scope does not include path");
}
