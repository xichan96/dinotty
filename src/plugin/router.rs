//! Shared plugin route table.
//!
//! Both composition roots mount these routes with `.merge(plugin::router())`.
//! The builder is generic over the host state type; each host satisfies the
//! `FromRef` bounds with its own `AppState`.
//!
//! The install/update routes carry a 64 MiB body limit and are grouped in a
//! nested router so the limit stays attached to exactly those routes.

use std::sync::Arc;

use axum::{
    extract::{DefaultBodyLimit, FromRef},
    routing::{delete, get, post, put},
    Router,
};

use crate::session::SessionManager;
use crate::settings::SettingsState;

use super::{
    delete_plugin, dev_link_plugin, get_market_readme, get_market_registry, has_subscriber,
    install_from_dir, install_from_git, install_plugin, list_plugins, plugin_asset,
    plugin_crypto_hash, plugin_crypto_hmac, plugin_detail, plugin_exec, plugin_process_list,
    plugin_process_start, plugin_process_stop, plugin_process_stop_all, plugin_spawn_ws,
    plugin_storage_delete, plugin_storage_get, plugin_storage_list, plugin_storage_set,
    plugin_workspace_delete, plugin_workspace_mkdir, plugin_workspace_move,
    plugin_workspace_put_file, plugin_workspace_read_dir, plugin_workspace_read_file,
    plugin_workspace_rename, plugin_workspace_stat, subscribe, unsubscribe, update_plugin,
    PluginManagerState, SubscriptionRegistry,
};

/// Plugin management, storage, crypto, events and workspace routes.
pub fn router<S>() -> Router<S>
where
    S: Clone + Send + Sync + 'static,
    PluginManagerState: FromRef<S>,
    SubscriptionRegistry: FromRef<S>,
    SettingsState: FromRef<S>,
    (PluginManagerState, SubscriptionRegistry): FromRef<S>,
    (PluginManagerState, SettingsState, SubscriptionRegistry): FromRef<S>,
    (PluginManagerState, Arc<SessionManager>): FromRef<S>,
{
    Router::new()
        .route("/api/plugins", get(list_plugins))
        .route("/api/plugins/market", get(get_market_registry))
        .route("/api/plugins/market/:id/readme", get(get_market_readme))
        .route("/api/plugins/dev-link", post(dev_link_plugin))
        .route("/api/plugins/install-dir", post(install_from_dir))
        .merge(
            Router::new()
                .route("/api/plugins/install", post(install_plugin))
                .route("/api/plugins/install-git", post(install_from_git))
                .route("/api/plugins/:id/update", post(update_plugin))
                .layer(DefaultBodyLimit::max(64 * 1024 * 1024)),
        )
        .route("/api/plugins/:id", get(plugin_detail).delete(delete_plugin))
        .route("/api/plugins/:id/exec", post(plugin_exec))
        .route("/api/plugins/:id/spawn", get(plugin_spawn_ws))
        .route("/api/plugins/:id/process/start", post(plugin_process_start))
        .route("/api/plugins/:id/process", get(plugin_process_list).delete(plugin_process_stop_all))
        .route("/api/plugins/:id/process/:pid", delete(plugin_process_stop))
        .route("/api/plugins/:id/storage", get(plugin_storage_list))
        .route(
            "/api/plugins/:id/storage/:key",
            get(plugin_storage_get).put(plugin_storage_set).delete(plugin_storage_delete),
        )
        .route("/api/plugins/:id/crypto/hash", post(plugin_crypto_hash))
        .route("/api/plugins/:id/crypto/hmac", post(plugin_crypto_hmac))
        .route("/api/plugins/:id/events/subscribe", post(subscribe))
        .route("/api/plugins/:id/events/unsubscribe", post(unsubscribe))
        .route("/api/plugins/events/has-subscriber", get(has_subscriber))
        .route("/api/plugins/:id/workspace/readDir", get(plugin_workspace_read_dir))
        .route("/api/plugins/:id/workspace/readFile", get(plugin_workspace_read_file))
        .route("/api/plugins/:id/workspace/file", put(plugin_workspace_put_file))
        .route("/api/plugins/:id/workspace/stat", get(plugin_workspace_stat))
        .route("/api/plugins/:id/workspace/mkdir", post(plugin_workspace_mkdir))
        .route("/api/plugins/:id/workspace/delete", delete(plugin_workspace_delete))
        .route("/api/plugins/:id/workspace/rename", post(plugin_workspace_rename))
        .route("/api/plugins/:id/workspace/move", post(plugin_workspace_move))
        .route("/api/plugins/:id/*path", get(plugin_asset))
}
