//! Authorization helpers shared by the agent HTTP and WebSocket surfaces.

use crate::events::BusEvent;
use crate::token::TokenInfo;
use serde_json::{json, Value};

/// Only events the token could otherwise read (via `terminal:read` pane scopes
/// or `workspace:read` path scopes) are forwarded. Events without a pane or
/// path subject — auth codes, login failures, plugin events — stay with the
/// global token and session-cookie clients.
pub(crate) fn event_visible_to_token(event: &BusEvent, token: &TokenInfo) -> bool {
    if token.is_global {
        return true;
    }
    match event {
        BusEvent::CommandFinished { pane_id, .. }
        | BusEvent::SessionCreated { pane_id, .. }
        | BusEvent::SessionClosed { pane_id, .. }
        | BusEvent::Notify { pane_id, .. }
        | BusEvent::PaneAttention { pane_id, .. }
        | BusEvent::PaneChanged { pane_id, .. }
        | BusEvent::WorkerSignal { pane_id, .. }
        | BusEvent::TabCreated { pane_id, .. } => token.check_scope("terminal:read", pane_id),
        BusEvent::FileChanged { path, .. } => {
            let path = std::path::Path::new(path);
            let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
            token.check_path_scope("workspace:read", &canonical)
        }
        BusEvent::TabClosed { .. }
        | BusEvent::VerificationCode { .. }
        | BusEvent::VerificationCodeConsumed { .. }
        | BusEvent::AuthLoginFailed { .. }
        | BusEvent::Custom { .. }
        | BusEvent::ProcessExited { .. }
        | BusEvent::PluginChanged { .. } => false,
    }
}

/// The WebSocket `run` message executes in a pane just like
/// `POST /api/sessions/:pane_id/run`, so it needs the same capability and
/// `terminal:write` pane scope.
pub(crate) fn authorize_ws_run(
    token_info: &TokenInfo,
    pane_id: &str,
) -> Result<(), (&'static str, String)> {
    if !token_info.has_capability("terminal:write") {
        return Err(("CAPABILITY_DENIED", "Token lacks terminal:write capability".into()));
    }
    if !token_info.check_scope("terminal:write", pane_id) {
        return Err((
            "SCOPE_DENIED",
            format!("Token terminal:write scope does not include pane {pane_id}"),
        ));
    }
    Ok(())
}

/// Build a `{"type":"error", ...}` frame for the events socket.
pub(crate) fn ws_error_frame(id: &str, code: &str, message: &str) -> Value {
    json!({
        "type": "error",
        "id": id,
        "error": {"code": code, "message": message},
    })
}
