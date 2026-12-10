//! Endpoint-level tests for the remote-server roster.
//!
//! The probe tests run a real upstream on `127.0.0.1:0`, so the OS picks a
//! free port and nothing can collide with a running dinotty instance.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use axum::http::{header, HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use serde::de::DeserializeOwned;
use serde_json::json;
use tokio::sync::RwLock;
use tokio::task::JoinHandle;

use crate::settings::{RemoteServer, SensitiveString, Settings, SettingsState};

mod get;
mod persistence;
mod probe_by_id;
mod probe_url;
mod put;

/// Isolates any test that reaches `save_settings` from the user's real config
/// directory. Named after this change so a stray directory is obvious.
const TEST_SUFFIX: &str = "-rsrv-be-endpoints-tests";

fn settings_state(servers: Vec<RemoteServer>) -> SettingsState {
    Arc::new(RwLock::new(Settings { remote_servers: servers, ..Settings::default() }))
}

fn stored_server(id: &str, token: Option<&str>, has_token: bool) -> RemoteServer {
    RemoteServer {
        id: id.to_string(),
        name: id.to_uppercase(),
        url: "http://192.168.1.5:58901".to_string(),
        token: token.map(|t| SensitiveString::new(t.to_string())),
        has_token,
        ..RemoteServer::default()
    }
}

/// Build an incoming roster straight from JSON, so "no `token` key" is
/// genuinely absent rather than `None` produced by a Rust constructor.
fn roster_from_json(raw: &str) -> Vec<RemoteServer> {
    serde_json::from_str(raw).unwrap()
}

async fn read_json<T: DeserializeOwned>(response: axum::response::Response) -> T {
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

fn token_of(state: &Settings, id: &str) -> Option<String> {
    state
        .remote_servers
        .iter()
        .find(|s| s.id == id)
        .and_then(|s| s.token.as_ref().map(|t| t.expose().to_string()))
}

struct Upstream {
    origin: String,
    info_hits: Arc<AtomicUsize>,
    info_auth: Arc<Mutex<Vec<String>>>,
    task: JoinHandle<()>,
}

impl Drop for Upstream {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn serve(app: Router) -> Upstream {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    Upstream {
        origin: format!("http://{addr}"),
        info_hits: Arc::new(AtomicUsize::new(0)),
        info_auth: Arc::new(Mutex::new(Vec::new())),
        task,
    }
}

/// A stand-in for a real dinotty server: the public `/api/token-configured`
/// answered from `configured`/`is_server_binary`, and an authenticated
/// `/api/info` that records whether it was called and with what credential.
async fn spawn_dinotty(
    configured: bool,
    is_server_binary: bool,
    info: serde_json::Value,
) -> Upstream {
    spawn_dinotty_guarded(configured, is_server_binary, info, None).await
}

/// The same upstream, but `/api/info` demands `required` and answers `401` when
/// the Bearer header does not match - which is what the real
/// `auth_middleware` does for a token it does not accept.
///
/// The guard is what makes the by-id tests meaningful: without it the fake
/// upstream ignored the credential entirely, so a probe that sent the *wrong*
/// token would still have "succeeded" and the security assertion would pass for
/// the wrong reason.
async fn spawn_dinotty_guarded(
    configured: bool,
    is_server_binary: bool,
    info: serde_json::Value,
    required: Option<&str>,
) -> Upstream {
    let info_hits = Arc::new(AtomicUsize::new(0));
    let info_auth = Arc::new(Mutex::new(Vec::new()));

    let recorded_hits = Arc::clone(&info_hits);
    let recorded_auth = Arc::clone(&info_auth);
    let required = required.map(str::to_string);
    let app = Router::new()
        .route(
            "/api/token-configured",
            get(move || async move {
                Json(json!({
                    "configured": configured,
                    "server_mode": is_server_binary,
                    "login_method": "token",
                }))
            }),
        )
        .route(
            "/api/info",
            get(move |headers: HeaderMap| {
                let hits = Arc::clone(&recorded_hits);
                let auth = Arc::clone(&recorded_auth);
                let info = info.clone();
                let required = required.clone();
                async move {
                    hits.fetch_add(1, Ordering::SeqCst);
                    let seen = headers
                        .get(header::AUTHORIZATION)
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or_default()
                        .to_string();
                    auth.lock().unwrap().push(seen.clone());
                    if let Some(required) = required {
                        if seen != format!("Bearer {required}") {
                            return (
                                StatusCode::UNAUTHORIZED,
                                Json(json!({"error": "unauthorized"})),
                            )
                                .into_response();
                        }
                    }
                    Json(info).into_response()
                }
            }),
        );

    let mut upstream = serve(app).await;
    upstream.info_hits = info_hits;
    upstream.info_auth = info_auth;
    upstream
}
