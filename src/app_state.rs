use std::sync::Arc;

use axum::extract::FromRef;
use dinotty_server::{
    agent, api::clipboard, audit, auth, events, mcp, mission_control, plugin, token, update_check,
    workspace_mgmt,
};

use crate::auth::session::SessionStore;
use crate::auth::verification_code::CodeStore;
use crate::history::HistoryState;
use crate::monitor::MonitorState;
use crate::notification::NotificationBroadcast;
use crate::plugin::PluginManagerState;
use crate::session::SessionManager;
use crate::settings::SettingsState;
use crate::GitInfo;
use dinotty_server::file_watcher::FileWatcherState;

#[derive(Clone)]
pub struct AppState {
    pub manager: Arc<SessionManager>,
    pub settings: SettingsState,
    pub shell_probe: Arc<dinotty_server::platform::shell_probe::ShellProbeService>,
    pub file_watcher: Arc<FileWatcherState>,
    pub monitor: MonitorState,
    pub notifier: Arc<NotificationBroadcast>,
    pub history: HistoryState,
    pub auth_token: Arc<tokio::sync::RwLock<String>>,
    pub port: u16,
    /// The server is bound to a loopback address, so genuinely local requests
    /// bypass token auth. False for any network-reachable bind.
    pub local_access: bool,
    pub plugins: PluginManagerState,
    pub git_info: GitInfo,
    pub tokens: token::TokenState,
    pub audit: audit::AuditState,
    pub agent: agent::AgentState,
    pub webhooks: events::WebhookState,
    pub mcp: mcp::transport::McpState,
    pub mcp_sse: Arc<mcp::transport::SseState>,
    pub workspaces: workspace_mgmt::WorkspacesState,
    pub mc: mission_control::MissionControlState,
    pub sessions: Arc<SessionStore>,
    pub code_store: Arc<CodeStore>,
    pub subscriptions: plugin::SubscriptionRegistry,
    pub update_checker: update_check::UpdateCheckState,
}

impl FromRef<AppState> for auth::handlers::AuthHandlerState {
    fn from_ref(state: &AppState) -> Self {
        Self {
            manager: state.manager.clone(),
            settings: state.settings.clone(),
            auth_token: state.auth_token.clone(),
            port: state.port,
            local_access: state.local_access,
            sessions: state.sessions.clone(),
            code_store: state.code_store.clone(),
            audit: state.audit.clone(),
        }
    }
}

impl FromRef<AppState> for token::SessionsAuthState {
    fn from_ref(state: &AppState) -> Self {
        Self {
            global_token: state.auth_token.clone(),
            tokens: state.tokens.clone(),
            sessions: state.sessions.clone(),
            local_access: state.local_access,
        }
    }
}
impl FromRef<AppState> for Arc<SessionManager> {
    fn from_ref(state: &AppState) -> Self {
        state.manager.clone()
    }
}

// Allow extracting (Arc<SessionManager>, SettingsState) for settings handlers
impl FromRef<AppState> for SettingsState {
    fn from_ref(state: &AppState) -> Self {
        state.settings.clone()
    }
}

impl FromRef<AppState> for Arc<dinotty_server::platform::shell_probe::ShellProbeService> {
    fn from_ref(state: &AppState) -> Self {
        state.shell_probe.clone()
    }
}

// Allow extracting (Arc<SessionManager>, Arc<FileWatcherState>) for file watcher handlers
impl FromRef<AppState> for Arc<FileWatcherState> {
    fn from_ref(state: &AppState) -> Self {
        state.file_watcher.clone()
    }
}

impl FromRef<AppState> for MonitorState {
    fn from_ref(state: &AppState) -> Self {
        state.monitor.clone()
    }
}

impl FromRef<AppState> for Arc<NotificationBroadcast> {
    fn from_ref(state: &AppState) -> Self {
        state.notifier.clone()
    }
}

impl FromRef<AppState> for HistoryState {
    fn from_ref(state: &AppState) -> Self {
        state.history.clone()
    }
}

impl FromRef<AppState> for PluginManagerState {
    fn from_ref(state: &AppState) -> Self {
        state.plugins.clone()
    }
}

impl FromRef<AppState> for plugin::SubscriptionRegistry {
    fn from_ref(state: &AppState) -> Self {
        state.subscriptions.clone()
    }
}

impl FromRef<AppState> for token::TokenState {
    fn from_ref(state: &AppState) -> Self {
        state.tokens.clone()
    }
}

impl FromRef<AppState> for audit::AuditState {
    fn from_ref(state: &AppState) -> Self {
        state.audit.clone()
    }
}

impl FromRef<AppState> for agent::AgentState {
    fn from_ref(state: &AppState) -> Self {
        state.agent.clone()
    }
}

impl FromRef<AppState> for mcp::transport::McpState {
    fn from_ref(state: &AppState) -> Self {
        state.mcp.clone()
    }
}

impl FromRef<AppState> for Arc<mcp::transport::SseState> {
    fn from_ref(state: &AppState) -> Self {
        state.mcp_sse.clone()
    }
}

impl FromRef<AppState> for Arc<SessionStore> {
    fn from_ref(state: &AppState) -> Self {
        state.sessions.clone()
    }
}

impl FromRef<AppState> for Arc<tokio::sync::RwLock<String>> {
    fn from_ref(state: &AppState) -> Self {
        state.auth_token.clone()
    }
}

impl FromRef<AppState> for update_check::UpdateCheckState {
    fn from_ref(state: &AppState) -> Self {
        state.update_checker.clone()
    }
}

impl FromRef<AppState> for clipboard::ClipboardState {
    fn from_ref(state: &AppState) -> Self {
        clipboard::ClipboardState::new(state.auth_token.clone(), state.sessions.clone(), state.port)
    }
}

impl FromRef<AppState> for workspace_mgmt::WorkspacesState {
    fn from_ref(state: &AppState) -> Self {
        state.workspaces.clone()
    }
}

impl FromRef<AppState> for mission_control::MissionControlState {
    fn from_ref(state: &AppState) -> Self {
        state.mc.clone()
    }
}

// Named dependency sets (see `context.rs`). Handlers take these instead of
// tuples, so the signature names the domain and a new `AppState` field cannot
// silently reach handlers that happen to list the same pair.
use crate::context::{
    FileWatchCtx, NotificationCtx, PluginCtx, PluginSessionCtx, PluginSettingsCtx, SessionCtx,
    SyncCtx, TemplateApplyCtx, WorkspacesCtx, WorkspacesSettingsCtx,
};

impl FromRef<AppState> for SessionCtx {
    fn from_ref(state: &AppState) -> Self {
        Self { manager: state.manager.clone(), settings: state.settings.clone() }
    }
}

impl FromRef<AppState> for WorkspacesCtx {
    fn from_ref(state: &AppState) -> Self {
        Self { workspaces: state.workspaces.clone(), manager: state.manager.clone() }
    }
}

impl FromRef<AppState> for WorkspacesSettingsCtx {
    fn from_ref(state: &AppState) -> Self {
        Self {
            workspaces: state.workspaces.clone(),
            settings: state.settings.clone(),
            manager: state.manager.clone(),
        }
    }
}

impl FromRef<AppState> for PluginCtx {
    fn from_ref(state: &AppState) -> Self {
        Self { plugins: state.plugins.clone(), subscriptions: state.subscriptions.clone() }
    }
}

impl FromRef<AppState> for PluginSettingsCtx {
    fn from_ref(state: &AppState) -> Self {
        Self {
            plugins: state.plugins.clone(),
            settings: state.settings.clone(),
            subscriptions: state.subscriptions.clone(),
        }
    }
}

impl FromRef<AppState> for PluginSessionCtx {
    fn from_ref(state: &AppState) -> Self {
        Self { plugins: state.plugins.clone(), manager: state.manager.clone() }
    }
}

impl FromRef<AppState> for TemplateApplyCtx {
    fn from_ref(state: &AppState) -> Self {
        Self {
            plugins: state.plugins.clone(),
            manager: state.manager.clone(),
            workspaces: state.workspaces.clone(),
        }
    }
}

impl FromRef<AppState> for SyncCtx {
    fn from_ref(state: &AppState) -> Self {
        Self {
            manager: state.manager.clone(),
            workspaces: state.workspaces.clone(),
            settings: state.settings.clone(),
        }
    }
}

impl FromRef<AppState> for NotificationCtx {
    fn from_ref(state: &AppState) -> Self {
        Self { notifier: state.notifier.clone(), manager: state.manager.clone() }
    }
}

impl FromRef<AppState> for FileWatchCtx {
    fn from_ref(state: &AppState) -> Self {
        Self { manager: state.manager.clone(), watcher: state.file_watcher.clone() }
    }
}
