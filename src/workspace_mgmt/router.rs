//! Shared workspace-management route table.
//!
//! Both composition roots mount these routes with
//! `.merge(workspace_mgmt::router())`. The builder is generic over the host
//! state type; each host satisfies the `FromRef` bounds with its own `AppState`.

use axum::{
    extract::FromRef,
    routing::{delete, get, put},
    Router,
};

use crate::context::{SessionCtx, WorkspacesCtx, WorkspacesSettingsCtx};

use super::{
    activate_workspace, create_workspace, deactivate_workspace, delete_workspace, list_dirs,
    list_workspaces, reorder_workspaces, update_workspace, WorkspacesState,
};

/// Workspace CRUD and directory browsing routes, shared by every host.
pub fn router<S>() -> Router<S>
where
    S: Clone + Send + Sync + 'static,
    WorkspacesState: FromRef<S>,
    WorkspacesCtx: FromRef<S>,
    WorkspacesSettingsCtx: FromRef<S>,
    SessionCtx: FromRef<S>,
{
    Router::new()
        .route("/api/workspaces", get(list_workspaces).post(create_workspace))
        .route("/api/workspaces/reorder", put(reorder_workspaces))
        .route("/api/workspaces/:id", put(update_workspace).delete(delete_workspace))
        .route("/api/workspaces/:id/activate", put(activate_workspace))
        .route("/api/workspaces/active", delete(deactivate_workspace))
        .route("/api/list-dirs", get(list_dirs))
}
