use std::sync::Arc;

use axum::{
    extract::{FromRef, Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use tokio::sync::RwLock;

use crate::session::SessionManager;
use crate::settings::Settings;

type SettingsState = Arc<RwLock<Settings>>;

/// Session read/write routes shared by the standalone server and the desktop
/// embedded server. Mounted before the outer auth layer by both hosts.
pub fn router<S>() -> Router<S>
where
    S: Clone + Send + Sync + 'static,
    (Arc<SessionManager>, SettingsState): FromRef<S>,
{
    Router::new()
        .route("/api/input", post(crate::ws::post_input))
        .route("/api/sessions", get(list_sessions))
        .route("/api/sessions/:pane_id/screen", get(get_screen))
        .route("/api/sessions/:pane_id/scrollback", get(get_scrollback))
        .route("/api/sessions/:pane_id/input", post(session_input))
        .route("/api/sessions/:pane_id/resize", post(session_resize))
}

async fn check_open_api(
    settings: &SettingsState,
) -> Result<(), (StatusCode, Json<serde_json::Value>)> {
    let s = settings.read().await;
    if s.open_api.enabled {
        Ok(())
    } else {
        Err((StatusCode::FORBIDDEN, Json(serde_json::json!({ "error": "open_api is disabled" }))))
    }
}

// ─── GET /api/sessions ───

pub async fn list_sessions(
    State((manager, settings)): State<(Arc<SessionManager>, SettingsState)>,
) -> impl IntoResponse {
    if let Err(e) = check_open_api(&settings).await {
        return e.into_response();
    }

    let mut sessions = Vec::new();
    for entry in &manager.sessions {
        let pane_id = entry.key().clone();
        let session = entry.value();

        let (cols, rows) = *session.size.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let status =
            match &*session.status.lock().unwrap_or_else(std::sync::PoisonError::into_inner) {
                crate::session::SessionStatus::Connected => "connected",
                crate::session::SessionStatus::Detached { .. } => "detached",
            };
        let cwd = session.cwd_for_workspace().map(|path| path.display().to_string());

        // The tab this pane belongs to, if any
        let tab_id = manager.tab_for_pane(&pane_id);

        sessions.push(serde_json::json!({
            "pane_id": pane_id,
            "tab_id": tab_id,
            "shell_type": session.shell_type,
            "status": status,
            "size": { "cols": cols, "rows": rows },
            "cwd": cwd,
        }));
    }

    let active_pane_id =
        manager.active_pane_id.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
    Json(serde_json::json!({
        "sessions": sessions,
        "active_pane_id": active_pane_id,
    }))
    .into_response()
}

// ─── GET /api/sessions/:pane_id/screen ───

#[derive(Deserialize)]
pub struct FormatQuery {
    #[serde(default = "default_format")]
    format: String,
}

fn default_format() -> String {
    "plain".to_string()
}

pub async fn get_screen(
    State((manager, settings)): State<(Arc<SessionManager>, SettingsState)>,
    Path(pane_id): Path<String>,
    Query(q): Query<FormatQuery>,
) -> impl IntoResponse {
    if let Err(e) = check_open_api(&settings).await {
        return e.into_response();
    }

    let Some(session) = manager.sessions.get(&pane_id) else {
        return (StatusCode::NOT_FOUND, Json(serde_json::json!({ "error": "pane not found" })))
            .into_response();
    };

    let screen = session.screen.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let (cols, rows) = (screen.cols(), screen.rows());

    let content = if q.format == "ansi" { screen.snapshot() } else { screen.snapshot_plain() };

    Json(serde_json::json!({
        "pane_id": pane_id,
        "content": content,
        "size": { "cols": cols, "rows": rows },
    }))
    .into_response()
}

// ─── GET /api/sessions/:pane_id/scrollback ───

#[derive(Deserialize)]
pub struct ScrollbackQuery {
    lines: Option<usize>,
    #[serde(default = "default_format")]
    format: String,
}

pub async fn get_scrollback(
    State((manager, settings)): State<(Arc<SessionManager>, SettingsState)>,
    Path(pane_id): Path<String>,
    Query(q): Query<ScrollbackQuery>,
) -> impl IntoResponse {
    if let Err(e) = check_open_api(&settings).await {
        return e.into_response();
    }

    let Some(session) = manager.sessions.get(&pane_id) else {
        return (StatusCode::NOT_FOUND, Json(serde_json::json!({ "error": "pane not found" })))
            .into_response();
    };

    let screen = session.screen.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let total = screen.scrollback_len();

    if q.format == "ansi" {
        let chunks = screen.snapshot_scrollback_chunks(q.lines.unwrap_or(200));
        let lines: Vec<&str> = chunks.iter().flat_map(|c| c.lines()).collect();
        Json(serde_json::json!({
            "pane_id": pane_id,
            "lines": lines,
            "total": total,
        }))
        .into_response()
    } else {
        let lines = screen.snapshot_scrollback_plain(q.lines);
        Json(serde_json::json!({
            "pane_id": pane_id,
            "lines": lines,
            "total": total,
        }))
        .into_response()
    }
}

// ─── POST /api/sessions/:pane_id/input ───

#[derive(Deserialize)]
pub struct InputRequest {
    data: String,
}

pub async fn session_input(
    State((manager, settings)): State<(Arc<SessionManager>, SettingsState)>,
    Path(pane_id): Path<String>,
    Json(req): Json<InputRequest>,
) -> impl IntoResponse {
    if let Err(e) = check_open_api(&settings).await {
        return e.into_response();
    }

    let Some(session) = manager.sessions.get(&pane_id) else {
        return (StatusCode::NOT_FOUND, Json(serde_json::json!({ "error": "pane not found" })))
            .into_response();
    };

    if session.write_input_sync(req.data.as_bytes()).is_err() {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": "write failed" })),
        )
            .into_response();
    }

    Json(serde_json::json!({ "ok": true })).into_response()
}

// ─── POST /api/sessions/:pane_id/resize ───

#[derive(Deserialize)]
pub struct ResizeRequest {
    cols: u16,
    rows: u16,
}

pub async fn session_resize(
    State((manager, settings)): State<(Arc<SessionManager>, SettingsState)>,
    Path(pane_id): Path<String>,
    Json(req): Json<ResizeRequest>,
) -> impl IntoResponse {
    if let Err(e) = check_open_api(&settings).await {
        return e.into_response();
    }

    let Some(session) = manager.sessions.get(&pane_id) else {
        return (StatusCode::NOT_FOUND, Json(serde_json::json!({ "error": "pane not found" })))
            .into_response();
    };

    if req.cols == 0 || req.rows == 0 {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "cols and rows must be > 0" })),
        )
            .into_response();
    }

    let _resize_gate = session.resize_gate.lock().await;
    if let Err(e) = session.resize_async(req.cols, req.rows).await {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(serde_json::json!({ "error": e })))
            .into_response();
    }

    Json(serde_json::json!({ "ok": true })).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab_of(body: &serde_json::Value, pane_id: &str) -> serde_json::Value {
        body["sessions"]
            .as_array()
            .expect("sessions is a list")
            .iter()
            .find(|session| session["pane_id"] == pane_id)
            .unwrap_or_else(|| panic!("{pane_id} is listed"))["tab_id"]
            .clone()
    }

    async fn list(manager: Arc<SessionManager>) -> serde_json::Value {
        let mut config = Settings::default();
        config.open_api.enabled = true;
        let response = list_sessions(State((manager, Arc::new(tokio::sync::RwLock::new(config)))))
            .await
            .into_response();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.expect("a body");
        serde_json::from_slice(&bytes).expect("json")
    }

    /// `GET /api/sessions` promises a `tab_id` for every session. Each pane of
    /// a tab reports that tab, and a pane that belongs to no tab reports none.
    #[tokio::test]
    async fn a_session_reports_the_tab_that_holds_it() {
        let manager = Arc::new(SessionManager::new());
        manager.insert_tab(
            "tab-1".to_owned(),
            serde_json::json!({
                "layout": {
                    "type": "split", "id": "s", "direction": "horizontal",
                    "children": [{"type": "leaf", "paneId": "pane-1"}, {"type": "leaf", "paneId": "pane-2"}],
                    "ratios": [0.5, 0.5]
                },
                "active_pane_id": "pane-1",
            }),
        );
        for pane_id in ["pane-1", "pane-2", "loose"] {
            manager
                .sessions
                .insert(pane_id.to_owned(), crate::session::test_support::stub_session());
        }

        let body = list(manager).await;

        assert_eq!(tab_of(&body, "pane-1"), "tab-1");
        assert_eq!(tab_of(&body, "pane-2"), "tab-1");
        assert_eq!(tab_of(&body, "loose"), serde_json::Value::Null);
    }
}
