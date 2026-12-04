//! Shared tab/pane route table.
//!
//! Both composition roots — the standalone server (`src/main.rs`) and the
//! Tauri embedded server (`src-tauri/src/embedded_server/router.rs`) — mount
//! these routes with `.merge(tabs::router())`. Handler wiring lives here so
//! the two hosts cannot drift.
//!
//! The builder is generic over the host state type. Each host satisfies the
//! `FromRef` bounds with its own `AppState`; the state types are *not* merged.

use std::sync::Arc;

use axum::{
    extract::FromRef,
    routing::{delete, get, post, put},
    Router,
};

use crate::platform::shell_probe::ShellProbeService;
use crate::session::SessionManager;
use crate::settings::SettingsState;
use crate::workspace_mgmt::WorkspacesState;

use super::{
    activate_pane, close_pane, close_tab, create_files_pane, create_plugin_pane, create_plugin_tab,
    create_ssh_quick_tab, create_ssh_tab, create_tab, create_web_pane, extract_pane, list_tabs,
    move_pane, rename_tab, set_tab_workspace, split_pane, update_layout,
};

/// Tab and pane management routes, shared by every host.
pub fn router<S>() -> Router<S>
where
    S: Clone + Send + Sync + 'static,
    Arc<SessionManager>: FromRef<S>,
    SettingsState: FromRef<S>,
    Arc<ShellProbeService>: FromRef<S>,
    WorkspacesState: FromRef<S>,
    (Arc<SessionManager>, SettingsState): FromRef<S>,
    (WorkspacesState, Arc<SessionManager>): FromRef<S>,
{
    Router::new()
        .route("/api/tabs", get(list_tabs).post(create_tab))
        // SSH tab routes (must be before :tab_id routes)
        .route("/api/tabs/ssh/quick", post(create_ssh_quick_tab))
        .route("/api/tabs/ssh", post(create_ssh_tab))
        .route("/api/tabs/:tab_id", delete(close_tab))
        .route("/api/tabs/:tab_id/rename", post(rename_tab))
        .route("/api/tabs/:tab_id/workspace", put(set_tab_workspace))
        .route("/api/tabs/:tab_id/pane", post(split_pane))
        .route("/api/tabs/:tab_id/pane/plugin", post(create_plugin_pane))
        .route("/api/tabs/:tab_id/pane/files", post(create_files_pane))
        .route("/api/tabs/:tab_id/pane/web", post(create_web_pane))
        .route("/api/tabs/:tab_id/pane/move", post(move_pane))
        .route("/api/tabs/extract", post(extract_pane))
        .route("/api/tabs/plugin", post(create_plugin_tab))
        .route("/api/tabs/:tab_id/pane/:pane_id", delete(close_pane))
        .route("/api/tabs/:tab_id/pane/:pane_id/activate", put(activate_pane))
        .route("/api/tabs/:tab_id/layout", put(update_layout))
}
