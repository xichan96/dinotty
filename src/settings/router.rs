//! Shared settings route table: locales, themes, the log and its reports from
//! frontends, and background upload.
//!
//! `/api/settings` itself stays host-local because the PUT handler differs
//! (`put_settings_with_session_ttl` vs `put_settings`); see
//! `HANDLER_OVERRIDES` in `tests/router_parity.rs`.
//!
//! The builder is generic over the host state type; each host satisfies the
//! `FromRef` bound with its own `AppState`.

use std::sync::Arc;

use axum::{
    extract::FromRef,
    routing::{delete, get, post},
    Router,
};

use crate::session::SessionManager;

use super::{
    delete_locale, delete_theme, fetch_locale, get_background, get_locale_registry, get_locales,
    get_log, get_remote_servers, get_theme_registry, get_themes, install_registry_theme,
    post_client_log, post_locale, post_theme, probe_remote_server, put_remote_servers,
    upload_background, SettingsState,
};

/// Locales, themes, log and background routes, shared by every host.
pub fn router<S>() -> Router<S>
where
    S: Clone + Send + Sync + 'static,
    (Arc<SessionManager>, SettingsState): FromRef<S>,
    SettingsState: FromRef<S>,
{
    Router::new()
        .route("/api/settings/background", post(upload_background).get(get_background))
        .route("/api/log", get(get_log))
        .route("/api/log/client", post(post_client_log))
        .route("/api/locales", get(get_locales).post(post_locale))
        // Static segments outrank `/api/locales/:tag` below, so
        // `GET /api/locales/registry` is the listing and never a pack that
        // happens to be named "registry".
        .route("/api/locales/registry", get(get_locale_registry))
        .route("/api/locales/fetch", post(fetch_locale))
        .route("/api/locales/:tag", delete(delete_locale))
        .route("/api/themes", get(get_themes).post(post_theme))
        .route("/api/themes/registry", get(get_theme_registry))
        .route("/api/themes/install/:id", post(install_registry_theme))
        .route("/api/themes/:id", delete(delete_theme))
        .route("/api/remote-servers", get(get_remote_servers).put(put_remote_servers))
        .route("/api/remote-servers/probe", post(probe_remote_server))
}
