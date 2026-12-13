use super::*;
use axum::body::to_bytes;
use axum::{middleware, routing::get, Router};
use tower::ServiceExt;

use crate::settings::{Settings, SettingsState};

struct MockClipboard(Result<String, ClipboardError>);

impl ClipboardProvider for MockClipboard {
    fn read_text(&self) -> Result<String, ClipboardError> {
        self.0.clone()
    }
}

fn state(token: &str, result: Result<String, ClipboardError>) -> ClipboardState {
    ClipboardState::new(
        Arc::new(tokio::sync::RwLock::new(token.to_string())),
        Arc::new(SessionStore::new(7)),
        8999,
    )
    .with_provider(Arc::new(MockClipboard(result)))
}

fn request(headers: &[(&str, &str)]) -> Request {
    let mut builder = Request::builder().uri("http://dinotty.test:8999/api/clipboard");
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    builder.body(Body::empty()).unwrap()
}

async fn response_body(response: Response<Body>) -> String {
    String::from_utf8(to_bytes(response.into_body(), usize::MAX).await.unwrap().to_vec()).unwrap()
}

fn assert_no_store(response: &Response<Body>) {
    assert_eq!(response.headers().get(header::CACHE_CONTROL), Some(&NO_STORE));
}

#[tokio::test]
async fn empty_token_mode_is_forbidden_and_no_store() {
    let response = get_clipboard(State(state("", Ok("secret".into()))), request(&[])).await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_no_store(&response);
    let body = response_body(response).await;
    assert!(body.contains(r#""message":"forbidden""#), "{body}");
}

#[tokio::test]
async fn missing_credentials_are_unauthorized_before_the_sensitive_handler() {
    let clipboard_state = state("token", Ok("secret".into()));
    let sessions = clipboard_state.sessions.clone();
    let settings: SettingsState = Arc::new(tokio::sync::RwLock::new(Settings {
        ip_whitelist: vec![],
        ..Settings::default()
    }));
    let app = Router::new()
        .route("/api/clipboard", get(get_clipboard))
        .layer(middleware::from_fn(move |request, next| {
            let sessions = sessions.clone();
            let settings = settings.clone();
            async move {
                crate::auth::auth_middleware(
                    request,
                    next,
                    "token",
                    &settings,
                    &sessions,
                    "203.0.113.9".parse().unwrap(),
                    8999,
                    false,
                )
                .await
            }
        }))
        .with_state(clipboard_state);

    let response = app
        .oneshot(Request::builder().uri("/api/clipboard").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_no_store(&response);
    assert_eq!(
        response_body(response).await,
        r#"{"error":{"code":"unauthorized","message":"unauthorized"}}"#
    );
}

#[tokio::test]
async fn whitelist_only_request_without_cookie_or_bearer_is_forbidden() {
    let response = get_clipboard(State(state("token", Ok("secret".into()))), request(&[])).await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_no_store(&response);
}

#[tokio::test]
async fn valid_bearer_round_trips_text_with_any_origin() {
    let response = get_clipboard(
        State(state("token", Ok("line one\nline two".into()))),
        request(&[("authorization", "Bearer token"), ("origin", "https://evil.test")]),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_no_store(&response);
    assert_eq!(response_body(response).await, r#"{"text":"line one\nline two"}"#);
}

#[tokio::test]
async fn empty_clipboard_round_trips_as_empty_text() {
    let response = get_clipboard(
        State(state("token", Ok(String::new()))),
        request(&[("authorization", "Bearer token")]),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_no_store(&response);
    assert_eq!(response_body(response).await, r#"{"text":""}"#);
}

#[tokio::test]
async fn cookie_cross_origin_and_cross_site_requests_are_forbidden_without_acao() {
    for headers in
        [vec![("origin", "http://other.test:8999")], vec![("sec-fetch-site", "cross-site")]]
    {
        let state = state("token", Ok("secret".into()));
        let session_id = state.sessions.create(None, None);
        let cookie = format!("{}={session_id}", session_cookie_name(8999));
        let mut owned = vec![("cookie", cookie.as_str())];
        owned.extend(headers);
        let response = get_clipboard(State(state), request(&owned)).await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert_no_store(&response);
        assert!(response.headers().get(header::ACCESS_CONTROL_ALLOW_ORIGIN).is_none());
    }
}

#[tokio::test]
async fn same_origin_cookie_is_accepted() {
    for proof in [("sec-fetch-site", "same-origin"), ("origin", "http://dinotty.test:8999")] {
        let state = state("token", Ok("cookie text".into()));
        let session_id = state.sessions.create(None, None);
        let cookie = format!("{}={session_id}", session_cookie_name(8999));
        let response =
            get_clipboard(State(state), request(&[("cookie", cookie.as_str()), proof])).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_no_store(&response);
    }
}

#[tokio::test]
async fn oversized_and_unavailable_clipboards_are_generic_and_no_store() {
    let oversized = "x".repeat(MAX_CLIPBOARD_BYTES + 1);
    let response = get_clipboard(
        State(state("token", Ok(oversized))),
        request(&[("authorization", "Bearer token")]),
    )
    .await;
    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    assert_no_store(&response);
    let body = response_body(response).await;
    assert!(body.contains(r#""message":"clipboard too large""#), "{body}");

    let response = get_clipboard(
        State(state("token", Err(ClipboardError))),
        request(&[("authorization", "Bearer token")]),
    )
    .await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_no_store(&response);
    let body = response_body(response).await;
    assert!(body.contains(r#""message":"clipboard unavailable""#), "{body}");
}
