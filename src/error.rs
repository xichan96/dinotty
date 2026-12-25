//! The error body every HTTP handler returns.
//!
//! One envelope for all of them:
//!
//! ```json
//! { "error": { "code": "outside_workspace", "message": "path is outside the workspace" } }
//! ```
//!
//! `code` is stable and machine-readable; `message` is for people. `details`
//! is optional and only sent when a handler sets it. The frontend parses this
//! shape in `frontend/src/utils/apiError.ts`; it still accepts the older
//! `{"error": "text"}` form until every handler has moved here.
//!
//! Modules migrate one at a time. `tests/error_contract.rs` keeps the number
//! of older sites from growing while that happens.

use axum::{
    http::{header, HeaderName, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde::Serialize;

#[derive(Debug, Serialize)]
struct ErrorBody {
    error: ErrorPayload,
}

#[derive(Debug, Serialize)]
struct ErrorPayload {
    code: String,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    details: Option<serde_json::Value>,
}

#[derive(Debug)]
pub struct AppError {
    status: StatusCode,
    code: String,
    message: String,
    details: Option<serde_json::Value>,
    headers: Vec<(HeaderName, HeaderValue)>,
}

impl AppError {
    #[must_use]
    pub fn new(status: StatusCode, code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            status,
            code: code.into(),
            message: message.into(),
            details: None,
            headers: Vec::new(),
        }
    }

    /// A code derived from the status, for call sites that only carry a
    /// message. Prefer [`AppError::new`] with a specific code.
    #[must_use]
    pub fn from_status(status: StatusCode, message: impl Into<String>) -> Self {
        Self::new(status, code_for_status(status), message)
    }

    #[must_use]
    pub fn bad_request(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, code, message)
    }

    #[must_use]
    pub fn unauthorized(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(StatusCode::UNAUTHORIZED, code, message)
    }

    #[must_use]
    pub fn not_found(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, code, message)
    }

    #[must_use]
    pub fn conflict(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(StatusCode::CONFLICT, code, message)
    }

    #[must_use]
    pub fn forbidden(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(StatusCode::FORBIDDEN, code, message)
    }

    #[must_use]
    pub fn internal(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, code, message)
    }

    #[must_use]
    pub fn with_details(mut self, details: serde_json::Value) -> Self {
        self.details = Some(details);
        self
    }

    /// Add a response header, for handlers whose errors carry one
    /// (`Retry-After` on rate limits, for instance).
    #[must_use]
    pub fn with_header(mut self, name: HeaderName, value: HeaderValue) -> Self {
        self.headers.push((name, value));
        self
    }

    /// `Cache-Control: no-store`; authentication answers set it so a proxy
    /// never keeps a rejected request.
    #[must_use]
    pub fn no_store(self) -> Self {
        self.with_header(header::CACHE_CONTROL, HeaderValue::from_static("no-store"))
    }

    #[must_use]
    pub fn status(&self) -> StatusCode {
        self.status
    }

    #[must_use]
    pub fn code(&self) -> &str {
        &self.code
    }

    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let body = ErrorBody {
            error: ErrorPayload { code: self.code, message: self.message, details: self.details },
        };
        let mut response = (self.status, Json(body)).into_response();
        for (name, value) in self.headers {
            response.headers_mut().insert(name, value);
        }
        response
    }
}

impl From<crate::workspace::ViewerError> for AppError {
    fn from(error: crate::workspace::ViewerError) -> Self {
        Self::new(error.status(), error.code(), error.message())
    }
}

fn code_for_status(status: StatusCode) -> &'static str {
    match status {
        StatusCode::BAD_REQUEST => "bad_request",
        StatusCode::UNAUTHORIZED => "unauthorized",
        StatusCode::FORBIDDEN => "forbidden",
        StatusCode::NOT_FOUND => "not_found",
        StatusCode::METHOD_NOT_ALLOWED => "method_not_allowed",
        StatusCode::CONFLICT => "conflict",
        StatusCode::PAYLOAD_TOO_LARGE => "payload_too_large",
        StatusCode::UNPROCESSABLE_ENTITY => "unprocessable_entity",
        StatusCode::TOO_MANY_REQUESTS => "too_many_requests",
        StatusCode::PRECONDITION_REQUIRED => "precondition_required",
        StatusCode::SERVICE_UNAVAILABLE => "service_unavailable",
        StatusCode::BAD_GATEWAY => "bad_gateway",
        StatusCode::GATEWAY_TIMEOUT => "gateway_timeout",
        StatusCode::INTERNAL_SERVER_ERROR => "internal",
        _ => "error",
    }
}

#[cfg(test)]
mod tests {
    use axum::body::to_bytes;

    use super::*;

    #[tokio::test]
    async fn the_body_is_the_documented_envelope() {
        let response = AppError::forbidden("outside_workspace", "path is outside the workspace")
            .into_response();

        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert_eq!(response.headers()["content-type"], "application/json");
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(
            body,
            serde_json::json!({
                "error": {
                    "code": "outside_workspace",
                    "message": "path is outside the workspace",
                }
            })
        );
    }

    #[tokio::test]
    async fn details_are_sent_only_when_set() {
        let with_details = AppError::conflict("stale_epoch", "stale epoch")
            .with_details(serde_json::json!({ "expected": "e-1" }))
            .into_response();
        let body = to_bytes(with_details.into_body(), usize::MAX).await.unwrap();
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["error"]["details"]["expected"], "e-1");
    }

    #[test]
    fn a_viewer_error_keeps_its_code_and_status() {
        let error: AppError = crate::workspace::ViewerError::OutsideWorkspace.into();
        assert_eq!(error.status(), StatusCode::FORBIDDEN);
        assert_eq!(error.code(), "OUTSIDE_WORKSPACE");
    }
}
