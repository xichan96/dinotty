use super::super::{workspace_resolve, workspace_resolve_abs, ResolveQuery};
use super::{response_json, workspace_session};
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use std::fs;
use std::sync::Arc;
use tempfile::TempDir;

use crate::session::SessionManager;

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
