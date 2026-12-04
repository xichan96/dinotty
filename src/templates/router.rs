//! Shared layout-template route table.
//!
//! Both composition roots mount these routes with
//! `.merge(templates::router())`. The builder is generic over the host state
//! type; each host satisfies the `FromRef` bounds with its own `AppState`.

use std::sync::Arc;

use axum::{
    extract::FromRef,
    routing::{get, post},
    Router,
};

use crate::platform::shell_probe::ShellProbeService;
use crate::plugin::PluginManagerState;
use crate::session::SessionManager;
use crate::settings::SettingsState;
use crate::workspace_mgmt::WorkspacesState;

use super::{
    apply_template, create_template, delete_template, get_template, list_templates, update_template,
};

/// Layout-template CRUD and apply routes, shared by every host.
pub fn router<S>() -> Router<S>
where
    S: Clone + Send + Sync + 'static,
    Arc<SessionManager>: FromRef<S>,
    SettingsState: FromRef<S>,
    Arc<ShellProbeService>: FromRef<S>,
    (PluginManagerState, Arc<SessionManager>, WorkspacesState): FromRef<S>,
{
    Router::new()
        .route("/api/templates", get(list_templates).post(create_template))
        .route("/api/templates/apply", post(apply_template))
        .route("/api/templates/:id", get(get_template).put(update_template).delete(delete_template))
}
