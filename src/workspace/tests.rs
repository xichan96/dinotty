use super::*;
use axum::{
    body::{to_bytes, Body},
    extract::{FromRequest, State},
    http::{Request, StatusCode},
    response::IntoResponse,
    routing::{get, post},
    Router,
};
use axum_extra::extract::Multipart;
use std::{
    ffi::OsString,
    fmt::Write,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};
use tempfile::TempDir;
use tokio::sync::RwLock;

use crate::session::{CwdState, Session, SessionBackend, SessionManager, SessionStatus, SyncState};
use crate::settings::{default_upload_dir, Settings, SettingsState};
use crate::vt_screen::VirtualScreen;

#[test]
fn normalize_join_rejects_parent_dir() {
    let tmp = TempDir::new().unwrap();
    let result = normalize_join(tmp.path(), "../etc/passwd");
    assert!(result.is_err());
}

#[test]
fn normalize_join_rejects_nested_parent_dir() {
    let tmp = TempDir::new().unwrap();
    let result = normalize_join(tmp.path(), "foo/../../etc");
    assert!(result.is_err());
}

#[test]
fn normalize_join_accepts_normal_subdir() {
    let tmp = TempDir::new().unwrap();
    let result = normalize_join(tmp.path(), "subdir/file.txt").unwrap();
    assert_eq!(result, tmp.path().join("subdir").join("file.txt"));
}

#[test]
fn normalize_join_handles_dot_and_empty() {
    let tmp = TempDir::new().unwrap();
    assert_eq!(normalize_join(tmp.path(), ".").unwrap(), tmp.path().to_path_buf());
    assert_eq!(normalize_join(tmp.path(), "").unwrap(), tmp.path().to_path_buf());
}

#[test]
fn normalize_join_strips_leading_slash() {
    let tmp = TempDir::new().unwrap();
    let result = normalize_join(tmp.path(), "/foo/bar").unwrap();
    assert_eq!(result, tmp.path().join("foo").join("bar"));
}

struct EnvVarGuard {
    name: &'static str,
    previous: Option<OsString>,
}

impl EnvVarGuard {
    fn set(name: &'static str, value: &Path) -> Self {
        let previous = std::env::var_os(name);
        std::env::set_var(name, value);
        Self { name, previous }
    }
}

impl Drop for EnvVarGuard {
    fn drop(&mut self) {
        if let Some(previous) = &self.previous {
            std::env::set_var(self.name, previous);
        } else {
            std::env::remove_var(self.name);
        }
    }
}

#[test]
fn resolve_user_path_expands_temp_tokens() {
    // Point the env tokens at the base std::env::temp_dir() already resolves to.
    // Setting them to a fresh TempDir made parallel tests' TempDir::new() roots
    // nest inside it; when this test dropped it, their files vanished mid-test and
    // tests like prepare_upload_base_maps_unavailable_dir_to_400 flaked in CI.
    let base = std::env::temp_dir();

    #[cfg(windows)]
    {
        let _temp_guard = EnvVarGuard::set("TEMP", &base);
        let _tmp_guard = EnvVarGuard::set("TMP", &base);

        assert_eq!(resolve_user_path(None, "%TEMP%"), base);
        assert_eq!(resolve_user_path(None, "%temp%\\dinotty"), base.join("dinotty"));
        assert_eq!(resolve_user_path(None, "%TMP%/dinotty"), base.join("dinotty"));
        assert_eq!(resolve_user_path(None, "x%TEMP%\\dinotty"), PathBuf::from("x%TEMP%\\dinotty"));
    }

    #[cfg(not(windows))]
    {
        let _guard = EnvVarGuard::set("TMPDIR", &base);

        assert_eq!(resolve_user_path(None, "$TMPDIR"), base);
        assert_eq!(resolve_user_path(None, "$TMPDIR/dinotty"), base.join("dinotty"));
        assert_eq!(resolve_user_path(None, "${TMPDIR}/dinotty"), base.join("dinotty"));
        assert_eq!(resolve_user_path(None, "$TMPDIR//dinotty"), base.join("dinotty"));
        assert_eq!(
            resolve_user_path(None, "$TMPDIRish/dinotty"),
            PathBuf::from("$TMPDIRish/dinotty")
        );
        assert_eq!(resolve_user_path(None, "x$TMPDIR/dinotty"), PathBuf::from("x$TMPDIR/dinotty"));
    }
}

#[test]
fn is_user_path_recognizes_tilde_and_absolute() {
    // `Path::is_absolute` is prefix-aware on Windows, so a Unix-style `/tmp`
    // path is not absolute there; assert with a platform-native absolute path.
    let absolute = if cfg!(windows) { r"C:\tmp\a.txt" } else { "/tmp/a.txt" };
    assert!(is_user_path(absolute));
    assert!(is_user_path("~/notes.md"));
    assert!(is_user_path("  ~  "));
    assert!(!is_user_path("src/main.rs"));
    assert!(!is_user_path("./src/main.rs"));
    // `~user` is a shell user-path form, not a home expansion we support here;
    // it must not be treated as an absolute path.
    assert!(!is_user_path("~user/notes.md"));
}

async fn resolve_request(
    manager: Arc<SessionManager>,
    pane_id: &str,
    path: &str,
) -> axum::response::Response {
    workspace_resolve(
        State(manager),
        axum::extract::Query(ResolveQuery { pane_id: pane_id.into(), path: path.into() }),
    )
    .await
    .into_response()
}

#[tokio::test]
async fn workspace_resolve_resolves_relative_against_session_root() {
    let root = TempDir::new().unwrap();
    fs::create_dir(root.path().join("sub")).unwrap();
    fs::write(root.path().join("sub/a.txt"), b"x").unwrap();
    let manager = Arc::new(SessionManager::new());
    manager.insert_session("p1", workspace_session(root.path().to_path_buf()));

    for path in ["sub/a.txt", "./sub/a.txt"] {
        let response = resolve_request(Arc::clone(&manager), "p1", path).await;
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        let json = response_json(response).await;
        assert_eq!(json["rel"].as_str(), Some("sub/a.txt"), "{path}");
    }
}

#[tokio::test]
async fn workspace_resolve_rejects_parent_dir() {
    let root = TempDir::new().unwrap();
    let manager = Arc::new(SessionManager::new());
    manager.insert_session("p1", workspace_session(root.path().to_path_buf()));

    let response = resolve_request(manager, "p1", "../outside.txt").await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let json = response_json(response).await;
    assert_eq!(json["error"]["code"], "invalid_path");
}

#[tokio::test]
async fn preview_token_covers_the_parent_directory_only() {
    // A page in `docs/prototype/` links `../assets/app.css`. The token covers
    // `docs/` (the parent), so the `../` stays inside it, while a file at the
    // workspace root stays out of reach.
    //
    // The parent is only widened far enough for assets: a sibling of the
    // document's directory that is *not* a renderable asset (here `notes.md`)
    // stays unreachable, and the document's own directory keeps its old reach.
    let root = TempDir::new().unwrap();
    let proto = root.path().join("docs").join("prototype");
    let assets = root.path().join("docs").join("assets");
    fs::create_dir_all(&proto).unwrap();
    fs::create_dir_all(&assets).unwrap();
    fs::write(proto.join("index.html"), b"<link href=\"../assets/app.css\">").unwrap();
    fs::write(proto.join("table.csv"), b"a,b\n1,2\n").unwrap();
    fs::write(assets.join("app.css"), b"body{color:red}").unwrap();
    fs::write(root.path().join("docs").join("notes.md"), b"private notes").unwrap();
    fs::write(root.path().join("secret.txt"), b"top secret").unwrap();

    let manager = Arc::new(SessionManager::new());
    manager.insert_session("p1", workspace_session(root.path().to_path_buf()));

    let response = workspace_preview_token(
        State(Arc::clone(&manager)),
        axum::Json(PreviewTokenBody {
            pane_id: "p1".into(),
            path: "docs/prototype/index.html".into(),
        }),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let json = response_json(response).await;
    assert_eq!(json["base_path"].as_str(), Some("prototype"));
    let token = json["token"].as_str().unwrap().to_string();

    let serve =
        |path: &str| serve_preview_asset(axum::extract::Path((token.clone(), path.to_string())));

    assert_eq!(serve("assets/app.css").await.status(), StatusCode::OK);
    // The document's own directory is unchanged: any file there still loads.
    assert_eq!(serve("prototype/table.csv").await.status(), StatusCode::OK);
    // The widening above it is assets-only, not a second directory.
    assert_eq!(serve("notes.md").await.status(), StatusCode::NOT_FOUND);
    assert_eq!(serve("secret.txt").await.status(), StatusCode::NOT_FOUND);
}

#[test]
fn path_must_be_under_accepts_child() {
    let tmp = TempDir::new().unwrap();
    let child = tmp.path().join("sub");
    fs::create_dir(&child).unwrap();
    assert!(path_must_be_under(tmp.path(), &child).is_ok());
}

#[test]
fn path_must_be_under_rejects_outside() {
    let tmp1 = TempDir::new().unwrap();
    let tmp2 = TempDir::new().unwrap();
    assert!(path_must_be_under(tmp1.path(), tmp2.path()).is_err());
}

#[test]
fn suffixed_upload_name_preserves_tar_gz() {
    assert_eq!(suffixed_upload_name("archive.tar.gz", 1), "archive (1).tar.gz");
}

#[test]
fn suffixed_upload_name_preserves_tar_bz2() {
    assert_eq!(suffixed_upload_name("archive.tar.bz2", 2), "archive (2).tar.bz2");
}

#[test]
fn suffixed_upload_name_handles_single_extension() {
    assert_eq!(suffixed_upload_name("note.txt", 1), "note (1).txt");
}

#[test]
fn suffixed_upload_name_handles_no_extension() {
    assert_eq!(suffixed_upload_name("README", 1), "README (1)");
}

#[test]
fn suffixed_upload_name_keeps_only_allowed_compounds() {
    assert_eq!(suffixed_upload_name("a.b.pdf", 1), "a.b (1).pdf");
}

#[test]
fn suffixed_upload_name_dotfile_compound_falls_back_without_empty_stem() {
    let suffixed = suffixed_upload_name(".tar.gz", 1);
    assert_eq!(suffixed, ".tar (1).gz");
    assert!(!suffixed.starts_with(" (1)"));
}

fn upload_state(settings: Settings) -> crate::context::SessionCtx {
    crate::context::SessionCtx {
        manager: Arc::new(SessionManager::new()),
        settings: Arc::new(RwLock::new(settings)),
    }
}

fn upload_router(settings: Settings) -> Router {
    Router::new()
        .route("/api/uploads", post(workspace_uploads).get(uploads_status))
        .route("/api/uploads/default-dir", get(uploads_default_dir))
        .with_state(upload_state(settings))
}

fn upload_settings(upload_dir: String, upload_file_cap_mb: u64) -> Settings {
    Settings { upload_dir, upload_file_cap_mb, ..Settings::default() }
}

fn multipart_request(parts: Vec<(&str, Vec<u8>)>) -> Request<Body> {
    let boundary = "dinotty-test-boundary";
    let mut body = Vec::new();
    for (filename, data) in parts {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!(
                "Content-Disposition: form-data; name=\"files\"; filename=\"{filename}\"\r\n\
                 Content-Type: application/octet-stream\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(&data);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());

    Request::builder()
        .method("POST")
        .uri("/api/uploads")
        .header("content-type", format!("multipart/form-data; boundary={boundary}"))
        .body(Body::from(body))
        .unwrap()
}

async fn response_json(response: axum::response::Response) -> serde_json::Value {
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

async fn upload_request(
    state: crate::context::SessionCtx,
    request: Request<Body>,
) -> axum::response::Response {
    let multipart = Multipart::from_request(request, &()).await.unwrap();
    workspace_uploads(State(state), multipart).await
}

#[tokio::test]
async fn workspace_uploads_rejects_over_file_cap_without_orphan() {
    let tmp = TempDir::new().unwrap();
    let state = upload_state(upload_settings(tmp.path().to_string_lossy().to_string(), 1));
    let oversized = vec![b'x'; 1024 * 1024 + 1];

    let response = upload_request(state, multipart_request(vec![("too-big.bin", oversized)])).await;

    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    assert!(!tmp.path().join("too-big.bin").exists());
}

#[tokio::test]
async fn workspace_uploads_default_file_cap_zero_admits_large_file() {
    let tmp = TempDir::new().unwrap();
    let state = upload_state(upload_settings(tmp.path().to_string_lossy().to_string(), 0));
    let large = vec![b'x'; 1024 * 1024 + 1];

    let response = upload_request(state, multipart_request(vec![("large.bin", large)])).await;

    assert_eq!(response.status(), StatusCode::OK);
    let json = response_json(response).await;
    assert_eq!(json["ok"], true);
    assert!(tmp.path().join("large.bin").exists());
}

#[tokio::test]
async fn workspace_uploads_rolls_back_first_file_when_second_exceeds_cap() {
    let tmp = TempDir::new().unwrap();
    let state = upload_state(upload_settings(tmp.path().to_string_lossy().to_string(), 1));
    let oversized = vec![b'x'; 1024 * 1024 + 1];

    let response = upload_request(
        state,
        multipart_request(vec![("first.txt", b"ok".to_vec()), ("second.bin", oversized)]),
    )
    .await;

    assert!(!response.status().is_success());
    assert!(!tmp.path().join("first.txt").exists());
    assert!(!tmp.path().join("second.bin").exists());
}

fn workspace_session(root: PathBuf) -> Arc<Session> {
    let (resize_tx, _resize_rx) = tokio::sync::watch::channel(None);
    let (output_tx, output_rx) = tokio::sync::mpsc::unbounded_channel();
    Arc::new(Session {
        backend: tokio::sync::Mutex::new(SessionBackend::Exited),
        ssh_params: None,
        screen: std::sync::Mutex::new(VirtualScreen::new(80, 24)),
        clients: std::sync::Mutex::new(Vec::new()),
        next_client_id: std::sync::atomic::AtomicU64::new(1),
        tauri_client_id: std::sync::Mutex::new(None),
        input_tx: std::sync::Mutex::new(None),
        status: std::sync::Mutex::new(SessionStatus::Connected),
        is_connected: std::sync::atomic::AtomicBool::new(true),
        size: std::sync::Mutex::new((80, 24)),
        size_owner: std::sync::Mutex::new(None),
        resize_gate: tokio::sync::Mutex::new(()),
        exited: std::sync::Mutex::new(false),
        shell_type: "sh".to_string(),
        shell_launch_kind: crate::platform::shell::ShellLaunchKind::Native,
        tauri_on_exit: std::sync::Mutex::new(None),
        cwd_state: std::sync::Mutex::new(CwdState {
            cwd: root.clone(),
            host_cwd: Some(root),
            sniff_buf: Vec::new(),
        }),
        sync: std::sync::Mutex::new(SyncState::default()),
        #[cfg(test)]
        sync_disable_hook: std::sync::Mutex::new(None),
        resize_tx,
        ssh_cmd_tx: std::sync::Mutex::new(None),
        ssh_handle: tokio::sync::Mutex::new(None),
        sftp_session: std::sync::Mutex::new(None),
        remote_home: std::sync::Mutex::new(None),
        remote_user: std::sync::Mutex::new(None),
        output_tx,
        output_rx: std::sync::Mutex::new(Some(output_rx)),
        pending_results: std::sync::Mutex::new(Vec::new()),
    })
}

fn workspace_multipart(parts: Vec<(&str, &str, Vec<u8>)>) -> Request<Body> {
    let boundary = "dinotty-ws-boundary";
    let mut body = Vec::new();
    for (name, rel, data) in parts {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"path\"\r\n\r\n{rel}\r\n").as_bytes(),
        );
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!(
                "Content-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\n\
                 Content-Type: application/octet-stream\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(&data);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());

    Request::builder()
        .method("POST")
        .uri("/api/workspace/upload")
        .header("content-type", format!("multipart/form-data; boundary={boundary}"))
        .body(Body::from(body))
        .unwrap()
}

async fn workspace_upload_request(
    manager: Arc<SessionManager>,
    settings_state: SettingsState,
    parts: Vec<(&str, &str, Vec<u8>)>,
) -> axum::response::Response {
    let multipart = Multipart::from_request(workspace_multipart(parts), &()).await.unwrap();
    workspace_upload(
        State(crate::context::SessionCtx { manager, settings: settings_state }),
        axum::extract::Query(UploadQuery { pane_id: "p1".into(), dir: "".into(), cwd: None }),
        multipart,
    )
    .await
}

#[tokio::test]
async fn workspace_upload_rejects_over_cap_without_orphan() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().to_path_buf();
    let manager = Arc::new(SessionManager::new());
    manager.insert_session("p1", workspace_session(root.clone()));
    let settings_state =
        Arc::new(RwLock::new(Settings { upload_file_cap_mb: 1, ..Settings::default() }));
    let oversized = vec![b'x'; 1024 * 1024 + 1];

    let response = workspace_upload_request(
        manager,
        settings_state,
        vec![("too-big.bin", "too-big.bin", oversized)],
    )
    .await;

    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    assert!(!tmp.path().join("too-big.bin").exists());
}

#[tokio::test]
async fn workspace_upload_default_cap_zero_admits_large_file() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().to_path_buf();
    let manager = Arc::new(SessionManager::new());
    manager.insert_session("p1", workspace_session(root.clone()));
    let settings_state =
        Arc::new(RwLock::new(Settings { upload_file_cap_mb: 0, ..Settings::default() }));
    let large = vec![b'x'; 1024 * 1024 + 1];

    let response =
        workspace_upload_request(manager, settings_state, vec![("large.bin", "large.bin", large)])
            .await;

    assert_eq!(response.status(), StatusCode::OK);
    assert!(tmp.path().join("large.bin").exists());
}

#[test]
fn upload_cap_label_bytes_formats() {
    assert_eq!(upload_cap_label_bytes(512 * 1024), "512 KB");
    assert_eq!(upload_cap_label_bytes(1024 * 1024), "1 MB");
    assert_eq!(upload_cap_label_bytes(2 * 1024 * 1024 * 1024), "2 GB");
}

#[tokio::test]
async fn uploads_status_returns_status_struct() {
    let tmp = TempDir::new().unwrap();
    let app = upload_router(upload_settings(tmp.path().to_string_lossy().to_string(), 0));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let response = reqwest::get(format!("http://{addr}/api/uploads")).await.unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let json: serde_json::Value = response.json().await.unwrap();
    assert_eq!(json["ok"], true);
    assert_eq!(json["managed"], true);
    assert_eq!(json["foreign"], false);
    assert_eq!(json["empty"], true);
    assert!(json.get("saved").is_none());
    assert!(json.get("deleted").is_none());

    server.abort();
}

#[tokio::test]
async fn uploads_default_dir_returns_backend_default() {
    let tmp = TempDir::new().unwrap();
    let app = upload_router(upload_settings(tmp.path().to_string_lossy().to_string(), 0));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let response = reqwest::get(format!("http://{addr}/api/uploads/default-dir")).await.unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let json: serde_json::Value = response.json().await.unwrap();
    assert_eq!(json["default_dir"], default_upload_dir());

    server.abort();
}

#[tokio::test]
async fn prepare_upload_base_maps_unavailable_dir_to_400() {
    let tmp = TempDir::new().unwrap();
    let file = tmp.path().join("not-a-dir");
    fs::write(&file, b"x").unwrap();
    let settings = upload_settings(file.join("child").to_string_lossy().to_string(), 0);

    let Err(response) = prepare_upload_base(&settings) else {
        panic!("prepare_upload_base unexpectedly succeeded");
    };

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let json = response_json(response).await;
    assert_eq!(json["error"]["code"], "upload_dir_unavailable");
    assert_eq!(json["error"]["message"], "upload dir is invalid or unavailable");
}

#[tokio::test]
async fn upload_io_err_maps_disk_full_to_507() {
    for code in [28, 39, 112] {
        let error = std::io::Error::from_raw_os_error(code);
        let response = upload_io_err(&error);

        assert_eq!(response.status(), StatusCode::INSUFFICIENT_STORAGE);
        let json = response_json(response).await;
        assert_eq!(json["error"]["message"], INSUFFICIENT_STORAGE);
    }
}

#[tokio::test]
async fn upload_io_err_keeps_non_disk_full_as_500() {
    let error = std::io::Error::from_raw_os_error(13);
    let response = upload_io_err(&error);

    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let json = response_json(response).await;
    assert!(json["error"]["message"].as_str().is_some_and(|message| !message.is_empty()), "{json}");
}

#[cfg(unix)]
#[tokio::test]
async fn free_browse_rejects_sensitive_dir() {
    // Regression: browsing a directly-named system dir must be rejected even on
    // macOS, where canonicalize rewrites /etc -> /private/etc; the raw
    // pre-canonicalize sensitivity check is the reliable catch.
    let manager = Arc::new(SessionManager::new());
    let q =
        WorkspaceListQuery { pane_id: String::new(), path: "/etc".into(), root: None, free: true };
    let resp = workspace_list(State(manager), axum::extract::Query(q)).await;
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    let json = response_json(resp).await;
    assert_eq!(json["error"]["code"], "sensitive_path");
}

#[cfg(unix)]
async fn list_workspace(root: &Path, rel: &str) -> serde_json::Value {
    let manager = Arc::new(SessionManager::new());
    manager.insert_session("p1", workspace_session(root.to_path_buf()));
    let q = WorkspaceListQuery { pane_id: "p1".into(), path: rel.into(), root: None, free: false };
    let resp = workspace_list(State(manager), axum::extract::Query(q)).await;
    assert_eq!(resp.status(), StatusCode::OK);
    response_json(resp).await
}

#[cfg(unix)]
fn listed_entry<'a>(json: &'a serde_json::Value, name: &str) -> &'a serde_json::Value {
    json["entries"]
        .as_array()
        .expect("entries array")
        .iter()
        .find(|e| e["name"] == name)
        .unwrap_or_else(|| panic!("entry {name} not listed"))
}

#[cfg(unix)]
#[tokio::test]
async fn list_flags_symlink_to_ancestor_as_cycle() {
    use std::os::unix::fs::symlink;
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    let sub = root.join("sub");
    fs::create_dir(&sub).unwrap();
    symlink(root, sub.join("up")).unwrap();

    let json = list_workspace(root, "sub").await;
    let entry = listed_entry(&json, "up");

    assert_eq!(entry["is_symlink"], true);
    assert_eq!(entry["is_dir"], true);
    assert_eq!(entry["is_cycle"], true);
}

#[cfg(unix)]
#[tokio::test]
async fn list_flags_self_symlink_as_cycle() {
    use std::os::unix::fs::symlink;
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    // Resolves to the listed directory itself.
    symlink(".", root.join("self")).unwrap();

    let json = list_workspace(root, "").await;
    let entry = listed_entry(&json, "self");

    assert_eq!(entry["is_symlink"], true);
    assert_eq!(entry["is_dir"], true);
    assert_eq!(entry["is_cycle"], true);
}

#[cfg(unix)]
#[tokio::test]
async fn list_does_not_flag_sibling_symlink_as_cycle() {
    use std::os::unix::fs::symlink;
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    let a = root.join("a");
    fs::create_dir(&a).unwrap();
    fs::create_dir(root.join("b")).unwrap();
    symlink("../b", a.join("to_b")).unwrap();

    let json = list_workspace(root, "a").await;
    let entry = listed_entry(&json, "to_b");

    assert_eq!(entry["is_symlink"], true);
    assert_eq!(entry["is_dir"], true);
    assert_eq!(entry["is_cycle"], false);
}

#[cfg(unix)]
#[tokio::test]
async fn list_keeps_broken_symlink_without_panicking() {
    use std::os::unix::fs::symlink;
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    symlink("missing-target", root.join("dangling")).unwrap();

    let json = list_workspace(root, "").await;
    let entry = listed_entry(&json, "dangling");

    assert_eq!(entry["is_symlink"], true);
    assert_eq!(entry["is_dir"], false);
    assert_eq!(entry["is_cycle"], false);
}

#[tokio::test]
async fn free_browse_allows_normal_dir() {
    let tmp = TempDir::new().unwrap();
    let manager = Arc::new(SessionManager::new());
    let q = WorkspaceListQuery {
        pane_id: String::new(),
        path: tmp.path().to_string_lossy().into_owned(),
        root: None,
        free: true,
    };
    let resp = workspace_list(State(manager), axum::extract::Query(q)).await;
    assert_eq!(resp.status(), StatusCode::OK);
}

#[test]
fn byte_offset_to_column_ascii() {
    let line = b"fn main() {}";
    assert_eq!(byte_offset_to_column(line, 0), 1);
    assert_eq!(byte_offset_to_column(line, 3), 4);
    assert_eq!(byte_offset_to_column(line, 6), 7);
}

#[test]
fn byte_offset_to_column_multibyte_bmp() {
    // "中fn" - "中" is 3 UTF-8 bytes, 1 UTF-16 unit (BMP).
    let line = "中fn".as_bytes();
    assert_eq!(byte_offset_to_column(line, 0), 1);
    assert_eq!(byte_offset_to_column(line, 3), 2);
}

#[test]
fn byte_offset_to_column_offset_clamped() {
    let line = b"abc";
    assert_eq!(byte_offset_to_column(line, 99), 4);
}

#[test]
fn parse_rg_json_extracts_match_fields() {
    let stdout = r#"{"type":"begin","data":{"path":{"text":"src/main.rs"}}}
{"type":"match","data":{"path":{"text":"src/main.rs"},"lines":{"text":"fn main() {}\n"},"line_number":1,"absolute_offset":0,"submatches":[{"match":{"text":"fn"},"start":0,"end":2}]}}
{"type":"end","data":{"path":{"text":"src/main.rs"}}}
"#;

    let matches = parse_rg_json(stdout, 100);
    assert_eq!(matches.len(), 1);
    let m = &matches[0];
    assert_eq!(m.file_path, "src/main.rs");
    assert_eq!(m.line, 1);
    assert_eq!(m.column, 1);
    assert_eq!(m.line_text, "fn main() {}");
}

#[test]
fn parse_rg_json_strips_dot_slash_prefix() {
    let stdout = r#"{"type":"match","data":{"path":{"text":"./src/lib.rs"},"lines":{"text":"pub fn x()\n"},"line_number":5,"absolute_offset":42,"submatches":[{"match":{"text":"fn"},"start":4,"end":6}]}}
"#;
    let matches = parse_rg_json(stdout, 100);
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].file_path, "src/lib.rs");
    assert_eq!(matches[0].line, 5);
    assert_eq!(matches[0].column, 5);
}

#[test]
fn parse_rg_json_skips_non_match_types() {
    let stdout = r#"{"type":"begin","data":{"path":{"text":"a.rs"}}}
{"type":"match","data":{"path":{"text":"a.rs"},"lines":{"text":"x\n"},"line_number":1,"absolute_offset":0,"submatches":[{"match":{"text":"x"},"start":0,"end":1}]}}
{"type":"end","data":{"path":{"text":"a.rs"}}}
{"type":"summary","data":{"elapsed_total":{"secs":0,"nanos":1},"stats":{}}}
"#;
    let matches = parse_rg_json(stdout, 100);
    assert_eq!(matches.len(), 1);
}

#[test]
fn parse_rg_json_respects_max() {
    let mut stdout = String::new();
    for i in 0..10 {
        let _ = writeln!(
            stdout,
            r#"{{"type":"match","data":{{"path":{{"text":"f{i}.rs"}},"lines":{{"text":"x\n"}},"line_number":1,"absolute_offset":0,"submatches":[{{"match":{{"text":"x"}},"start":0,"end":1}}]}}}}"#
        );
    }
    let matches = parse_rg_json(&stdout, 3);
    assert_eq!(matches.len(), 3);
}

#[test]
fn parse_rg_json_handles_multibyte_line() {
    // "中fn" - "中" at col 1, "fn" starts at byte offset 3 = col 2.
    let stdout = r#"{"type":"match","data":{"path":{"text":"a.rs"},"lines":{"text":"中fn\n"},"line_number":1,"absolute_offset":0,"submatches":[{"match":{"text":"fn"},"start":3,"end":5}]}}
"#;
    let matches = parse_rg_json(stdout, 100);
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].column, 2);
}

async fn resolve_abs_request(
    manager: Arc<SessionManager>,
    pane_id: &str,
    path: &str,
) -> axum::response::Response {
    workspace_resolve_abs(
        State(manager),
        axum::extract::Query(ResolveQuery { pane_id: pane_id.into(), path: path.into() }),
    )
    .await
}

#[tokio::test]
async fn workspace_resolve_abs_resolves_path_outside_workspace_root() {
    let root = TempDir::new().unwrap();
    let outside = TempDir::new().unwrap();
    let outside_file = outside.path().join("note.txt");
    fs::write(&outside_file, b"x").unwrap();
    let manager = Arc::new(SessionManager::new());
    manager.insert_session("p1", workspace_session(root.path().to_path_buf()));

    let response = resolve_abs_request(manager, "p1", outside_file.to_str().unwrap()).await;

    assert_eq!(response.status(), StatusCode::OK);
    let json = response_json(response).await;
    // The handler returns a dunce-simplified path; on Windows canonicalize()
    // alone yields the \\?\ extended-length form, which would never match.
    let expected = dunce::canonicalize(&outside_file).unwrap();
    assert_eq!(json["abs"].as_str(), Some(expected.to_string_lossy().as_ref()));
}

#[tokio::test]
async fn workspace_resolve_abs_resolves_relative_against_session_root() {
    let root = TempDir::new().unwrap();
    fs::write(root.path().join("a.txt"), b"x").unwrap();
    let manager = Arc::new(SessionManager::new());
    manager.insert_session("p1", workspace_session(root.path().to_path_buf()));

    let response = resolve_abs_request(manager, "p1", "./a.txt").await;

    assert_eq!(response.status(), StatusCode::OK);
    let json = response_json(response).await;
    let expected = dunce::canonicalize(root.path().join("a.txt")).unwrap();
    assert_eq!(json["abs"].as_str(), Some(expected.to_string_lossy().as_ref()));
}

#[tokio::test]
async fn workspace_resolve_abs_rejects_missing_path() {
    let root = TempDir::new().unwrap();
    let manager = Arc::new(SessionManager::new());
    manager.insert_session("p1", workspace_session(root.path().to_path_buf()));

    let response = resolve_abs_request(manager, "p1", "/definitely/not/here").await;

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let json = response_json(response).await;
    assert_eq!(json["error"]["code"], "path_not_found");
}

#[test]
fn workspace_search_body_keeps_legacy_defaults() {
    let body: WorkspaceSearchBody = serde_json::from_value(serde_json::json!({
        "pane_id": "p1",
        "path": ".",
        "query": "needle"
    }))
    .unwrap();
    // Cursor-picker callers predate these flags and must keep the old
    // whole-word, case-sensitive literal behaviour.
    assert_eq!(body.regex, None);
    assert_eq!(body.word, None);
    assert_eq!(body.case_sensitive, None);
}

#[test]
fn workspace_search_body_reads_explicit_options() {
    let body: WorkspaceSearchBody = serde_json::from_value(serde_json::json!({
        "pane_id": "p1",
        "path": ".",
        "query": "needle.*",
        "regex": true,
        "word": false,
        "case_sensitive": false
    }))
    .unwrap();
    assert_eq!(body.regex, Some(true));
    assert_eq!(body.word, Some(false));
    assert_eq!(body.case_sensitive, Some(false));
}
