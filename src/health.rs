//! Liveness and readiness probes.
//!
//! `/healthz` answers as long as the process can serve a request; `/readyz`
//! additionally checks that the configuration is readable. They are separate
//! so an orchestrator can tell "still starting / config unreadable" apart from
//! "process gone" instead of treating both as a crash.

use std::sync::Arc;

use axum::extract::FromRef;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use serde::Serialize;

use crate::session::SessionManager;
use crate::settings::SettingsState;

/// Body of `/healthz` and `/readyz`.
///
/// `reason` is present only on the 503 answer, so a healthy probe stays a
/// single-key object. This shape is what orchestrators already parse; the
/// optional key is expressed once here instead of once per arm.
#[derive(Debug, Serialize)]
struct HealthResponse {
    status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<&'static str>,
}

impl HealthResponse {
    fn ok() -> Self {
        Self { status: "ok", reason: None }
    }

    fn ready() -> Self {
        Self { status: "ready", reason: None }
    }

    fn not_ready(reason: &'static str) -> Self {
        Self { status: "not_ready", reason: Some(reason) }
    }
}

/// Process is alive and the HTTP stack answers.
async fn liveness() -> impl IntoResponse {
    (StatusCode::OK, Json(HealthResponse::ok()))
}

/// The process can serve requests and its configuration lock is readable.
///
/// A poisoned lock means a settings writer panicked while holding it; the
/// server can still answer this probe, but its configuration may be stale, so
/// it should be reported as not ready rather than healthy.
async fn readiness(State(settings): State<SettingsState>) -> impl IntoResponse {
    match settings.try_read() {
        Ok(_) => (StatusCode::OK, Json(HealthResponse::ready())),
        Err(_) => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(HealthResponse::not_ready("settings_unavailable")),
        ),
    }
}

pub fn router<S>() -> Router<S>
where
    S: Clone + Send + Sync + 'static,
    SettingsState: FromRef<S>,
    Arc<SessionManager>: FromRef<S>,
{
    let router = Router::new().route("/healthz", get(liveness)).route("/readyz", get(readiness));
    // `/metrics` is part of this builder so both hosts mount the operational
    // endpoints in one place; the feature controls whether the route exists.
    #[cfg(feature = "metrics")]
    let router = router.route("/metrics", get(crate::metrics::metrics_endpoint));
    router
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;
    use axum::http::Request;
    use std::sync::Arc;
    use tokio::sync::RwLock;
    use tower::ServiceExt;

    #[derive(Clone)]
    struct TestState {
        settings: SettingsState,
        manager: Arc<SessionManager>,
    }

    impl FromRef<TestState> for SettingsState {
        fn from_ref(state: &TestState) -> Self {
            state.settings.clone()
        }
    }

    impl FromRef<TestState> for Arc<SessionManager> {
        fn from_ref(state: &TestState) -> Self {
            state.manager.clone()
        }
    }

    fn state(settings: SettingsState) -> TestState {
        TestState { settings, manager: Arc::new(SessionManager::new()) }
    }

    fn app(settings: SettingsState) -> Router {
        router().with_state(state(settings))
    }

    async fn body_json(response: axum::response::Response) -> serde_json::Value {
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    /// The probes are an orchestrator contract: all three answers must keep the
    /// exact keys (and the absence of `reason` in the two healthy ones) that
    /// the hand-built bodies carried before they were typed.
    #[test]
    fn responses_keep_the_legacy_wire_shape() {
        assert_eq!(
            serde_json::to_value(HealthResponse::ok()).unwrap(),
            serde_json::json!({ "status": "ok" })
        );
        assert_eq!(
            serde_json::to_value(HealthResponse::ready()).unwrap(),
            serde_json::json!({ "status": "ready" })
        );
        assert_eq!(
            serde_json::to_value(HealthResponse::not_ready("settings_unavailable")).unwrap(),
            serde_json::json!({ "status": "not_ready", "reason": "settings_unavailable" })
        );
    }

    #[tokio::test]
    async fn liveness_answers_ok() {
        let response = app(Arc::new(RwLock::new(crate::settings::Settings::default())))
            .oneshot(Request::builder().uri("/healthz").body(axum::body::Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(body_json(response).await, serde_json::json!({ "status": "ok" }));
    }

    #[tokio::test]
    async fn readiness_answers_ready_when_settings_are_readable() {
        let response = app(Arc::new(RwLock::new(crate::settings::Settings::default())))
            .oneshot(Request::builder().uri("/readyz").body(axum::body::Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(body_json(response).await, serde_json::json!({ "status": "ready" }));
    }

    #[cfg(feature = "metrics")]
    #[tokio::test]
    async fn metrics_is_served_in_prometheus_text_format() {
        let response = app(Arc::new(RwLock::new(crate::settings::Settings::default())))
            .oneshot(Request::builder().uri("/metrics").body(axum::body::Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let content_type = response.headers()[axum::http::header::CONTENT_TYPE].to_str().unwrap();
        assert!(content_type.starts_with("text/plain"));
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let text = String::from_utf8(bytes.to_vec()).unwrap();
        assert!(text.contains("dinotty_sessions 0"));
        assert!(text.contains("dinotty_http_5xx_total"));
    }

    #[tokio::test]
    async fn readiness_reports_unavailable_while_a_writer_holds_the_lock() {
        let settings = Arc::new(RwLock::new(crate::settings::Settings::default()));
        let guard = settings.write().await;
        let response = app(settings.clone())
            .oneshot(Request::builder().uri("/readyz").body(axum::body::Body::empty()).unwrap())
            .await
            .unwrap();
        drop(guard);
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            body_json(response).await,
            serde_json::json!({ "status": "not_ready", "reason": "settings_unavailable" })
        );
    }
}
