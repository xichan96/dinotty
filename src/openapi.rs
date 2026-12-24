use std::sync::Arc;

use axum::{
    extract::{FromRef, Path, Query, State},
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use tokio::sync::RwLock;

use crate::context::SessionCtx;
use crate::error::AppError;
use crate::settings::Settings;

type SettingsState = Arc<RwLock<Settings>>;

/// Session read/write routes shared by the standalone server and the desktop
/// embedded server. Mounted before the outer auth layer by both hosts.
pub fn router<S>() -> Router<S>
where
    S: Clone + Send + Sync + 'static,
    SessionCtx: FromRef<S>,
{
    Router::new()
        .route("/api/input", post(crate::ws::post_input))
        .route("/api/sessions", get(list_sessions))
        .route("/api/sessions/:pane_id/screen", get(get_screen))
        .route("/api/sessions/:pane_id/scrollback", get(get_scrollback))
        .route("/api/sessions/:pane_id/input", post(session_input))
        .route("/api/sessions/:pane_id/resize", post(session_resize))
        .route("/api/attention", get(get_attention))
}

async fn check_open_api(settings: &SettingsState) -> Result<(), AppError> {
    let s = settings.read().await;
    if s.open_api.enabled {
        Ok(())
    } else {
        Err(AppError::forbidden("open_api_disabled", "open_api is disabled"))
    }
}

/// Terminal grid size, sent with screen and session answers.
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(serde::Serialize)]
pub struct ScreenSize {
    #[cfg_attr(feature = "typegen", ts(type = "number"))]
    pub cols: usize,
    #[cfg_attr(feature = "typegen", ts(type = "number"))]
    pub rows: usize,
}

/// One pane in `GET /api/sessions`.
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(serde::Serialize)]
pub struct OpenApiSessionInfo {
    pub pane_id: String,
    pub tab_id: Option<String>,
    pub shell_type: String,
    /// `connected` or `detached`.
    pub status: String,
    pub size: ScreenSize,
    pub cwd: Option<String>,
}

/// Response of `GET /api/sessions`.
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(serde::Serialize)]
pub struct OpenApiSessionsResponse {
    pub sessions: Vec<OpenApiSessionInfo>,
    pub active_pane_id: Option<String>,
}

/// Response of `GET /api/sessions/:pane_id/screen`.
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(serde::Serialize)]
pub struct ScreenResponse {
    pub pane_id: String,
    pub content: String,
    pub size: ScreenSize,
}

/// Response of `GET /api/sessions/:pane_id/scrollback`.
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(serde::Serialize)]
pub struct ScrollbackResponse {
    pub pane_id: String,
    pub lines: Vec<String>,
    #[cfg_attr(feature = "typegen", ts(type = "number"))]
    pub total: usize,
}

// ─── GET /api/sessions ───

pub async fn list_sessions(
    State(SessionCtx { manager, settings }): State<SessionCtx>,
) -> impl IntoResponse {
    if let Err(e) = check_open_api(&settings).await {
        return e.into_response();
    }

    let mut sessions: Vec<OpenApiSessionInfo> = Vec::new();
    for (pane_id, session) in manager.session_entries() {
        let (cols, rows) = *session.size.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let status =
            match &*session.status.lock().unwrap_or_else(std::sync::PoisonError::into_inner) {
                crate::session::SessionStatus::Connected => "connected",
                crate::session::SessionStatus::Detached { .. } => "detached",
            };
        let cwd = session.cwd_for_workspace().map(|path| path.display().to_string());

        // The tab this pane belongs to, if any
        let tab_id = manager.tab_for_pane(&pane_id);

        sessions.push(OpenApiSessionInfo {
            pane_id,
            tab_id,
            shell_type: session.shell_type.clone(),
            status: status.to_string(),
            size: ScreenSize { cols: cols.into(), rows: rows.into() },
            cwd,
        });
    }

    let active_pane_id =
        manager.active_pane_id.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
    Json(OpenApiSessionsResponse { sessions, active_pane_id }).into_response()
}

// ─── GET /api/attention ───

/// Panes whose sampled screen currently needs attention. `dinotty wait` calls
/// this once at startup (and after reconnecting) so an edge that fired before
/// the WebSocket subscribed is not lost.
#[derive(serde::Serialize)]
pub struct AttentionResponse {
    pub panes: Vec<crate::session::AttentionPaneSnapshot>,
}

pub async fn get_attention(
    State(SessionCtx { manager, settings }): State<SessionCtx>,
) -> impl IntoResponse {
    if let Err(e) = check_open_api(&settings).await {
        return e.into_response();
    }
    Json(AttentionResponse { panes: manager.attention_snapshot() }).into_response()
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
    State(SessionCtx { manager, settings }): State<SessionCtx>,
    Path(pane_id): Path<String>,
    Query(q): Query<FormatQuery>,
) -> impl IntoResponse {
    if let Err(e) = check_open_api(&settings).await {
        return e.into_response();
    }

    let Some(session) = manager.session(&pane_id) else {
        return AppError::not_found("pane_not_found", "pane not found").into_response();
    };

    let screen = session.screen.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let (cols, rows) = (screen.cols(), screen.rows());

    let content = if q.format == "ansi" { screen.snapshot() } else { screen.snapshot_plain() };

    Json(ScreenResponse { pane_id, content, size: ScreenSize { cols, rows } }).into_response()
}

// ─── GET /api/sessions/:pane_id/scrollback ───

#[derive(Deserialize)]
pub struct ScrollbackQuery {
    lines: Option<usize>,
    #[serde(default = "default_format")]
    format: String,
}

pub async fn get_scrollback(
    State(SessionCtx { manager, settings }): State<SessionCtx>,
    Path(pane_id): Path<String>,
    Query(q): Query<ScrollbackQuery>,
) -> impl IntoResponse {
    if let Err(e) = check_open_api(&settings).await {
        return e.into_response();
    }

    let Some(session) = manager.session(&pane_id) else {
        return AppError::not_found("pane_not_found", "pane not found").into_response();
    };

    let screen = session.screen.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let total = screen.scrollback_len();

    if q.format == "ansi" {
        let chunks = screen.snapshot_scrollback_chunks(q.lines.unwrap_or(200));
        let lines: Vec<String> =
            chunks.iter().flat_map(|c| c.lines()).map(str::to_string).collect();
        Json(ScrollbackResponse { pane_id, lines, total }).into_response()
    } else {
        let lines = screen.snapshot_scrollback_plain(q.lines);
        Json(ScrollbackResponse { pane_id, lines, total }).into_response()
    }
}

// ─── POST /api/sessions/:pane_id/input ───

#[derive(Deserialize)]
pub struct InputRequest {
    data: String,
    #[serde(default)]
    force: bool,
}

pub async fn session_input(
    State(SessionCtx { manager, settings }): State<SessionCtx>,
    Path(pane_id): Path<String>,
    Json(req): Json<InputRequest>,
) -> impl IntoResponse {
    if let Err(e) = check_open_api(&settings).await {
        return e.into_response();
    }

    let Some(session) = manager.session(&pane_id) else {
        return AppError::not_found("pane_not_found", "pane not found").into_response();
    };

    if let Err(error) = crate::session::guard_input(&session, req.force) {
        return error.into_response();
    }

    if session.write_input_sync(req.data.as_bytes()).is_err() {
        return AppError::internal("write_failed", "write failed").into_response();
    }

    Json(crate::api::types::OkResponse { ok: true }).into_response()
}

// ─── POST /api/sessions/:pane_id/resize ───

#[derive(Deserialize)]
pub struct ResizeRequest {
    cols: u16,
    rows: u16,
}

pub async fn session_resize(
    State(SessionCtx { manager, settings }): State<SessionCtx>,
    Path(pane_id): Path<String>,
    Json(req): Json<ResizeRequest>,
) -> impl IntoResponse {
    if let Err(e) = check_open_api(&settings).await {
        return e.into_response();
    }

    let Some(session) = manager.session(&pane_id) else {
        return AppError::not_found("pane_not_found", "pane not found").into_response();
    };

    if req.cols == 0 || req.rows == 0 {
        return AppError::bad_request("invalid_size", "cols and rows must be > 0").into_response();
    }

    let _resize_gate = session.resize_gate.lock().await;
    if let Err(e) = session.resize_async(req.cols, req.rows).await {
        return AppError::internal("resize_failed", e).into_response();
    }

    Json(crate::api::types::OkResponse { ok: true }).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::SessionManager;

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
        let settings = Arc::new(tokio::sync::RwLock::new(config));
        let response = list_sessions(State(crate::context::SessionCtx { manager, settings }))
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
            manager.insert_session_for_test(pane_id, crate::session::test_support::stub_session());
        }

        let body = list(manager).await;

        assert_eq!(tab_of(&body, "pane-1"), "tab-1");
        assert_eq!(tab_of(&body, "pane-2"), "tab-1");
        assert_eq!(tab_of(&body, "loose"), serde_json::Value::Null);
    }

    #[tokio::test]
    async fn attention_lists_panes_needing_attention_and_checks_open_api() {
        let manager = Arc::new(SessionManager::new());
        let session = crate::session::test_support::stub_session();
        session.screen.lock().unwrap().feed(b"Do you want to proceed?");
        manager.insert_session_for_test("pane-1", session);
        manager.sample_pane_attention("pane-1");

        let enabled = Arc::new(tokio::sync::RwLock::new({
            let mut config = Settings::default();
            config.open_api.enabled = true;
            config
        }));
        let response = get_attention(State(crate::context::SessionCtx {
            manager: Arc::clone(&manager),
            settings: enabled,
        }))
        .await
        .into_response();
        assert_eq!(response.status(), axum::http::StatusCode::OK);
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.expect("body");
        let body: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
        assert_eq!(body["panes"][0]["pane_id"], "pane-1");
        assert_eq!(body["panes"][0]["kind"], "approval");

        let disabled = Arc::new(tokio::sync::RwLock::new(Settings::default()));
        let response = get_attention(State(crate::context::SessionCtx {
            manager,
            settings: disabled,
        }))
        .await
        .into_response();
        assert_eq!(response.status(), axum::http::StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn session_input_refuses_prompts_unless_forced() {
        let manager = Arc::new(SessionManager::new());
        let session = crate::session::test_support::stub_session();
        session.screen.lock().unwrap().feed(b"Do you want to proceed?");
        manager.insert_session_for_test("pane-1", session);
        let mut config = Settings::default();
        config.open_api.enabled = true;
        let settings = Arc::new(tokio::sync::RwLock::new(config));
        let ctx = || crate::context::SessionCtx {
            manager: Arc::clone(&manager),
            settings: Arc::clone(&settings),
        };

        let response = session_input(
            State(ctx()),
            Path("pane-1".into()),
            Json(InputRequest { data: "1\r".into(), force: false }),
        )
        .await
        .into_response();
        assert_eq!(response.status(), axum::http::StatusCode::CONFLICT);
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.expect("body");
        let body: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
        assert_eq!(body["error"]["code"], "pane_needs_attention");
        assert_eq!(body["error"]["details"]["kind"], "approval");

        // `force` passes the guard; the stub backend then reports a write error,
        // which proves the request is no longer stopped by the 409 guard.
        let response = session_input(
            State(ctx()),
            Path("pane-1".into()),
            Json(InputRequest { data: "1\r".into(), force: true }),
        )
        .await
        .into_response();
        assert_ne!(response.status(), axum::http::StatusCode::CONFLICT);
    }
}
