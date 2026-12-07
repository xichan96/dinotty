//! Named dependency sets for handlers (A1).
//!
//! `AppState` stays the composition root — one struct that owns every handle —
//! but handlers no longer take tuples of it. A `State<(A, B)>` signature says
//! nothing about why those two are together, and adding a field to `AppState`
//! that a tuple happens to include silently widens every handler using it.
//!
//! Each type here is what a domain actually needs, named for the domain. The
//! hosts implement `FromRef<AppState>` for them and nothing else; the tuple
//! implementations are gone.

use std::sync::Arc;

use crate::file_watcher::FileWatcherState;
use crate::notification::NotificationBroadcast;
use crate::plugin::PluginManagerState;
use crate::plugin::SubscriptionRegistry;
use crate::session::SessionManager;
use crate::settings::SettingsState;
use crate::workspace_mgmt::WorkspacesState;

/// A session plus the settings that qualify it (default shell, limits).
#[derive(Clone)]
pub struct SessionCtx {
    pub manager: Arc<SessionManager>,
    pub settings: SettingsState,
}

/// The workspace roster plus the sessions whose cwds and tabs it describes.
#[derive(Clone)]
pub struct WorkspacesCtx {
    pub workspaces: WorkspacesState,
    pub manager: Arc<SessionManager>,
}

/// The roster plus everything a workspace mutation needs to persist it.
#[derive(Clone)]
pub struct WorkspacesSettingsCtx {
    pub workspaces: WorkspacesState,
    pub settings: SettingsState,
    pub manager: Arc<SessionManager>,
}

/// The plugin manager and the event subscriptions plugins register.
#[derive(Clone)]
pub struct PluginCtx {
    pub plugins: PluginManagerState,
    pub subscriptions: SubscriptionRegistry,
}

/// Uninstalling a plugin has to read settings and the subscription registry
/// together: the guard refuses to remove a plugin that a login method needs.
#[derive(Clone)]
pub struct PluginSettingsCtx {
    pub plugins: PluginManagerState,
    pub settings: SettingsState,
    pub subscriptions: SubscriptionRegistry,
}

/// Managed plugin processes act on sessions.
#[derive(Clone)]
pub struct PluginSessionCtx {
    pub plugins: PluginManagerState,
    pub manager: Arc<SessionManager>,
}

/// Applying a template creates sessions in tabs that belong to workspaces.
#[derive(Clone)]
pub struct TemplateApplyCtx {
    pub plugins: PluginManagerState,
    pub manager: Arc<SessionManager>,
    pub workspaces: WorkspacesState,
}

/// What the sync socket needs to describe and validate a tab operation.
#[derive(Clone)]
pub struct SyncCtx {
    pub manager: Arc<SessionManager>,
    pub workspaces: WorkspacesState,
    pub settings: SettingsState,
}

/// The notification pipeline and the sessions it points at.
#[derive(Clone)]
pub struct NotificationCtx {
    pub notifier: Arc<NotificationBroadcast>,
    pub manager: Arc<SessionManager>,
}

/// The file watcher and the sessions whose directories it follows.
#[derive(Clone)]
pub struct FileWatchCtx {
    pub manager: Arc<SessionManager>,
    pub watcher: Arc<FileWatcherState>,
}

impl axum::extract::FromRef<SessionCtx> for Arc<SessionManager> {
    fn from_ref(ctx: &SessionCtx) -> Self {
        ctx.manager.clone()
    }
}

impl axum::extract::FromRef<SessionCtx> for SettingsState {
    fn from_ref(ctx: &SessionCtx) -> Self {
        ctx.settings.clone()
    }
}
