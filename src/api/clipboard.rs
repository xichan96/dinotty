use std::sync::Arc;

use axum::{
    body::Body,
    extract::{FromRef, Request, State},
    http::{header, HeaderMap, HeaderValue, Response, StatusCode, Uri},
    response::IntoResponse,
    routing::get,
    Router,
};
use serde::Serialize;

use crate::auth::{constant_time_eq, session::SessionStore, session_cookie_name};
use crate::error::AppError;

const MAX_CLIPBOARD_BYTES: usize = 256 * 1024;
const NO_STORE: HeaderValue = HeaderValue::from_static("no-store");

/// The one place the clipboard path is spelled. Both the route and the host
/// CORS middlewares (which special-case this path) read it from here.
pub const ROUTE_PATH: &str = "/api/clipboard";

/// Clipboard read failed or is unavailable on this host.
#[derive(Debug, Clone, Copy)]
pub struct ClipboardError;

pub trait ClipboardProvider: Send + Sync {
    /// Read text from the host clipboard.
    ///
    /// # Errors
    ///
    /// Returns [`ClipboardError`] when the clipboard is unavailable or the read fails.
    fn read_text(&self) -> Result<String, ClipboardError>;
}

#[derive(Default)]
pub struct ArboardClipboardProvider;

impl ClipboardProvider for ArboardClipboardProvider {
    fn read_text(&self) -> Result<String, ClipboardError> {
        let mut clipboard = arboard::Clipboard::new().map_err(|_| ClipboardError)?;
        match clipboard.get_text() {
            Ok(text) => Ok(text),
            Err(arboard::Error::ContentNotAvailable) => Ok(String::new()),
            Err(_) => Err(ClipboardError),
        }
    }
}

#[derive(Clone)]
pub struct ClipboardState {
    pub auth_token: Arc<tokio::sync::RwLock<String>>,
    pub sessions: Arc<SessionStore>,
    pub port: u16,
    pub provider: Arc<dyn ClipboardProvider>,
}

impl ClipboardState {
    #[must_use]
    pub fn new(
        auth_token: Arc<tokio::sync::RwLock<String>>,
        sessions: Arc<SessionStore>,
        port: u16,
    ) -> Self {
        Self { auth_token, sessions, port, provider: Arc::new(ArboardClipboardProvider) }
    }

    #[must_use]
    pub fn with_provider(mut self, provider: Arc<dyn ClipboardProvider>) -> Self {
        self.provider = provider;
        self
    }
}

#[derive(Serialize)]
struct ClipboardResponse {
    text: String,
}

fn json_response(status: StatusCode, body: String) -> Response<Body> {
    let mut response = Response::new(Body::from(body));
    *response.status_mut() = status;
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json"));
    response.headers_mut().insert(header::CACHE_CONTROL, NO_STORE);
    response
}

fn error_response(status: StatusCode, error: &'static str) -> Response<Body> {
    AppError::from_status(status, error).no_store().into_response()
}

fn bearer_is_valid(headers: &HeaderMap, token: &str) -> bool {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .is_some_and(|candidate| constant_time_eq(candidate.trim(), token))
}

fn valid_session_cookie(headers: &HeaderMap, sessions: &SessionStore, port: u16) -> bool {
    let Some(raw) = headers.get(header::COOKIE).and_then(|value| value.to_str().ok()) else {
        return false;
    };
    let prefix = format!("{}=", session_cookie_name(port));
    raw.split(';')
        .map(str::trim)
        .find_map(|pair| pair.strip_prefix(&prefix))
        .is_some_and(|session_id| sessions.validate(session_id))
}

fn request_scheme(headers: &HeaderMap, uri: &Uri) -> String {
    uri.scheme_str()
        .or_else(|| {
            headers
                .get("x-forwarded-proto")
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.split(',').next())
                .map(str::trim)
        })
        .unwrap_or("http")
        .to_string()
}

fn cookie_request_has_same_origin(headers: &HeaderMap, uri: &Uri) -> bool {
    if let Some(site) = headers.get("sec-fetch-site") {
        return site.to_str().is_ok_and(|value| matches!(value.trim(), "same-origin" | "none"));
    }

    let Some(origin) = headers.get(header::ORIGIN) else {
        return true;
    };
    let host = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .or_else(|| uri.authority().map(axum::http::uri::Authority::as_str));
    let Some(host) = host else {
        return false;
    };
    let Ok(origin) = origin.to_str() else {
        return false;
    };
    let expected = format!("{}://{}", request_scheme(headers, uri), host.trim());
    origin.trim_end_matches('/') == expected
}

/// Read host clipboard text after enforcing the sensitive-route authentication policy.
///
/// Clipboard contents and provider error details are intentionally never logged.
pub async fn get_clipboard(
    State(state): State<ClipboardState>,
    request: Request,
) -> Response<Body> {
    let token = state.auth_token.read().await.clone();
    if token.is_empty() {
        return error_response(StatusCode::FORBIDDEN, "forbidden");
    }

    let bearer = bearer_is_valid(request.headers(), &token);
    let cookie = valid_session_cookie(request.headers(), &state.sessions, state.port);
    if !bearer && !cookie {
        return error_response(StatusCode::FORBIDDEN, "forbidden");
    }
    if !bearer && !cookie_request_has_same_origin(request.headers(), request.uri()) {
        return error_response(StatusCode::FORBIDDEN, "forbidden");
    }

    let provider = state.provider.clone();
    let Ok(Ok(text)) = tokio::task::spawn_blocking(move || provider.read_text()).await else {
        return error_response(StatusCode::SERVICE_UNAVAILABLE, "clipboard unavailable");
    };

    if text.len() > MAX_CLIPBOARD_BYTES {
        return error_response(StatusCode::PAYLOAD_TOO_LARGE, "clipboard too large");
    }

    match serde_json::to_string(&ClipboardResponse { text }) {
        Ok(body) => json_response(StatusCode::OK, body),
        Err(_) => error_response(StatusCode::SERVICE_UNAVAILABLE, "clipboard unavailable"),
    }
}

/// Clipboard route, shared by every host.
pub fn router<S>() -> Router<S>
where
    S: Clone + Send + Sync + 'static,
    ClipboardState: FromRef<S>,
{
    Router::new().route(ROUTE_PATH, get(get_clipboard))
}

#[cfg(test)]
#[path = "clipboard_tests.rs"]
mod tests;
