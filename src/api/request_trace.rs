//! Request-level tracing: one span per HTTP request, with a request id that is
//! mirrored on the response so a client (or a bug report) can name the call.
//!
//! The span is entered while the handler runs, so every `tracing` event a
//! handler emits carries the same `request_id`, `method`, `path` and
//! `client_ip` fields. That is the whole point: one filter in the log viewer
//! reconstructs a request instead of guessing from timestamps.

use std::time::Instant;

use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{header::HeaderName, HeaderValue, Request},
    middleware::Next,
    response::Response,
};
use std::net::SocketAddr;
use tracing::Instrument;

/// Echoed back on every response and accepted from the client when well formed.
pub const REQUEST_ID_HEADER: &str = "x-request-id";

/// A client-supplied id is only accepted when it is short printable ASCII, so
/// it cannot inject log lines or forge another request's id.
fn valid_request_id(raw: &str) -> bool {
    !raw.is_empty()
        && raw.len() <= 128
        && raw.bytes().all(|byte| byte.is_ascii_graphic() && byte != b'"' && byte != b'\\')
}

pub async fn request_trace(mut request: Request<Body>, next: Next) -> Response {
    let supplied = request
        .headers()
        .get(REQUEST_ID_HEADER)
        .and_then(|value| value.to_str().ok())
        .filter(|value| valid_request_id(value))
        .map(str::to_string);
    let request_id = supplied.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());

    let method = request.method().clone();
    let path = request.uri().path().to_string();
    let client_ip = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map_or_else(String::new, |ConnectInfo(addr)| addr.ip().to_string());

    let span = tracing::info_span!(
        "http",
        %method,
        %path,
        request_id = %request_id,
        client_ip = %client_ip,
    );
    request.extensions_mut().insert(RequestId(request_id.clone()));

    let started = Instant::now();
    let mut response = next.run(request).instrument(span.clone()).await;
    let status = response.status();
    if status.is_server_error() {
        crate::metrics::record_http_5xx();
    }
    let elapsed_ms = started.elapsed().as_millis();

    // A handler that already set the header wins; otherwise mirror ours.
    let name = HeaderName::from_static(REQUEST_ID_HEADER);
    if !response.headers().contains_key(&name) {
        if let Ok(value) = HeaderValue::from_str(&request_id) {
            response.headers_mut().insert(name, value);
        }
    }
    tracing::info!(parent: &span, %status, elapsed_ms, "request finished");
    response
}

/// The id of the request being handled, for handlers that want to log or echo
/// it explicitly.
#[derive(Clone, Debug)]
pub struct RequestId(pub String);

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{routing::get, Router};
    use tower::ServiceExt;

    fn app() -> Router {
        Router::new()
            .route("/ping", get(|| async { "pong" }))
            .layer(axum::middleware::from_fn(request_trace))
    }

    #[tokio::test]
    async fn a_well_formed_client_id_is_echoed() {
        let response = app()
            .oneshot(
                Request::builder()
                    .uri("/ping")
                    .header(REQUEST_ID_HEADER, "abc-123")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.headers()[REQUEST_ID_HEADER], "abc-123");
    }

    #[tokio::test]
    async fn a_missing_or_oversized_id_is_replaced() {
        let response = app()
            .oneshot(Request::builder().uri("/ping").body(Body::empty()).unwrap())
            .await
            .unwrap();
        let generated = response.headers()[REQUEST_ID_HEADER].to_str().unwrap();
        assert_eq!(generated.len(), 36, "expected a uuid: {generated}");

        let oversized = "x".repeat(200);
        let response = app()
            .oneshot(
                Request::builder()
                    .uri("/ping")
                    .header(REQUEST_ID_HEADER, oversized)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let replaced = response.headers()[REQUEST_ID_HEADER].to_str().unwrap();
        assert_eq!(replaced.len(), 36, "oversized id must not be echoed");
    }

    #[test]
    fn the_id_rule_rejects_short_and_unsafe_values() {
        assert!(valid_request_id("abc-123"));
        assert!(!valid_request_id(""));
        assert!(!valid_request_id("has space"));
        assert!(!valid_request_id("quote\"d"));
    }
}
