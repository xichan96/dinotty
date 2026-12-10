use super::super::{
    workspace_create_entry, workspace_delete, workspace_move, workspace_put_file, workspace_rename,
    CreateEntryBody, CreateEntryQuery, MoveBody, PanePathQuery, PutFileBody, RenameBody,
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

fn query(path: &str) -> axum::extract::Query<PanePathQuery> {
    axum::extract::Query(PanePathQuery { pane_id: "p1".into(), path: path.into(), cwd: None })
}

async fn create(
    manager: Arc<SessionManager>,
    parent: &str,
    kind: &str,
    name: &str,
) -> axum::response::Response {
    workspace_create_entry(
        State(manager),
        axum::extract::Query(CreateEntryQuery {
            pane_id: "p1".into(),
            parent: parent.into(),
            cwd: None,
        }),
        axum::Json(CreateEntryBody { kind: kind.into(), name: name.into() }),
    )
    .await
}

async fn put(manager: Arc<SessionManager>, path: &str, content: &str) -> axum::response::Response {
    workspace_put_file(
        State(manager),
        query(path),
        axum::Json(PutFileBody { content: content.into() }),
    )
    .await
}

async fn delete(manager: Arc<SessionManager>, path: &str) -> axum::response::Response {
    workspace_delete(State(manager), query(path)).await
}

async fn rename(manager: Arc<SessionManager>, path: &str, name: &str) -> axum::response::Response {
    workspace_rename(State(manager), query(path), axum::Json(RenameBody { new_name: name.into() }))
        .await
}

async fn move_to(manager: Arc<SessionManager>, path: &str, dest: &str) -> axum::response::Response {
    workspace_move(State(manager), query(path), axum::Json(MoveBody { dest: dest.into() })).await
}

#[tokio::test]
async fn create_makes_files_and_directories() {
    let tmp = TempDir::new().unwrap();
    let manager = manager_with(tmp.path());

    let file = create(Arc::clone(&manager), "", "file", "notes.txt").await;
    assert_eq!(file.status(), StatusCode::OK);
    assert_eq!(response_json(file).await["rel"], "notes.txt");
    assert!(tmp.path().join("notes.txt").is_file());

    let dir = create(Arc::clone(&manager), "", "DIR", "src").await;
    assert_eq!(dir.status(), StatusCode::OK);
    assert_eq!(response_json(dir).await["rel"], "src");
    assert!(tmp.path().join("src").is_dir());

    let nested = create(manager, "src", "file", "lib.rs").await;
    assert_eq!(nested.status(), StatusCode::OK);
    assert!(tmp.path().join("src/lib.rs").is_file());
}

#[tokio::test]
async fn create_rejects_invalid_names_kinds_and_existing_targets() {
    let tmp = TempDir::new().unwrap();
    fs::write(tmp.path().join("taken.txt"), "x").unwrap();
    fs::write(tmp.path().join("plain-file"), "x").unwrap();
    let manager = manager_with(tmp.path());

    let invalid_kind = create(Arc::clone(&manager), "", "symlink", "x").await;
    assert_eq!(invalid_kind.status(), StatusCode::BAD_REQUEST);
    assert_eq!(response_json(invalid_kind).await["error"]["code"], "invalid_kind");

    for name in ["", ".", "..", "a/b", "a\\b"] {
        let response = create(Arc::clone(&manager), "", "file", name).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{name:?}");
        assert_eq!(response_json(response).await["error"]["code"], "invalid_name", "{name:?}");
    }

    let taken = create(Arc::clone(&manager), "", "file", "taken.txt").await;
    assert_eq!(taken.status(), StatusCode::CONFLICT);
    assert_eq!(response_json(taken).await["error"]["code"], "already_exists");

    let not_a_dir = create(Arc::clone(&manager), "plain-file", "file", "x").await;
    assert_eq!(not_a_dir.status(), StatusCode::BAD_REQUEST);
    assert_eq!(response_json(not_a_dir).await["error"]["code"], "not_a_directory");

    let traversal = create(manager, "../escape", "file", "x").await;
    assert_eq!(traversal.status(), StatusCode::BAD_REQUEST);
    assert_eq!(response_json(traversal).await["error"]["code"], "invalid_path");
}

#[tokio::test]
async fn put_writes_and_overwrites_files() {
    let tmp = TempDir::new().unwrap();
    let manager = manager_with(tmp.path());

    let created = put(Arc::clone(&manager), "a.txt", "first").await;
    assert_eq!(created.status(), StatusCode::OK);
    assert_eq!(fs::read_to_string(tmp.path().join("a.txt")).unwrap(), "first");

    let overwritten = put(manager, "a.txt", "second").await;
    assert_eq!(overwritten.status(), StatusCode::OK);
    assert_eq!(fs::read_to_string(tmp.path().join("a.txt")).unwrap(), "second");
}

#[tokio::test]
async fn put_rejects_directories_missing_parents_and_escapes() {
    let tmp = TempDir::new().unwrap();
    fs::create_dir(tmp.path().join("docs")).unwrap();
    let manager = manager_with(tmp.path());

    let directory = put(Arc::clone(&manager), "docs", "x").await;
    assert_eq!(directory.status(), StatusCode::BAD_REQUEST);
    assert_eq!(response_json(directory).await["error"]["code"], "is_directory");

    let missing_parent = put(Arc::clone(&manager), "no/such/file.txt", "x").await;
    assert_eq!(missing_parent.status(), StatusCode::NOT_FOUND);
    assert_eq!(response_json(missing_parent).await["error"]["code"], "path_not_found");

    let traversal = put(manager, "../escape.txt", "x").await;
    assert_eq!(traversal.status(), StatusCode::BAD_REQUEST);
    assert_eq!(response_json(traversal).await["error"]["code"], "invalid_path");
}

#[cfg(unix)]
#[tokio::test]
async fn put_rejects_a_symlinked_parent_that_escapes_the_workspace() {
    use std::os::unix::fs::symlink;
    let tmp = TempDir::new().unwrap();
    let outside = TempDir::new().unwrap();
    symlink(outside.path(), tmp.path().join("linkdir")).unwrap();

    let response = put(manager_with(tmp.path()), "linkdir/file.txt", "x").await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(response_json(response).await["error"]["code"], "outside_workspace");
    assert!(!outside.path().join("file.txt").exists());
}

#[tokio::test]
async fn delete_removes_files_and_directory_trees() {
    let tmp = TempDir::new().unwrap();
    fs::write(tmp.path().join("a.txt"), "x").unwrap();
    fs::create_dir_all(tmp.path().join("tree/nested")).unwrap();
    fs::write(tmp.path().join("tree/nested/b.txt"), "x").unwrap();
    let manager = manager_with(tmp.path());

    let file = delete(Arc::clone(&manager), "a.txt").await;
    assert_eq!(file.status(), StatusCode::OK);
    assert!(!tmp.path().join("a.txt").exists());

    let tree = delete(manager, "tree").await;
    assert_eq!(tree.status(), StatusCode::OK);
    assert!(!tmp.path().join("tree").exists());
}

#[tokio::test]
async fn delete_refuses_the_workspace_root_and_missing_paths() {
    let tmp = TempDir::new().unwrap();
    let manager = manager_with(tmp.path());

    let root = delete(Arc::clone(&manager), "").await;
    assert_eq!(root.status(), StatusCode::BAD_REQUEST);
    assert_eq!(response_json(root).await["error"]["code"], "cannot_delete_root");

    let missing = delete(Arc::clone(&manager), "nope.txt").await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    assert_eq!(response_json(missing).await["error"]["code"], "path_not_found");

    let traversal = delete(manager, "../x").await;
    assert_eq!(traversal.status(), StatusCode::BAD_REQUEST);
    assert_eq!(response_json(traversal).await["error"]["code"], "invalid_path");
}

#[cfg(unix)]
#[tokio::test]
async fn delete_rejects_a_symlink_that_escapes_the_workspace() {
    use std::os::unix::fs::symlink;
    let tmp = TempDir::new().unwrap();
    let outside = TempDir::new().unwrap();
    fs::write(outside.path().join("secret.txt"), "no").unwrap();
    symlink(outside.path().join("secret.txt"), tmp.path().join("link.txt")).unwrap();

    let response = delete(manager_with(tmp.path()), "link.txt").await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(response_json(response).await["error"]["code"], "outside_workspace");
    assert!(outside.path().join("secret.txt").exists());
}

#[tokio::test]
async fn rename_moves_a_file_within_its_directory() {
    let tmp = TempDir::new().unwrap();
    fs::write(tmp.path().join("old.txt"), "x").unwrap();
    let manager = manager_with(tmp.path());

    let response = rename(manager, "old.txt", "new.txt").await;
    assert_eq!(response.status(), StatusCode::OK);
    let json = response_json(response).await;
    assert_eq!(json["ok"], true);
    assert_eq!(json["rel"], "new.txt");
    assert!(!tmp.path().join("old.txt").exists());
    assert!(tmp.path().join("new.txt").exists());
}

#[tokio::test]
async fn rename_rejects_invalid_names_conflicts_and_missing_sources() {
    let tmp = TempDir::new().unwrap();
    fs::write(tmp.path().join("a.txt"), "x").unwrap();
    fs::write(tmp.path().join("taken.txt"), "x").unwrap();
    let manager = manager_with(tmp.path());

    let invalid = rename(Arc::clone(&manager), "a.txt", "bad/name").await;
    assert_eq!(invalid.status(), StatusCode::BAD_REQUEST);
    assert_eq!(response_json(invalid).await["error"]["code"], "invalid_name");

    let conflict = rename(Arc::clone(&manager), "a.txt", "taken.txt").await;
    assert_eq!(conflict.status(), StatusCode::CONFLICT);
    assert_eq!(response_json(conflict).await["error"]["code"], "already_exists");

    let missing = rename(Arc::clone(&manager), "nope.txt", "x.txt").await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    assert_eq!(response_json(missing).await["error"]["code"], "path_not_found");

    let traversal = rename(manager, "../a.txt", "x.txt").await;
    assert_eq!(traversal.status(), StatusCode::BAD_REQUEST);
    assert_eq!(response_json(traversal).await["error"]["code"], "invalid_path");
}

#[tokio::test]
async fn move_relocates_a_file_into_another_directory() {
    let tmp = TempDir::new().unwrap();
    fs::write(tmp.path().join("a.txt"), "x").unwrap();
    fs::create_dir(tmp.path().join("dest")).unwrap();
    let manager = manager_with(tmp.path());

    let response = move_to(manager, "a.txt", "dest").await;
    assert_eq!(response.status(), StatusCode::OK);
    let json = response_json(response).await;
    assert_eq!(json["rel"], "dest/a.txt");
    assert!(tmp.path().join("dest/a.txt").exists());
}

#[tokio::test]
async fn move_rejects_bad_destinations_and_cycles() {
    let tmp = TempDir::new().unwrap();
    fs::write(tmp.path().join("a.txt"), "x").unwrap();
    fs::write(tmp.path().join("dest-file"), "x").unwrap();
    fs::create_dir(tmp.path().join("dir")).unwrap();
    fs::create_dir(tmp.path().join("dir/inner")).unwrap();
    fs::create_dir(tmp.path().join("full")).unwrap();
    fs::write(tmp.path().join("full/a.txt"), "x").unwrap();
    let manager = manager_with(tmp.path());

    let not_a_dir = move_to(Arc::clone(&manager), "a.txt", "dest-file").await;
    assert_eq!(not_a_dir.status(), StatusCode::BAD_REQUEST);
    assert_eq!(response_json(not_a_dir).await["error"]["code"], "not_a_directory");

    let into_itself = move_to(Arc::clone(&manager), "dir", "dir/inner").await;
    assert_eq!(into_itself.status(), StatusCode::BAD_REQUEST);
    assert_eq!(response_json(into_itself).await["error"]["code"], "cannot_move_into_itself");

    let conflict = move_to(Arc::clone(&manager), "a.txt", "full").await;
    assert_eq!(conflict.status(), StatusCode::CONFLICT);
    assert_eq!(response_json(conflict).await["error"]["code"], "already_exists");

    let missing = move_to(Arc::clone(&manager), "nope.txt", "dir").await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    assert_eq!(response_json(missing).await["error"]["code"], "path_not_found");

    let traversal = move_to(manager, "a.txt", "../outside").await;
    assert_eq!(traversal.status(), StatusCode::BAD_REQUEST);
    assert_eq!(response_json(traversal).await["error"]["code"], "invalid_path");
}
