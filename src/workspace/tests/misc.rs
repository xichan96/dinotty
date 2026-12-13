//! Remaining workspace handler seams: cwd, preview tokens, listing and search.

use super::super::preview_ws::serve_preview_asset;
use super::super::{
    workspace_cwd, workspace_list, workspace_preview_token, workspace_search, PaneQuery,
    PreviewTokenBody, WorkspaceListQuery, WorkspaceSearchBody,
};
use super::{response_json, workspace_session};
use axum::extract::State;
use axum::http::StatusCode;
use std::fs;
use std::sync::Arc;
use tempfile::TempDir;

use crate::session::SessionManager;

fn manager_with(root: &std::path::Path) -> Arc<SessionManager> {
    let manager = Arc::new(SessionManager::new());
    manager.insert_session("p1", workspace_session(root.to_path_buf()));
    manager
}

async fn cwd(manager: Arc<SessionManager>, pane: &str) -> axum::response::Response {
    workspace_cwd(State(manager), axum::extract::Query(PaneQuery { pane_id: pane.into() })).await
}

async fn preview_token(manager: Arc<SessionManager>, path: &str) -> axum::response::Response {
    workspace_preview_token(
        State(manager),
        axum::Json(PreviewTokenBody { pane_id: "p1".into(), path: path.into() }),
    )
    .await
}

async fn list(manager: Arc<SessionManager>, q: WorkspaceListQuery) -> axum::response::Response {
    workspace_list(State(manager), axum::extract::Query(q)).await
}

async fn search(
    manager: Arc<SessionManager>,
    body: WorkspaceSearchBody,
) -> axum::response::Response {
    workspace_search(State(manager), axum::Json(body)).await
}

fn search_body(path: &str, query: &str) -> WorkspaceSearchBody {
    WorkspaceSearchBody {
        pane_id: "p1".into(),
        path: path.into(),
        query: query.into(),
        file_pattern: None,
        max_results: None,
        regex: None,
        word: None,
        case_sensitive: None,
    }
}

#[tokio::test]
async fn cwd_reports_the_session_directory_and_uri() {
    let tmp = TempDir::new().unwrap();
    let response = cwd(manager_with(tmp.path()), "p1").await;
    assert_eq!(response.status(), StatusCode::OK);
    let json = response_json(response).await;
    assert_eq!(json["cwd"].as_str(), Some(tmp.path().to_string_lossy().as_ref()));
    assert!(json["uri"].as_str().unwrap().starts_with("file://"));
}

#[tokio::test]
async fn cwd_rejects_unknown_panes() {
    let response = cwd(Arc::new(SessionManager::new()), "missing").await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(response_json(response).await["error"]["code"], "pane_not_found");
}

#[tokio::test]
async fn preview_token_covers_the_document_directory() {
    let tmp = TempDir::new().unwrap();
    fs::create_dir(tmp.path().join("site")).unwrap();
    fs::write(tmp.path().join("site/index.html"), "<html></html>").unwrap();
    let manager = manager_with(tmp.path());

    let file = preview_token(Arc::clone(&manager), "site/index.html").await;
    assert_eq!(file.status(), StatusCode::OK);
    let token = response_json(file).await["token"].as_str().unwrap().to_string();
    assert_eq!(token.len(), 64, "two simple UUIDs, hex encoded");

    let dir = preview_token(manager, "site").await;
    assert_eq!(dir.status(), StatusCode::OK);
    assert_ne!(response_json(dir).await["token"].as_str().unwrap(), "");
}

#[tokio::test]
async fn preview_token_rejects_missing_and_traversing_paths() {
    let tmp = TempDir::new().unwrap();
    let manager = manager_with(tmp.path());

    let missing = preview_token(Arc::clone(&manager), "missing/nope.html").await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    assert_eq!(response_json(missing).await["error"]["code"], "path_not_found");

    let traversal = preview_token(manager, "../outside.html").await;
    assert_eq!(traversal.status(), StatusCode::BAD_REQUEST);
    assert_eq!(response_json(traversal).await["error"]["code"], "invalid_path");
}

#[cfg(unix)]
#[tokio::test]
async fn preview_token_rejects_a_symlinked_directory_that_escapes() {
    use std::os::unix::fs::symlink;
    let tmp = TempDir::new().unwrap();
    let outside = TempDir::new().unwrap();
    symlink(outside.path(), tmp.path().join("linkdir")).unwrap();

    let response = preview_token(manager_with(tmp.path()), "linkdir").await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(response_json(response).await["error"]["code"], "outside_workspace");
}

#[tokio::test]
async fn preview_token_rejects_ssh_sessions() {
    let manager = Arc::new(SessionManager::new());
    manager.insert_session("p1", crate::session::test_support::stub_ssh_session());

    let response = preview_token(manager, "index.html").await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(response_json(response).await["error"]["code"], "unsupported_for_ssh");
}

#[tokio::test]
async fn preview_token_widens_one_directory_up_for_assets_only() {
    // A page in `docs/prototype/` links `../assets/app.css`. The token covers
    // `docs/` (the parent), so the `../` stays inside it, while a file at the
    // workspace root stays out of reach.
    //
    // The parent is only widened far enough for assets: a sibling of the
    // document's directory that is *not* a renderable asset (here `notes.md`)
    // stays unreachable, and the document's own directory keeps its old reach.
    let tmp = TempDir::new().unwrap();
    let proto = tmp.path().join("docs").join("prototype");
    let assets = tmp.path().join("docs").join("assets");
    fs::create_dir_all(&proto).unwrap();
    fs::create_dir_all(&assets).unwrap();
    fs::write(proto.join("index.html"), "<link href=\"../assets/app.css\">").unwrap();
    fs::write(proto.join("table.csv"), "a,b\n1,2\n").unwrap();
    fs::write(assets.join("app.css"), "body{color:red}").unwrap();
    fs::write(tmp.path().join("docs").join("notes.md"), "private notes").unwrap();
    fs::write(tmp.path().join("secret.txt"), "top secret").unwrap();

    let response = preview_token(manager_with(tmp.path()), "docs/prototype/index.html").await;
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

#[tokio::test]
async fn free_browse_requires_an_absolute_existing_directory() {
    let manager = Arc::new(SessionManager::new());

    let relative = list(
        Arc::clone(&manager),
        WorkspaceListQuery {
            pane_id: String::new(),
            path: "relative/dir".into(),
            root: None,
            free: true,
        },
    )
    .await;
    assert_eq!(relative.status(), StatusCode::BAD_REQUEST);
    assert_eq!(response_json(relative).await["error"]["code"], "path_not_absolute");

    // An absolute path on every platform: `/foo` is not absolute on Windows.
    let missing_path =
        std::env::temp_dir().join(format!("dinotty-free-browse-missing-{}", uuid::Uuid::new_v4()));
    let missing = list(
        manager,
        WorkspaceListQuery {
            pane_id: String::new(),
            path: missing_path.to_string_lossy().into_owned(),
            root: None,
            free: true,
        },
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    assert_eq!(response_json(missing).await["error"]["code"], "path_not_found");
}

#[tokio::test]
async fn listing_missing_and_non_directory_paths_fail_cleanly() {
    let tmp = TempDir::new().unwrap();
    fs::write(tmp.path().join("file.txt"), "x").unwrap();
    let manager = manager_with(tmp.path());

    let missing = list(
        Arc::clone(&manager),
        WorkspaceListQuery { pane_id: "p1".into(), path: "nope".into(), root: None, free: false },
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    assert_eq!(response_json(missing).await["error"]["code"], "path_not_found");

    let file = list(
        manager,
        WorkspaceListQuery {
            pane_id: "p1".into(),
            path: "file.txt".into(),
            root: None,
            free: false,
        },
    )
    .await;
    assert_eq!(file.status(), StatusCode::BAD_REQUEST);
    assert_eq!(response_json(file).await["error"]["code"], "not_a_directory");
}

#[tokio::test]
async fn listing_the_host_root_skips_the_pane_jail() {
    let tmp = TempDir::new().unwrap();
    fs::write(tmp.path().join("visible.txt"), "x").unwrap();
    let manager = Arc::new(SessionManager::new());

    let response = list(
        manager,
        WorkspaceListQuery {
            pane_id: String::new(),
            path: tmp.path().to_string_lossy().into_owned(),
            root: Some("/".into()),
            free: false,
        },
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK);
    let json = response_json(response).await;
    assert_eq!(json["cwd"], "/");
    assert!(json["entries"].as_array().unwrap().iter().any(|e| e["name"] == "visible.txt"));
}

#[tokio::test]
async fn search_rejects_absolute_paths_and_missing_targets() {
    let tmp = TempDir::new().unwrap();
    fs::write(tmp.path().join("file.txt"), "needle").unwrap();
    let manager = manager_with(tmp.path());

    let absolute =
        search(Arc::clone(&manager), search_body(&tmp.path().to_string_lossy(), "needle")).await;
    assert_eq!(absolute.status(), StatusCode::BAD_REQUEST);
    assert_eq!(response_json(absolute).await["error"]["code"], "path_not_relative");

    let missing = search(Arc::clone(&manager), search_body("nope", "needle")).await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    assert_eq!(response_json(missing).await["error"]["code"], "path_not_found");

    let file = search(manager, search_body("file.txt", "needle")).await;
    assert_eq!(file.status(), StatusCode::BAD_REQUEST);
    assert_eq!(response_json(file).await["error"]["code"], "not_a_directory");
}

#[tokio::test]
async fn search_finds_matches_and_reports_truncation() {
    let tmp = TempDir::new().unwrap();
    fs::write(tmp.path().join("a.txt"), "needle\nneedle\nneedle\n").unwrap();
    let manager = manager_with(tmp.path());

    let all = search(Arc::clone(&manager), search_body("", "needle")).await;
    assert_eq!(all.status(), StatusCode::OK);
    let json = response_json(all).await;
    assert!(json["matches"].as_array().unwrap().len() >= 3);
    assert_eq!(json["truncated"], false);

    let mut limited = search_body("", "needle");
    limited.max_results = Some(1);
    let capped = search(manager, limited).await;
    assert_eq!(capped.status(), StatusCode::OK);
    let json = response_json(capped).await;
    assert_eq!(json["matches"].as_array().unwrap().len(), 1);
    assert_eq!(json["truncated"], true);
}

#[tokio::test]
async fn search_with_an_empty_query_returns_no_matches() {
    let tmp = TempDir::new().unwrap();
    fs::write(tmp.path().join("a.txt"), "needle").unwrap();
    let response = search(manager_with(tmp.path()), search_body("", "   ")).await;

    assert_eq!(response.status(), StatusCode::OK);
    let json = response_json(response).await;
    assert_eq!(json["matches"].as_array().unwrap().len(), 0);
    assert_eq!(json["truncated"], false);
}

#[tokio::test]
async fn search_with_an_invalid_regex_is_400() {
    let tmp = TempDir::new().unwrap();
    fs::write(tmp.path().join("a.txt"), "needle").unwrap();
    let mut body = search_body("", "(");
    body.regex = Some(true);
    let response = search(manager_with(tmp.path()), body).await;

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(response_json(response).await["error"]["code"], "search_failed");
}

#[tokio::test]
async fn search_rejects_ssh_sessions() {
    let manager = Arc::new(SessionManager::new());
    manager.insert_session("p1", crate::session::test_support::stub_ssh_session());

    let response = search(manager, search_body("", "needle")).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(response_json(response).await["error"]["code"], "unsupported_for_ssh");
}
