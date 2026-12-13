use super::super::util::MAX_TEXT_PREVIEW;
use super::super::{workspace_meta, PanePathQuery};
use super::{response_json, workspace_session};
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use std::fs;
use std::sync::Arc;
use tempfile::TempDir;

use crate::session::SessionManager;

async fn meta(manager: Arc<SessionManager>, path: &str) -> axum::response::Response {
    workspace_meta(
        State(manager),
        axum::extract::Query(PanePathQuery { pane_id: "p1".into(), path: path.into(), cwd: None }),
    )
    .await
    .into_response()
}

fn manager_with(root: &std::path::Path) -> Arc<SessionManager> {
    let manager = Arc::new(SessionManager::new());
    manager.insert_session("p1", workspace_session(root.to_path_buf()));
    manager
}

#[tokio::test]
async fn meta_reads_text_files_with_language_and_uri() {
    let tmp = TempDir::new().unwrap();
    fs::write(tmp.path().join("main.rs"), "fn main() {}\n").unwrap();
    let manager = manager_with(tmp.path());

    let response = meta(manager, "main.rs").await;
    assert_eq!(response.status(), StatusCode::OK);
    let json = response_json(response).await;
    assert_eq!(json["kind"], "text");
    assert_eq!(json["language"], "rust");
    assert_eq!(json["content"], "fn main() {}\n");
    assert_eq!(json["truncated"], false);
    assert!(json.get("mime").is_none());
    assert!(json["uri"].as_str().unwrap().starts_with("file://"));
}

#[tokio::test]
async fn meta_labels_markdown_and_html_for_their_preview_modes() {
    let tmp = TempDir::new().unwrap();
    fs::write(tmp.path().join("note.md"), "# hi\n").unwrap();
    fs::write(tmp.path().join("page.html"), "<h1>hi</h1>\n").unwrap();
    let manager = manager_with(tmp.path());

    let markdown = response_json(meta(Arc::clone(&manager), "note.md").await).await;
    assert_eq!(markdown["kind"], "markdown");
    assert_eq!(markdown["language"], "markdown");

    let html = response_json(meta(manager, "page.html").await).await;
    assert_eq!(html["kind"], "html");
    assert_eq!(html["language"], "html");
}

#[tokio::test]
async fn meta_describes_media_and_office_files_without_reading_content() {
    let tmp = TempDir::new().unwrap();
    fs::write(tmp.path().join("pic.png"), [0x89, b'P', b'N', b'G']).unwrap();
    fs::write(tmp.path().join("letter.docx"), b"not really a zip").unwrap();
    let manager = manager_with(tmp.path());

    let image = response_json(meta(Arc::clone(&manager), "pic.png").await).await;
    assert_eq!(image["kind"], "image");
    assert_eq!(image["mime"], "image/png");
    assert_eq!(image["truncated"], false);
    assert!(image.get("content").is_none());

    let office = response_json(meta(manager, "letter.docx").await).await;
    assert_eq!(office["kind"], "office");
    assert_eq!(
        office["mime"],
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
    );
}

#[tokio::test]
async fn meta_refuses_binary_and_lut_files_as_unsupported() {
    let tmp = TempDir::new().unwrap();
    fs::write(tmp.path().join("blob.bin"), [0xff, 0xfe, 0x00]).unwrap();
    fs::write(tmp.path().join("grade.cube"), "0.0 0.0 0.0\n").unwrap();
    let manager = manager_with(tmp.path());

    let binary = response_json(meta(Arc::clone(&manager), "blob.bin").await).await;
    assert_eq!(binary["kind"], "unsupported");
    assert_eq!(binary["message"], "binary file");
    assert!(binary.get("content").is_none());

    let lut = response_json(meta(manager, "grade.cube").await).await;
    assert_eq!(lut["kind"], "unsupported");
}

#[tokio::test]
async fn meta_truncates_previews_over_the_text_limit() {
    let tmp = TempDir::new().unwrap();
    let mut body = vec![b'a'; MAX_TEXT_PREVIEW];
    body.extend_from_slice(b"tail");
    fs::write(tmp.path().join("large.txt"), body).unwrap();
    let manager = manager_with(tmp.path());

    let json = response_json(meta(manager, "large.txt").await).await;
    assert_eq!(json["kind"], "text");
    assert_eq!(json["truncated"], true);
    assert_eq!(json["message"], "truncated");
    assert_eq!(json["content"].as_str().unwrap().len(), MAX_TEXT_PREVIEW);
}

#[tokio::test]
async fn meta_rejects_directories_parent_traversal_and_missing_files() {
    let tmp = TempDir::new().unwrap();
    fs::create_dir(tmp.path().join("docs")).unwrap();
    let manager = manager_with(tmp.path());

    let directory = meta(Arc::clone(&manager), "docs").await;
    assert_eq!(directory.status(), StatusCode::BAD_REQUEST);
    assert_eq!(response_json(directory).await["error"]["code"], "not_a_file");

    let traversal = meta(Arc::clone(&manager), "../outside.txt").await;
    assert_eq!(traversal.status(), StatusCode::BAD_REQUEST);
    assert_eq!(response_json(traversal).await["error"]["code"], "invalid_path");

    let missing = meta(manager, "nope.txt").await;
    assert_eq!(missing.status(), StatusCode::BAD_REQUEST);
    assert_eq!(response_json(missing).await["error"]["code"], "not_a_file");
}

#[tokio::test]
async fn meta_rejects_unknown_panes() {
    let manager = Arc::new(SessionManager::new());
    let response = meta(manager, "anything.txt").await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(response_json(response).await["error"]["code"], "pane_not_found");
}

#[cfg(unix)]
#[tokio::test]
async fn meta_rejects_symlinks_that_escape_the_workspace() {
    use std::os::unix::fs::symlink;
    let tmp = TempDir::new().unwrap();
    let outside = TempDir::new().unwrap();
    fs::write(outside.path().join("secret.txt"), "no").unwrap();
    symlink(outside.path().join("secret.txt"), tmp.path().join("link.txt")).unwrap();
    let manager = manager_with(tmp.path());

    let response = meta(manager, "link.txt").await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(response_json(response).await["error"]["code"], "outside_workspace");
}
