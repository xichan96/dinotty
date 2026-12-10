//! Handler-level tests for the auth routes: login dispatch, lockout, session
//! cookie lifecycle and the token/configured endpoints.

use super::super::handlers::{
    auto_token, check_auth, get_token, list_sessions, login, logout, request_code,
    revoke_other_sessions, revoke_session, token_configured, update_token, AuthHandlerState,
    LoginBody, RevokeSessionPath, UpdateTokenRequest,
};
use super::super::session::SessionStore;
use super::super::verification_code::{CodeStore, VerifyOutcome};
use super::super::*;
use axum::body::to_bytes;
use axum::extract::ConnectInfo;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::sync::RwLock;

use crate::audit::AuditLogger;
use crate::settings::{AuthConfig, Settings, SettingsState};
use crate::test_support::EnvGuard;

const PORT: u16 = 8999;

fn auth_config(login_method: &str) -> AuthConfig {
    AuthConfig { login_method: login_method.into(), ..AuthConfig::default() }
}

fn state_with(
    auth: AuthConfig,
    token: &str,
    local_access: bool,
    code_store: CodeStore,
) -> AuthHandlerState {
    let settings: SettingsState = Arc::new(RwLock::new(Settings { auth, ..Settings::default() }));
    AuthHandlerState {
        manager: Arc::new(crate::session::SessionManager::new()),
        settings,
        auth_token: Arc::new(RwLock::new(token.to_string())),
        port: PORT,
        local_access,
        sessions: Arc::new(SessionStore::new(7)),
        code_store: Arc::new(code_store),
        audit: Arc::new(AuditLogger::new()),
    }
}

fn connect(ip: &str) -> ConnectInfo<SocketAddr> {
    ConnectInfo(SocketAddr::new(ip.parse().unwrap(), 50_000))
}

fn local_headers() -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(header::HOST, HeaderValue::from_static("127.0.0.1:8999"));
    headers
}

fn cookie_headers(session_id: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(
        header::COOKIE,
        HeaderValue::from_str(&format!("dinotty_session_{PORT}={session_id}")).unwrap(),
    );
    headers
}

async fn body_json(response: Response) -> serde_json::Value {
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

fn set_cookie(response: &Response) -> &str {
    response.headers().get(header::SET_COOKIE).expect("session cookie").to_str().unwrap()
}

fn update_token_body(token: &str) -> UpdateTokenRequest {
    serde_json::from_value(serde_json::json!({ "token": token })).unwrap()
}

/// Run an async handler test with an isolated config dir so the audit logger
/// cannot append to the developer's real config.
fn run<F, Fut>(test: F)
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    let _env = EnvGuard::new(&["DINOTTY_CONFIG_DIR"]);
    let dir = tempfile::TempDir::new().unwrap();
    std::env::set_var("DINOTTY_CONFIG_DIR", dir.path());
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    runtime.block_on(async {
        test().await;
        // Let the audit task drain while the temp config dir is still in place.
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    });
}

#[test]
fn token_login_sets_an_http_only_session_cookie() {
    run(|| async {
        let state = state_with(auth_config("token"), "secret", false, CodeStore::new(300, 5));
        let response = login(
            axum::extract::State(state.clone()),
            connect("203.0.113.20"),
            HeaderMap::new(),
            Json(LoginBody::Token { token: "secret".into() }),
        )
        .await
        .into_response();

        assert_eq!(response.status(), StatusCode::OK);
        let cookie = set_cookie(&response);
        assert!(cookie.starts_with("dinotty_session_8999="), "{cookie}");
        assert!(cookie.contains("HttpOnly"));
        assert!(cookie.contains("SameSite=Lax"));
        assert!(cookie.contains("Path=/"));
        assert!(cookie.contains("Max-Age=604800"), "default TTL is 7 days: {cookie}");
        assert_eq!(state.sessions.list().len(), 1);
    });
}

#[test]
fn token_login_mismatch_is_401_and_recorded() {
    run(|| async {
        let client = "203.0.113.21";
        let state = state_with(auth_config("token"), "secret", false, CodeStore::new(300, 5));
        let response = login(
            axum::extract::State(state),
            connect(client),
            HeaderMap::new(),
            Json(LoginBody::Token { token: "wrong".into() }),
        )
        .await
        .into_response();

        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(body_json(response).await["error"]["code"], "unauthorized");
        assert_eq!(get_fail_count(client.parse().unwrap()), 1);
    });
}

#[test]
fn empty_token_login_is_400_and_not_counted_as_a_failure() {
    run(|| async {
        let client = "203.0.113.22";
        let state = state_with(auth_config("token"), "secret", false, CodeStore::new(300, 5));
        let response = login(
            axum::extract::State(state),
            connect(client),
            HeaderMap::new(),
            Json(LoginBody::Token { token: "   ".into() }),
        )
        .await
        .into_response();

        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(body_json(response).await["error"]["code"], "token_empty");
        assert_eq!(get_fail_count(client.parse().unwrap()), 0);
    });
}

#[test]
fn login_without_a_configured_token_is_400() {
    run(|| async {
        let state = state_with(auth_config("token"), "", false, CodeStore::new(300, 5));
        let response = login(
            axum::extract::State(state),
            connect("203.0.113.23"),
            HeaderMap::new(),
            Json(LoginBody::Token { token: "anything".into() }),
        )
        .await
        .into_response();

        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(body_json(response).await["error"]["code"], "no_token_configured");
    });
}

#[test]
fn body_that_does_not_match_the_login_method_is_401() {
    run(|| async {
        let client = "203.0.113.24";
        let state = state_with(auth_config("token"), "secret", false, CodeStore::new(300, 5));
        let response = login(
            axum::extract::State(state),
            connect(client),
            HeaderMap::new(),
            Json(LoginBody::Code { request_id: "rid".into(), code: "123456".into() }),
        )
        .await
        .into_response();

        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(body_json(response).await["error"]["code"], "login_method_mismatch");
        assert_eq!(get_fail_count(client.parse().unwrap()), 1);
    });
}

#[test]
fn locked_out_login_returns_429_with_retry_after() {
    run(|| async {
        let client = "203.0.113.25";
        let auth = AuthConfig {
            login_method: "token".into(),
            lockout_strategy: "ip".into(),
            lockout_max_failures: 1,
            lockout_secs: 60,
            ..AuthConfig::default()
        };
        let state = state_with(auth, "secret", false, CodeStore::new(300, 5));
        record_auth_failure(client.parse().unwrap(), 60);

        let response = login(
            axum::extract::State(state),
            connect(client),
            HeaderMap::new(),
            Json(LoginBody::Token { token: "secret".into() }),
        )
        .await
        .into_response();

        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
        assert!(response.headers().get(header::RETRY_AFTER).is_some());
        assert_eq!(response.headers().get(header::CACHE_CONTROL).unwrap(), "no-store");
    });
}

#[test]
fn verification_code_login_consumes_the_code_and_creates_a_session() {
    run(|| async {
        let state =
            state_with(auth_config("verification_code"), "secret", false, CodeStore::new(300, 5));
        let (request_id, code) = state.code_store.create("203.0.113.26".parse().unwrap()).unwrap();

        let response = login(
            axum::extract::State(state.clone()),
            connect("203.0.113.26"),
            HeaderMap::new(),
            Json(LoginBody::Code { request_id: request_id.clone(), code }),
        )
        .await
        .into_response();

        assert_eq!(response.status(), StatusCode::OK);
        assert!(set_cookie(&response).starts_with("dinotty_session_8999="));
        assert_eq!(state.sessions.list().len(), 1);

        // A replayed request id is rejected.
        let replay = login(
            axum::extract::State(state),
            connect("203.0.113.26"),
            HeaderMap::new(),
            Json(LoginBody::Code { request_id, code: "000000".into() }),
        )
        .await
        .into_response();
        assert_eq!(replay.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(body_json(replay).await["error"]["code"], "verification_code_used");
    });
}

#[test]
fn verification_code_errors_map_to_stable_codes() {
    run(|| async {
        let state =
            state_with(auth_config("verification_code"), "secret", false, CodeStore::new(300, 5));
        let missing = login(
            axum::extract::State(state.clone()),
            connect("203.0.113.27"),
            HeaderMap::new(),
            Json(LoginBody::Code { request_id: "nope".into(), code: "123456".into() }),
        )
        .await
        .into_response();
        assert_eq!(missing.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(body_json(missing).await["error"]["code"], "verification_code_not_found");

        let (request_id, _code) = state.code_store.create("203.0.113.27".parse().unwrap()).unwrap();
        let mismatch = login(
            axum::extract::State(state),
            connect("203.0.113.27"),
            HeaderMap::new(),
            Json(LoginBody::Code { request_id, code: "000000".into() }),
        )
        .await
        .into_response();
        assert_eq!(mismatch.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(body_json(mismatch).await["error"]["code"], "verification_code_mismatch");
    });
}

#[test]
fn request_code_returns_only_a_request_id() {
    run(|| async {
        let state =
            state_with(auth_config("verification_code"), "secret", false, CodeStore::new(300, 5));
        let response = request_code(
            axum::extract::State(state.clone()),
            connect("203.0.113.28"),
            HeaderMap::new(),
        )
        .await
        .into_response();

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers().get(header::CACHE_CONTROL).unwrap(), "no-store");
        let json = body_json(response).await;
        let request_id = json["request_id"].as_str().expect("request_id");
        assert_ne!(request_id, "");
        assert!(json.get("code").is_none(), "the code must not be in the response");
        // The request id is backed by a real entry.
        assert_eq!(state.code_store.verify(request_id, "000000"), VerifyOutcome::Mismatch);
    });
}

#[test]
fn request_code_is_rate_limited_per_ip() {
    run(|| async {
        let state =
            state_with(auth_config("verification_code"), "secret", false, CodeStore::new(300, 1));
        let first = request_code(
            axum::extract::State(state.clone()),
            connect("203.0.113.29"),
            HeaderMap::new(),
        )
        .await
        .into_response();
        assert_eq!(first.status(), StatusCode::OK);

        let second =
            request_code(axum::extract::State(state), connect("203.0.113.29"), HeaderMap::new())
                .await
                .into_response();
        assert_eq!(second.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(body_json(second).await["error"]["code"], "verification_code_rate_limited");
    });
}

#[test]
fn logout_revokes_the_session_and_clears_the_cookie() {
    run(|| async {
        let state = state_with(auth_config("token"), "secret", false, CodeStore::new(300, 5));
        let session_id = state.sessions.create(None, None);

        let response = logout(axum::extract::State(state.clone()), cookie_headers(&session_id))
            .await
            .into_response();

        assert_eq!(response.status(), StatusCode::OK);
        assert!(!state.sessions.validate(&session_id));
        assert!(state.sessions.list().is_empty());
        let cookie = set_cookie(&response);
        assert!(cookie.contains("Max-Age=0"), "{cookie}");
    });
}

#[test]
fn logout_without_a_cookie_still_succeeds() {
    run(|| async {
        let state = state_with(auth_config("token"), "secret", false, CodeStore::new(300, 5));
        let response = logout(axum::extract::State(state), HeaderMap::new()).await.into_response();
        assert_eq!(response.status(), StatusCode::OK);
        assert!(set_cookie(&response).contains("Max-Age=0"));
    });
}

#[test]
fn revoke_session_reports_whether_it_existed() {
    run(|| async {
        let state = state_with(auth_config("token"), "secret", false, CodeStore::new(300, 5));
        let session_id = state.sessions.create(None, None);

        let path = |id: String| {
            axum::extract::Path(
                serde_json::from_value::<RevokeSessionPath>(serde_json::json!({ "id": id }))
                    .unwrap(),
            )
        };

        let first = revoke_session(axum::extract::State(state.clone()), path(session_id))
            .await
            .into_response();
        assert_eq!(body_json(first).await["ok"], true);

        let again = revoke_session(axum::extract::State(state), path("missing".into()))
            .await
            .into_response();
        assert_eq!(body_json(again).await["ok"], false);
    });
}

#[test]
fn revoke_other_sessions_keeps_the_caller() {
    run(|| async {
        let state = state_with(auth_config("token"), "secret", false, CodeStore::new(300, 5));
        let caller = state.sessions.create(None, None);
        let other = state.sessions.create(None, None);

        let response =
            revoke_other_sessions(axum::extract::State(state.clone()), cookie_headers(&caller))
                .await
                .into_response();

        assert_eq!(response.status(), StatusCode::OK);
        assert!(state.sessions.validate(&caller));
        assert!(!state.sessions.validate(&other));
        assert_eq!(state.sessions.list().len(), 1);
    });
}

#[test]
fn token_configured_reports_local_access_only_for_a_genuine_local_request() {
    run(|| async {
        let state =
            state_with(auth_config("verification_code"), "secret", true, CodeStore::new(300, 5));

        let local = token_configured(
            axum::extract::State(state.clone()),
            connect("127.0.0.1"),
            local_headers(),
        )
        .await
        .into_response();
        assert_eq!(local.headers().get(header::CACHE_CONTROL).unwrap(), "no-store");
        let json = body_json(local).await;
        assert_eq!(json["configured"], true);
        assert_eq!(json["login_method"], "verification_code");
        assert_eq!(json["local_access"], true);

        // A forwarding header disqualifies the loopback shape.
        let mut forwarded = local_headers();
        forwarded.insert("x-forwarded-for", HeaderValue::from_static("203.0.113.30"));
        let tunnel = token_configured(axum::extract::State(state), connect("127.0.0.1"), forwarded)
            .await
            .into_response();
        assert_eq!(body_json(tunnel).await["local_access"], false);
    });
}

#[test]
fn token_configured_reports_not_configured_for_an_empty_token() {
    run(|| async {
        let state = state_with(auth_config("token"), "", false, CodeStore::new(300, 5));
        let response = token_configured(
            axum::extract::State(state),
            connect("203.0.113.31"),
            HeaderMap::new(),
        )
        .await
        .into_response();
        let json = body_json(response).await;
        assert_eq!(json["configured"], false);
        assert_eq!(json["local_access"], false);
        assert_eq!(json["login_method"], "token");
    });
}

#[test]
fn auto_token_is_gated_by_the_server_feature_and_locality() {
    run(|| async {
        let state = state_with(auth_config("token"), "secret", false, CodeStore::new(300, 5));

        let local =
            auto_token(axum::extract::State(state.clone()), connect("127.0.0.1"), local_headers())
                .await
                .into_response();

        if cfg!(feature = "server") {
            assert_eq!(local.status(), StatusCode::NOT_FOUND);
            assert_eq!(body_json(local).await["error"]["code"], "not_available");
        } else {
            assert_eq!(local.status(), StatusCode::OK);
            assert_eq!(body_json(local).await["token"], "secret");
        }

        // A remote peer never gets the token. In server mode the endpoint is
        // disabled outright, so the gate is a 404 either way.
        let remote =
            auto_token(axum::extract::State(state), connect("203.0.113.32"), local_headers())
                .await
                .into_response();
        if cfg!(feature = "server") {
            assert_eq!(remote.status(), StatusCode::NOT_FOUND);
            assert_eq!(body_json(remote).await["error"]["code"], "not_available");
        } else {
            assert_eq!(remote.status(), StatusCode::FORBIDDEN);
            assert_eq!(body_json(remote).await["error"]["code"], "auto_token_local_only");
        }
    });
}

#[test]
fn update_token_rejects_empty_values() {
    run(|| async {
        let state = state_with(auth_config("token"), "secret", false, CodeStore::new(300, 5));
        let response = update_token(axum::extract::State(state), Json(update_token_body("   ")))
            .await
            .into_response();

        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(body_json(response).await["error"]["code"], "token_empty");
    });
}

#[test]
fn update_token_replaces_the_token_and_revokes_sessions() {
    run(|| async {
        let state = state_with(auth_config("token"), "old", false, CodeStore::new(300, 5));
        let session_id = state.sessions.create(None, None);

        let response = update_token(
            axum::extract::State(state.clone()),
            Json(update_token_body("  new-token  ")),
        )
        .await
        .into_response();

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(*state.auth_token.read().await, "new-token");
        assert!(!state.sessions.validate(&session_id));
        assert!(state.sessions.list().is_empty());
    });
}

#[test]
fn list_sessions_and_token_endpoints_answer() {
    run(|| async {
        let state = state_with(auth_config("token"), "secret", false, CodeStore::new(300, 5));
        let session_id =
            state.sessions.create(Some("127.0.0.1".parse().unwrap()), Some("ua".into()));

        let list = list_sessions(axum::extract::State(state.clone())).await.into_response();
        let json = body_json(list).await;
        let sessions = json["sessions"].as_array().expect("sessions array");
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0]["id"].as_str(), Some(session_id.as_str()));

        let token = get_token(axum::extract::State(state.clone())).await.into_response();
        assert_eq!(body_json(token).await["token"], "secret");

        assert_eq!(
            check_auth(axum::extract::State(state)).await.into_response().status(),
            StatusCode::OK
        );
    });
}
