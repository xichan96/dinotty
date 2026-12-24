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
        Some(id) if manager.session_exists(&id) => id,
        _ => {
            // Fall back to first available session
            match manager.session_ids().into_iter().next() {
                Some(pane_id) => pane_id,
                None => {
                    return AppError::bad_request("no_active_pane", "no active pane")
                        .into_response()
                }
            }
        }
    };

    match manager.session(&pane_id) {
        Some(session) => {
            if let Err(error) = crate::session::guard_input(&session, req.force) {
                return error.into_response();
            }
            let _ = session.write_input_async(req.data.as_bytes()).await;
            (StatusCode::OK, Json(crate::api::types::OkResponse { ok: true })).into_response()
        }
        None => AppError::not_found("pane_not_found", "pane not found").into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::SessionManager;
    use crate::settings::Settings;
    use std::sync::Arc;
    use tokio::sync::RwLock;

    #[tokio::test]
    async fn post_input_refuses_prompts_unless_forced() {
        let manager = Arc::new(SessionManager::new());
        let session = crate::session::test_support::stub_session();
        session.screen.lock().unwrap().feed(b"Press up to edit queued messages");
        manager.insert_session_for_test("pane-1", session);
        let mut config = Settings::default();
        config.open_api.enabled = true;
        let settings = Arc::new(RwLock::new(config));
        let ctx = || SessionCtx { manager: Arc::clone(&manager), settings: Arc::clone(&settings) };

        let response = post_input(
            State(ctx()),
            Json(InputRequest {
                pane_id: Some("pane-1".into()),
                data: "x".into(),
                force: false,
            }),
        )
        .await
        .into_response();
        assert_eq!(response.status(), StatusCode::CONFLICT);

        let response = post_input(
            State(ctx()),
            Json(InputRequest { pane_id: Some("pane-1".into()), data: "x".into(), force: true }),
        )
        .await
        .into_response();
        assert_eq!(response.status(), StatusCode::OK);
    }
}
