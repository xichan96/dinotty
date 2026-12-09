use std::sync::Arc;

use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};

use crate::session::SessionManager;

use super::remote;
use super::types::{
    CreateEntryBody, CreateEntryQuery, MoveBody, OkRelResponse, PanePathQuery, PutFileBody,
    RelResponse, RenameBody,
};
use super::util::{
    get_root, normalize_join, parent_dir_must_be_in_workspace, path_must_be_under, rel_from_root,
    ssh_session, try_res, ws_err, MAX_DOWNLOAD,
};

#[allow(clippy::unused_async)]
pub async fn workspace_create_entry(
    State(manager): State<Arc<SessionManager>>,
    Query(q): Query<CreateEntryQuery>,
    Json(body): Json<CreateEntryBody>,
) -> Response {
    if let Some(session) = ssh_session(&manager, &q.pane_id) {
        return remote::remote_create_entry(
            session,
            q.parent.clone(),
            body.kind.clone(),
            body.name.clone(),
            q.cwd.clone(),
        )
        .await;
    }
    let name = try_res!(super::util::validate_entry_name(&body.name));
    let kind = body.kind.to_lowercase();
    if kind != "file" && kind != "dir" {
        return ws_err(StatusCode::BAD_REQUEST, "invalid_kind", "invalid kind");
    }
    let root = try_res!(get_root(&manager, &q.pane_id));
    let parent_dir = try_res!(normalize_join(&root, &q.parent));
    if !parent_dir.is_dir() {
        return ws_err(StatusCode::BAD_REQUEST, "not_a_directory", "parent not a directory");
    }
    try_res!(path_must_be_under(&root, &parent_dir));
    let dest = parent_dir.join(name);
    if dest.exists() {
        return ws_err(StatusCode::CONFLICT, "already_exists", "already exists");
    }
    if kind == "dir" {
        if let Err(e) = std::fs::create_dir(&dest) {
            return ws_err(StatusCode::INTERNAL_SERVER_ERROR, "create_failed", e.to_string());
        }
    } else if let Err(e) = std::fs::OpenOptions::new().create_new(true).write(true).open(&dest) {
        return ws_err(StatusCode::INTERNAL_SERVER_ERROR, "create_failed", e.to_string());
    }
    let Some(rel) = rel_from_root(&root, &dest) else {
        return ws_err(StatusCode::BAD_REQUEST, "invalid_path", "bad path");
    };
    Json(RelResponse { rel }).into_response()
}

#[allow(clippy::unused_async)]
pub async fn workspace_put_file(
    State(manager): State<Arc<SessionManager>>,
    Query(q): Query<PanePathQuery>,
    Json(body): Json<PutFileBody>,
) -> Response {
    if let Some(session) = ssh_session(&manager, &q.pane_id) {
        return remote::remote_put_file(session, q.clone(), body.content.clone()).await;
    }
    if body.content.len() as u64 > MAX_DOWNLOAD {
        return ws_err(StatusCode::BAD_REQUEST, "content_too_large", "content too large");
    }
    let root = try_res!(get_root(&manager, &q.pane_id));
    let target = try_res!(normalize_join(&root, &q.path));
    if target.exists() && target.is_dir() {
        return ws_err(StatusCode::BAD_REQUEST, "is_directory", "is directory");
    }
    try_res!(parent_dir_must_be_in_workspace(&root, &target));
    if let Err(e) = std::fs::write(&target, body.content.as_bytes()) {
        return ws_err(StatusCode::INTERNAL_SERVER_ERROR, "write_failed", e.to_string());
    }
    Json(crate::api::types::OkResponse { ok: true }).into_response()
}

#[allow(clippy::unused_async)]
pub async fn workspace_delete(
    State(manager): State<Arc<SessionManager>>,
    Query(q): Query<PanePathQuery>,
) -> Response {
    if let Some(session) = ssh_session(&manager, &q.pane_id) {
        return remote::remote_delete(session, q.clone()).await;
    }
    let root = try_res!(get_root(&manager, &q.pane_id));
    let target = try_res!(normalize_join(&root, &q.path));
    if !target.exists() {
        return ws_err(StatusCode::NOT_FOUND, "path_not_found", "not found");
    }
    try_res!(path_must_be_under(&root, &target));
    let Ok(root_canon) = root.canonicalize() else {
        return ws_err(StatusCode::NOT_FOUND, "cwd_unavailable", "cwd");
    };
    let Ok(cand_canon) = target.canonicalize() else {
        return ws_err(StatusCode::NOT_FOUND, "path_not_found", "not found");
    };
    if cand_canon == root_canon {
        return ws_err(
            StatusCode::BAD_REQUEST,
            "cannot_delete_root",
            "cannot delete workspace root",
        );
    }
    if target.is_file() {
        if let Err(e) = std::fs::remove_file(&target) {
            return ws_err(StatusCode::INTERNAL_SERVER_ERROR, "delete_failed", e.to_string());
        }
    } else if target.is_dir() {
        if let Err(e) = std::fs::remove_dir_all(&target) {
            return ws_err(StatusCode::INTERNAL_SERVER_ERROR, "delete_failed", e.to_string());
        }
    } else {
        return ws_err(
            StatusCode::BAD_REQUEST,
            "not_a_file_or_directory",
            "not a file or directory",
        );
    }
    Json(crate::api::types::OkResponse { ok: true }).into_response()
}

#[allow(clippy::unused_async)]
pub async fn workspace_rename(
    State(manager): State<Arc<SessionManager>>,
    Query(q): Query<PanePathQuery>,
    Json(body): Json<RenameBody>,
) -> Response {
    if let Some(session) = ssh_session(&manager, &q.pane_id) {
        return remote::remote_rename(session, q.clone(), body.new_name.clone()).await;
    }
    let root = try_res!(get_root(&manager, &q.pane_id));
    let target = try_res!(normalize_join(&root, &q.path));
    if !target.exists() {
        return ws_err(StatusCode::NOT_FOUND, "path_not_found", "not found");
    }
    try_res!(path_must_be_under(&root, &target));
    let new_name = match super::util::validate_entry_name(&body.new_name) {
        Ok(n) => n.to_owned(),
        Err(e) => return e,
    };
    let parent = match target.parent() {
        Some(p) => p.to_path_buf(),
        None => return ws_err(StatusCode::BAD_REQUEST, "invalid_path", "invalid path"),
    };
    let dest = parent.join(&new_name);
    if dest.exists() {
        return ws_err(StatusCode::CONFLICT, "already_exists", "already exists");
    }
    if let Err(e) = std::fs::rename(&target, &dest) {
        return ws_err(StatusCode::INTERNAL_SERVER_ERROR, "rename_failed", e.to_string());
    }
    let rel = rel_from_root(&root, &dest).unwrap_or_default();
    Json(OkRelResponse { ok: true, rel }).into_response()
}

#[allow(clippy::unused_async)]
pub async fn workspace_move(
    State(manager): State<Arc<SessionManager>>,
    Query(q): Query<PanePathQuery>,
    Json(body): Json<MoveBody>,
) -> Response {
    if let Some(session) = ssh_session(&manager, &q.pane_id) {
        return remote::remote_move(session, q.clone(), body.dest.clone()).await;
    }
    let root = try_res!(get_root(&manager, &q.pane_id));
    let source = try_res!(normalize_join(&root, &q.path));
    if !source.exists() {
        return ws_err(StatusCode::NOT_FOUND, "path_not_found", "source not found");
    }
    try_res!(path_must_be_under(&root, &source));
    let dest_dir = try_res!(normalize_join(&root, &body.dest));
    if !dest_dir.is_dir() {
        return ws_err(StatusCode::BAD_REQUEST, "not_a_directory", "dest is not a directory");
    }
    try_res!(path_must_be_under(&root, &dest_dir));
    let file_name = match source.file_name() {
        Some(n) => n.to_owned(),
        None => return ws_err(StatusCode::BAD_REQUEST, "invalid_path", "invalid source path"),
    };
    let dest = dest_dir.join(&file_name);
    if dest.exists() {
        return ws_err(StatusCode::CONFLICT, "already_exists", "already exists in destination");
    }
    if source.is_dir() {
        let dest_canon = dest_dir.canonicalize().unwrap_or_else(|_| dest_dir.clone());
        let source_canon = source.canonicalize().unwrap_or_else(|_| source.clone());
        if dest_canon.starts_with(&source_canon) {
            return ws_err(
                StatusCode::BAD_REQUEST,
                "cannot_move_into_itself",
                "cannot move into itself",
            );
        }
    }
    if let Err(e) = std::fs::rename(&source, &dest) {
        return ws_err(StatusCode::INTERNAL_SERVER_ERROR, "move_failed", e.to_string());
    }
    let rel = rel_from_root(&root, &dest).unwrap_or_default();
    Json(OkRelResponse { ok: true, rel }).into_response()
}
