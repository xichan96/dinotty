use super::super::{
    prepare_upload_base, upload_cap_label_bytes, upload_io_err, uploads_default_dir,
    uploads_status, workspace_upload, workspace_uploads, UploadQuery, WorkspaceUploadResponse,
    INSUFFICIENT_STORAGE,
};
use super::{response_json, workspace_session};
use axum::{
    body::Body,
    extract::{FromRequest, State},
    http::{Request, StatusCode},
    routing::{get, post},
    Router,
};
use axum_extra::extract::Multipart;
use std::fs;
use std::sync::Arc;
use tempfile::TempDir;
use tokio::sync::RwLock;

use crate::session::SessionManager;
use crate::settings::{default_upload_dir, Settings, SettingsState};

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

#[tokio::test]
async fn workspace_upload_success_body_carries_only_saved() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().to_path_buf();
    let manager = Arc::new(SessionManager::new());
    manager.insert_session("p1", workspace_session(root.clone()));
    // Workspace upload pairs each `path` with the following `file` field; a
    // nested destination directory must already exist (the handler validates
    // the parent before writing).
    fs::create_dir(root.join("sub")).unwrap();
    let settings_state =
        Arc::new(RwLock::new(Settings { upload_file_cap_mb: 0, ..Settings::default() }));

    let response = workspace_upload_request(
        manager,
        settings_state,
        vec![("a.txt", "a.txt", b"one".to_vec()), ("b.txt", "sub/b.txt", b"two".to_vec())],
    )
    .await;

    let status = response.status();
    let json = response_json(response).await;
    assert_eq!(status, StatusCode::OK, "unexpected body: {json}");
    // The wire shape is exact: `saved` always present, `errors` omitted when
    // every file succeeded.
    assert_eq!(json, serde_json::json!({ "saved": ["a.txt", "sub/b.txt"] }));
    assert!(json.get("errors").is_none());
    assert!(root.join("sub/b.txt").exists());
}

#[test]
fn workspace_upload_response_serializes_errors_only_when_present() {
    let clean = serde_json::to_value(WorkspaceUploadResponse {
        saved: vec!["a.txt".to_owned()],
        errors: None,
    })
    .unwrap();
    assert_eq!(clean, serde_json::json!({ "saved": ["a.txt"] }));

    let partial = serde_json::to_value(WorkspaceUploadResponse {
        saved: vec![],
        errors: Some(vec!["write b.txt: denied".to_owned()]),
    })
    .unwrap();
    assert_eq!(partial, serde_json::json!({ "saved": [], "errors": ["write b.txt: denied"] }));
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
