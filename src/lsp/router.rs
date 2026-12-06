//! Shared LSP route table.
//!
//! Both composition roots — the standalone server (`src/main.rs`) and the
//! Tauri embedded server (`src-tauri/src/embedded_server/router.rs`) — mount
//! these routes with `.merge(lsp::router())`. Handler wiring lives here so the
//! two hosts cannot drift.
//!
//! The paths sit under `/api/workspace/` because a language server is confined
//! to a pane's workspace root; the handlers belong to this module.
//!
//! The builder is generic over the host state type. Each host satisfies the
//! `FromRef` bounds with its own `AppState`; the state types are *not* merged.

use std::sync::Arc;

use axum::{extract::FromRef, routing::get, Router};

use crate::session::SessionManager;
use crate::settings::SettingsState;

use super::{lsp_handler, lsp_resolve};

/// The language-server socket, and the resolver that maps a definition target
/// back to a path inside the workspace.
pub fn router<S>() -> Router<S>
where
    S: Clone + Send + Sync + 'static,
    Arc<SessionManager>: FromRef<S>,
    SettingsState: FromRef<S>,
{
    Router::new()
        .route("/api/workspace/lsp/ws", get(lsp_handler))
        .route("/api/workspace/lsp/resolve", get(lsp_resolve))
}
