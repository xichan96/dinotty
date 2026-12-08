use axum::{extract::State, http::StatusCode, response::IntoResponse, Json};

use crate::error::AppError;

use super::types::InputRequest;
use crate::context::SessionCtx;

/// # Panics
/// Panics if the internal mutex is poisoned.
pub async fn post_input(
    State(SessionCtx { manager, settings }): State<SessionCtx>,
    Json(req): Json<InputRequest>,
) -> impl IntoResponse {
    let s = settings.read().await;
    if !s.open_api.enabled {
        return AppError::forbidden("open_api_disabled", "open_api is disabled").into_response();
    }
    drop(s);

    let pane_id = req.pane_id.clone().or_else(|| {
        manager.active_pane_id.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    });

    let pane_id = match pane_id {
        Some(id) if manager.sessions.contains_key(&id) => id,
        _ => {
            // Fall back to first available session
            match manager.sessions.ids().into_iter().next() {
                Some(pane_id) => pane_id,
                None => {
                    return AppError::bad_request("no_active_pane", "no active pane")
                        .into_response()
                }
            }
        }
    };

    match manager.sessions.get(&pane_id) {
        Some(session) => {
            let _ = session.write_input_async(req.data.as_bytes()).await;
            (StatusCode::OK, Json(crate::api::types::OkResponse { ok: true })).into_response()
        }
        None => AppError::not_found("pane_not_found", "pane not found").into_response(),
    }
}
