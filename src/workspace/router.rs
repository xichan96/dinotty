//! Shared workspace route table.
//!
//! Both composition roots mount these routes with
//! `.merge(workspace::router())`. The builder is generic over the host state
//! type; each host satisfies the `FromRef` bounds with its own `AppState`.

use std::sync::Arc;

use axum::{
    extract::{DefaultBodyLimit, FromRef},
    routing::{delete, get, post, put},
    Router,
};

use crate::session::SessionManager;
use crate::settings::SettingsState;

use super::{
    uploads_adopt, uploads_clear, uploads_default_dir, uploads_status, workspace_create_entry,
    workspace_cwd, workspace_delete, workspace_git_changes, workspace_git_diff,
    workspace_git_file_diff, workspace_git_revert_lines, workspace_git_stage_lines,
    workspace_git_status, workspace_list, workspace_meta, workspace_move, workspace_preview_token,
    workspace_put_file, workspace_raw, workspace_rename, workspace_resolve, workspace_resolve_abs,
    workspace_reveal, workspace_search, workspace_syntax_check, workspace_upload,
    workspace_uploads,
};

/// Workspace file, upload, git and search routes, shared by every host.
pub fn router<S>() -> Router<S>
where
    S: Clone + Send + Sync + 'static,
    Arc<SessionManager>: FromRef<S>,
    (Arc<SessionManager>, SettingsState): FromRef<S>,
{
    Router::new()
        .route("/api/workspace/resolve", get(workspace_resolve))
        .route("/api/workspace/resolve_abs", get(workspace_resolve_abs))
        .route("/api/workspace/list", get(workspace_list))
        .route("/api/workspace/meta", get(workspace_meta))
        .route("/api/workspace/raw", get(workspace_raw))
        // Token for the sandboxed HTML preview's own asset loads; the companion
        // reader is `/preview-ws/:token/*path`, mounted below the auth layer
        // because a sandboxed frame cannot carry the cookie.
        .route("/api/workspace/preview-token", post(workspace_preview_token))
        .merge(
            Router::new()
                .route("/api/workspace/upload", post(workspace_upload))
                .layer(DefaultBodyLimit::max(512 * 1024 * 1024)),
        )
        .merge(
            Router::new()
                .route("/api/uploads", post(workspace_uploads).get(uploads_status))
                .layer(DefaultBodyLimit::max(2 * 1024 * 1024 * 1024)),
        )
        .route("/api/uploads/clear", post(uploads_clear))
        .route("/api/uploads/adopt", post(uploads_adopt))
        .route("/api/uploads/default-dir", get(uploads_default_dir))
        .route("/api/workspace/create", post(workspace_create_entry))
        .route("/api/workspace/file", put(workspace_put_file))
        .route("/api/workspace/delete", delete(workspace_delete))
        .route("/api/workspace/rename", post(workspace_rename))
        .route("/api/workspace/move", post(workspace_move))
        .route("/api/workspace/git-status", get(workspace_git_status))
        .route("/api/workspace/git-diff", get(workspace_git_diff))
        .route("/api/workspace/git-changes", get(workspace_git_changes))
        .route("/api/workspace/git-file-diff", get(workspace_git_file_diff))
        .route("/api/workspace/reveal", get(workspace_reveal))
        .route("/api/workspace/cwd", get(workspace_cwd))
        .route("/api/workspace/git-stage-lines", post(workspace_git_stage_lines))
        .route("/api/workspace/git-revert-lines", post(workspace_git_revert_lines))
        .route("/api/workspace/syntax-check", post(workspace_syntax_check))
        .route("/api/workspace/search", post(workspace_search))
}
