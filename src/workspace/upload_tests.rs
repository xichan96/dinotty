//! Unit and handler tests for the upload directory helpers.

use super::*;
use axum::body::{to_bytes, Body};
use axum::extract::{FromRequest, State};
use axum::http::{Request, StatusCode};
use axum::response::IntoResponse;
use axum_extra::extract::Multipart;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use tempfile::TempDir;
use tokio::sync::RwLock;

use crate::context::SessionCtx;
use crate::session::SessionManager;
use crate::settings::{Settings, SettingsState};

async fn json(response: Response) -> serde_json::Value {
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

fn settings_state(upload_dir: &Path) -> SettingsState {
    Arc::new(RwLock::new(Settings {
        upload_dir: upload_dir.to_string_lossy().into_owned(),
        ..Settings::default()
    }))
}

fn ctx(upload_dir: &Path) -> SessionCtx {
    SessionCtx { manager: Arc::new(SessionManager::new()), settings: settings_state(upload_dir) }
}

fn write(base: &Path, name: &str) {
    fs::write(base.join(name), b"x").unwrap();
}

// ── sanitize_upload_basename ───────────────────────────────────

#[test]
fn sanitize_accepts_plain_names_and_rejects_paths_and_controls() {
    assert_eq!(sanitize_upload_basename("report.pdf").unwrap(), "report.pdf");
    assert_eq!(sanitize_upload_basename("文档 1.txt").unwrap(), "文档 1.txt");

    for raw in ["", ".", "..", UPLOAD_MARKER, "a/b", "a\\b", "bad\nname", "\0"] {
        let response = sanitize_upload_basename(raw).expect_err(raw);
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{raw:?}");
    }
}

// ── unique_path ────────────────────────────────────────────────

#[test]
fn unique_path_suffixes_until_free() {
    let dir = TempDir::new().unwrap();
    assert_eq!(unique_path(dir.path(), "a.txt"), dir.path().join("a.txt"));

    write(dir.path(), "a.txt");
    assert_eq!(unique_path(dir.path(), "a.txt"), dir.path().join("a (1).txt"));

    write(dir.path(), "a (1).txt");
    assert_eq!(unique_path(dir.path(), "a.txt"), dir.path().join("a (2).txt"));
}

// ── upload_dir_status / marker ─────────────────────────────────

#[test]
fn upload_dir_status_distinguishes_empty_managed_and_foreign() {
    let dir = TempDir::new().unwrap();

    let empty = upload_dir_status(dir.path()).unwrap();
    assert!(!empty.managed);
    assert!(!empty.foreign);
    assert!(empty.empty);

    write(dir.path(), "unrelated.txt");
    let foreign = upload_dir_status(dir.path()).unwrap();
    assert!(!foreign.managed);
    assert!(foreign.foreign);
    assert!(!foreign.empty);

    write_upload_marker(dir.path()).unwrap();
    let managed = upload_dir_status(dir.path()).unwrap();
    assert!(managed.managed);
    assert!(!managed.foreign);
    assert!(!managed.empty);
}

#[tokio::test]
async fn write_upload_marker_is_idempotent_but_refuses_a_directory() {
    let dir = TempDir::new().unwrap();
    write_upload_marker(dir.path()).unwrap();
    write_upload_marker(dir.path()).unwrap();
    assert!(upload_marker_present(dir.path()));

    let other = TempDir::new().unwrap();
    fs::create_dir(other.path().join(UPLOAD_MARKER)).unwrap();
    let response = write_upload_marker(other.path()).expect_err("marker is a directory");
    // The error kind differs by platform, but the mapping must not: a marker
    // path occupied by a non-file is a conflict on every OS.
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(response_json_code(response).await, "upload_dir_not_managed");
}

async fn response_json_code(response: Response) -> String {
    json(response).await["error"]["code"].as_str().unwrap().to_string()
}

// ── trim_uploads_dir / clear_uploads_dir ───────────────────────

#[test]
fn trim_is_a_noop_for_an_unmanaged_directory() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), "keep.txt");
    write(dir.path(), "other.txt");

    trim_uploads_dir(dir.path(), &[], 0, 0).unwrap();
    assert!(dir.path().join("keep.txt").exists());
    assert!(dir.path().join("other.txt").exists());
}

#[test]
fn trim_removes_non_kept_files_until_the_count_cap_is_met() {
    let dir = TempDir::new().unwrap();
    write_upload_marker(dir.path()).unwrap();
    write(dir.path(), "keep.txt");
    write(dir.path(), "old-1.txt");
    write(dir.path(), "old-2.txt");

    let keep = vec![dir.path().join("keep.txt")];
    trim_uploads_dir(dir.path(), &keep, 0, 0).unwrap();

    assert!(dir.path().join("keep.txt").exists());
    assert!(!dir.path().join("old-1.txt").exists());
    assert!(!dir.path().join("old-2.txt").exists());
}

#[test]
fn clear_requires_a_managed_directory() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), "a.txt");
    let response = clear_uploads_dir(dir.path()).expect_err("unmanaged");
    assert_eq!(response.status(), StatusCode::CONFLICT);
}

#[test]
fn clear_deletes_files_but_keeps_the_marker() {
    let dir = TempDir::new().unwrap();
    write_upload_marker(dir.path()).unwrap();
    write(dir.path(), "a.txt");
    write(dir.path(), "b.txt");

    assert_eq!(clear_uploads_dir(dir.path()).unwrap(), 2);
    assert!(!dir.path().join("a.txt").exists());
    assert!(!dir.path().join("b.txt").exists());
    assert!(upload_marker_present(dir.path()));
}

// ── uploads_adopt / uploads_clear handlers ─────────────────────

#[tokio::test]
async fn uploads_adopt_claims_a_foreign_directory() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), "existing.txt");

    let response = uploads_adopt(State(ctx(dir.path()))).await.into_response();
    assert_eq!(response.status(), StatusCode::OK);
    let json = json(response).await;
    assert_eq!(json["managed"], true);
    assert_eq!(json["foreign"], false);
    assert_eq!(json["empty"], false);
    assert!(upload_marker_present(dir.path()));
}

#[tokio::test]
async fn uploads_clear_reports_the_deleted_count() {
    let dir = TempDir::new().unwrap();
    write_upload_marker(dir.path()).unwrap();
    write(dir.path(), "a.txt");

    let response = uploads_clear(State(ctx(dir.path()))).await.into_response();
    assert_eq!(response.status(), StatusCode::OK);
    let json = json(response).await;
    assert_eq!(json["deleted"], 1);
    assert_eq!(json["managed"], true);
    assert_eq!(json["empty"], true);
}

// ── workspace_uploads multipart rules ──────────────────────────

fn multipart_request(parts: Vec<(&str, Option<&str>, &[u8])>) -> Request<Body> {
    let boundary = "upload-test-boundary";
    let mut body = Vec::new();
    for (name, filename, data) in parts {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        match filename {
            Some(filename) => body.extend_from_slice(
                format!(
                    "Content-Disposition: form-data; name=\"{name}\"; filename=\"{filename}\"\r\n\
                     Content-Type: application/octet-stream\r\n\r\n"
                )
                .as_bytes(),
            ),
            None => body.extend_from_slice(
                format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes(),
            ),
        }
        body.extend_from_slice(data);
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

async fn upload(
    upload_dir: &Path,
    parts: Vec<(&str, Option<&str>, &[u8])>,
) -> axum::response::Response {
    let request = multipart_request(parts);
    let multipart = Multipart::from_request(request, &()).await.unwrap();
    workspace_uploads(State(ctx(upload_dir)), multipart).await
}

#[tokio::test]
async fn uploads_save_files_create_the_marker_and_report_the_status() {
    let dir = TempDir::new().unwrap();

    let response = upload(
        dir.path(),
        vec![("files", Some("a.txt"), b"one"), ("files", Some("b.txt"), b"two")],
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK);
    let json = json(response).await;
    assert_eq!(json["saved"].as_array().unwrap().len(), 2);
    assert_eq!(json["managed"], true);
    assert_eq!(json["empty"], false);
    assert!(upload_marker_present(dir.path()));
    assert_eq!(fs::read(dir.path().join("a.txt")).unwrap(), b"one");
}

#[tokio::test]
async fn uploads_reject_the_path_parameter_and_bad_filenames() {
    let dir = TempDir::new().unwrap();

    let path_field = upload(dir.path(), vec![("path", None, b"sub")]).await;
    assert_eq!(path_field.status(), StatusCode::BAD_REQUEST);
    assert_eq!(json(path_field).await["error"]["code"], "unsupported_parameter");

    let bad_name = upload(dir.path(), vec![("files", Some("bad/name.txt"), b"x")]).await;
    assert_eq!(bad_name.status(), StatusCode::BAD_REQUEST);
    assert_eq!(json(bad_name).await["error"]["code"], "invalid_filename");
}

#[tokio::test]
async fn uploads_keep_a_full_name_history_in_mind() {
    let dir = TempDir::new().unwrap();
    let first = upload(dir.path(), vec![("files", Some("a.txt"), b"one")]).await;
    assert_eq!(first.status(), StatusCode::OK);

    let second = upload(dir.path(), vec![("files", Some("a.txt"), b"two")]).await;
    assert_eq!(second.status(), StatusCode::OK);
    assert_eq!(fs::read(dir.path().join("a.txt")).unwrap(), b"one");
    assert_eq!(fs::read(dir.path().join("a (1).txt")).unwrap(), b"two");
}
