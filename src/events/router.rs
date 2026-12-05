//! Shared event and notification route table.
//!
//! Both composition roots mount these routes with `.merge(events::router())`.
//! The builder is generic over the host state type; each host satisfies the
//! `FromRef` bounds with its own `AppState`.

use std::sync::Arc;

use axum::{extract::FromRef, routing::post, Router};

use crate::notification::NotificationBroadcast;
use crate::session::SessionManager;

use super::emit_event;

/// Event-bus emit and notification push routes, shared by every host.
pub fn router<S>() -> Router<S>
where
    S: Clone + Send + Sync + 'static,
    Arc<SessionManager>: FromRef<S>,
    (Arc<NotificationBroadcast>, Arc<SessionManager>): FromRef<S>,
{
    Router::new()
        .route("/api/notify", post(crate::notification::post_notify))
        .route("/api/events/emit", post(emit_event))
}
