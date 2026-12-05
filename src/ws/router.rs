//! Shared realtime WebSocket route table.
//!
//! Both composition roots — the standalone server (`src/main.rs`) and the
//! Tauri embedded server (`src-tauri/src/embedded_server/router.rs`) — mount
//! these routes with `.merge(ws::router())`. Handler wiring lives here so the
//! two hosts cannot drift.
//!
//! The builder is generic over the host state type. Each host satisfies the
//! `FromRef` bounds with its own `AppState`; the state types are *not* merged.

use std::sync::Arc;

use axum::{extract::FromRef, routing::get, Router};

use crate::file_watcher::FileWatcherState;
use crate::history::HistoryState;
use crate::mission_control::MissionControlState;
use crate::monitor::MonitorState;
use crate::notification::NotificationBroadcast;
use crate::platform::shell_probe::ShellProbeService;
use crate::plugin;
use crate::session::SessionManager;
use crate::settings::SettingsState;
use crate::workspace_mgmt::WorkspacesState;

use super::{sync_handler, ws_handler};

/// Terminal, sync, and file-watch WebSocket endpoints, shared by every host.
pub fn router<S>() -> Router<S>
where
    S: Clone + Send + Sync + 'static,
    Arc<SessionManager>: FromRef<S>,
    HistoryState: FromRef<S>,
    SettingsState: FromRef<S>,
    Arc<ShellProbeService>: FromRef<S>,
    (Arc<SessionManager>, WorkspacesState, SettingsState): FromRef<S>,
    Arc<NotificationBroadcast>: FromRef<S>,
    MonitorState: FromRef<S>,
    MissionControlState: FromRef<S>,
    (Arc<SessionManager>, Arc<FileWatcherState>): FromRef<S>,
    Arc<FileWatcherState>: FromRef<S>,
{
    Router::new()
        .route("/ws", get(ws_handler))
        .route("/ws/sync", get(sync_handler))
        .route("/ws/watch", get(crate::file_watcher::watch_handler))
        .route("/ws/plugins/:id/workspace/watch", get(plugin::plugin_workspace_watch))
}
