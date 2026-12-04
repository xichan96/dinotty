//! Shared proxy, preview and relay route table.
//!
//! Both composition roots mount these routes with `.merge(proxy::router())`.
//! Keeping the wildcard and relay routes together means the dispatch comments
//! live next to the definitions instead of being copied into two hosts.

use std::sync::Arc;

use axum::{
    extract::FromRef,
    routing::{any, get},
    Router,
};
use tokio::sync::RwLock;

use crate::auth::session::SessionStore;
use crate::settings::SettingsState;
use crate::workspace::serve_preview_asset;

use super::{external_proxy_handler, proxy_handler_wildcard, relay_dispatch_handler};

/// External proxy, preview, preview-asset and hub-relay routes.
pub fn router<S>() -> Router<S>
where
    S: Clone + Send + Sync + 'static,
    SettingsState: FromRef<S>,
    Arc<SessionStore>: FromRef<S>,
    Arc<RwLock<String>>: FromRef<S>,
{
    Router::new()
        .route("/api/proxy", any(external_proxy_handler))
        // One wildcard handler: the canonical form puts the upstream origin in
        // a single opaque segment, so a `:port` pattern would capture it and
        // reject the URL before parsing.
        .route("/preview", any(proxy_handler_wildcard))
        .route("/preview/", any(proxy_handler_wildcard))
        .route("/preview/*path", any(proxy_handler_wildcard))
        // `preview-ws`, not `preview`, so this does not collide with the
        // catch-all above. Token-authenticated: see workspace::preview_ws.
        .route("/preview-ws/:token/*path", get(serve_preview_asset))
        // Hub relay to a roster server. One dispatcher serves all three shapes
        // and splits HTTP from WebSocket on the Upgrade header; the gate lives
        // inside the relay, not in auth_middleware (see the `/__srv/` early
        // return there).
        .route("/__srv/:id", any(relay_dispatch_handler))
        .route("/__srv/:id/", any(relay_dispatch_handler))
        .route("/__srv/:id/*rest", any(relay_dispatch_handler))
}
