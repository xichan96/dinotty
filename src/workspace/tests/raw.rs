use super::super::{workspace_raw, PanePathQuery};
use super::{response_json, workspace_session};
use axum::body::to_bytes;
use axum::extract::State;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use std::fs;
use std::sync::Arc;
use tempfile::TempDir;

use crate::session::SessionManager;

fn manager_with(root: &std::path::Path) -> Arc<SessionManager> {
    let manager = Arc::new(SessionManager::new());
    manager.insert_session("p1", workspace_session(root.to_path_buf()));
    manager
}

async fn raw(
    manager: Arc<SessionManager>,
    path: &str,
    range: Option<&str>,
) -> axum::response::Response {
    let mut headers = HeaderMap::new();
    if let Some(range) = range {
        headers.insert(header::RANGE, HeaderValue::from_str(range).unwrap());
    }
    workspace_raw(
        State(manager),
        axum::extract::Query(PanePathQuery { pane_id: "p1".into(), path: path.into(), cwd: None }),
        headers,
    )
    .await
}

async fn body_bytes(response: axum::response::Response) -> Vec<u8> {
    to_bytes(response.into_body(), usize::MAX).await.unwrap().to_vec()
}

fn header(response: &axum::response::Response, name: header::HeaderName) -> &str {
    response.headers().get(name).unwrap().to_str().unwrap()
}

#[tokio::test]
async fn raw_serves_a_whole_file_with_ranges_advertised() {
    let tmp = TempDir::new().unwrap();
    fs::write(tmp.path().join("note.txt"), "abcdefghij").unwrap();

    let response = raw(manager_with(tmp.path()), "note.txt", None).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(header(&response, header::CONTENT_LENGTH), "10");
    assert_eq!(header(&response, header::ACCEPT_RANGES), "bytes");
    assert!(header(&response, header::CONTENT_TYPE).starts_with("text/plain"));
    assert_eq!(body_bytes(response).await, b"abcdefghij");
}

#[tokio::test]
async fn raw_serves_byte_ranges() {
    let tmp = TempDir::new().unwrap();
    fs::write(tmp.path().join("note.txt"), "abcdefghij").unwrap();
    let manager = manager_with(tmp.path());

    let middle = raw(Arc::clone(&manager), "note.txt", Some("bytes=2-5")).await;
    assert_eq!(middle.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(header(&middle, header::CONTENT_RANGE), "bytes 2-5/10");
    assert_eq!(header(&middle, header::CONTENT_LENGTH), "4");
    assert_eq!(body_bytes(middle).await, b"cdef");

    let suffix = raw(Arc::clone(&manager), "note.txt", Some("bytes=-3")).await;
    assert_eq!(suffix.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(header(&suffix, header::CONTENT_RANGE), "bytes 7-9/10");
    assert_eq!(body_bytes(suffix).await, b"hij");

    let open_ended = raw(manager, "note.txt", Some("bytes=7-")).await;
    assert_eq!(open_ended.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(header(&open_ended, header::CONTENT_RANGE), "bytes 7-9/10");
    assert_eq!(body_bytes(open_ended).await, b"hij");
}

#[tokio::test]
async fn raw_rejects_unsatisfiable_ranges() {
    let tmp = TempDir::new().unwrap();
    fs::write(tmp.path().join("note.txt"), "abcdefghij").unwrap();
    let manager = manager_with(tmp.path());

    for range in ["bytes=99-", "bytes=5-2", "bytes=-0"] {
        let response = raw(Arc::clone(&manager), "note.txt", Some(range)).await;
        assert_eq!(response.status(), StatusCode::RANGE_NOT_SATISFIABLE, "{range}");
        assert_eq!(header(&response, header::CONTENT_RANGE), "bytes */10", "{range}");
        assert_eq!(body_bytes(response).await.len(), 0);
    }
}

#[tokio::test]
async fn raw_falls_back_to_the_full_file_for_a_malformed_range() {
    let tmp = TempDir::new().unwrap();
    fs::write(tmp.path().join("note.txt"), "abcdefghij").unwrap();

    let response = raw(manager_with(tmp.path()), "note.txt", Some("items=0-1")).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_bytes(response).await, b"abcdefghij");
}

#[tokio::test]
async fn raw_serves_an_empty_file() {
    let tmp = TempDir::new().unwrap();
    fs::write(tmp.path().join("empty.txt"), "").unwrap();

    let response = raw(manager_with(tmp.path()), "empty.txt", Some("bytes=0-0")).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(header(&response, header::CONTENT_LENGTH), "0");
    assert_eq!(body_bytes(response).await.len(), 0);
}

#[tokio::test]
async fn raw_rejects_directories_and_unknown_panes() {
    let tmp = TempDir::new().unwrap();
    fs::create_dir(tmp.path().join("docs")).unwrap();

    let directory = raw(manager_with(tmp.path()), "docs", None).await;
    assert_eq!(directory.status(), StatusCode::BAD_REQUEST);
    assert_eq!(response_json(directory).await["error"]["code"], "not_a_file");

    let unknown = raw(Arc::new(SessionManager::new()), "note.txt", None).await;
    assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
    assert_eq!(response_json(unknown).await["error"]["code"], "pane_not_found");
}

#[cfg(unix)]
#[tokio::test]
async fn raw_rejects_symlinks_that_escape_the_workspace() {
    use std::os::unix::fs::symlink;
    let tmp = TempDir::new().unwrap();
    let outside = TempDir::new().unwrap();
    fs::write(outside.path().join("secret.txt"), "no").unwrap();
    symlink(outside.path().join("secret.txt"), tmp.path().join("link.txt")).unwrap();

    let response = raw(manager_with(tmp.path()), "link.txt", None).await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(response_json(response).await["error"]["code"], "outside_workspace");
}
