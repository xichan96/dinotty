use super::*;
use crate::settings::Settings;
use axum::extract::FromRef;
use axum::routing::any;
use axum::Router;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tower::ServiceExt;

#[test]
fn parses_id_and_remainder() {
    assert_eq!(parse_relay_path("/__srv/abc"), Some(("abc", "")));
    assert_eq!(parse_relay_path("/__srv/abc/"), Some(("abc", "")));
    assert_eq!(parse_relay_path("/__srv/abc/api/info"), Some(("abc", "api/info")));
    assert_eq!(parse_relay_path("/__srv/abc/ws/sync"), Some(("abc", "ws/sync")));
}

#[test]
fn rejects_paths_outside_the_prefix_or_without_an_id() {
    assert_eq!(parse_relay_path("/__srv"), None);
    assert_eq!(parse_relay_path("/__srv/"), None);
    assert_eq!(parse_relay_path("/preview/8999/api/info"), None);
    assert_eq!(parse_relay_path("/api/settings"), None);
    // A sibling that merely shares the prefix must not be relayed.
    assert_eq!(parse_relay_path("/__srvx/abc"), None);
}

// ── the gate ────────────────────────────────────────────────────────────

const HUB_TOKEN: &str = "hub-token";

fn roster() -> Vec<RemoteServer> {
    vec![RemoteServer {
        id: "abc".into(),
        name: "A".into(),
        url: "http://192.0.2.10:58901".into(),
        token: Some(SensitiveString::new("upstream-token".into())),
        ..RemoteServer::default()
    }]
}

fn request(method: &str, path: &str) -> Request {
    // A real local caller always sends a loopback `Host`; the gate now
    // requires it (see `is_local_request`), so the helper must too.
    Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, "127.0.0.1:8999")
        .body(Body::empty())
        .unwrap()
}

fn loopback() -> IpAddr {
    "127.0.0.1".parse().unwrap()
}

/// Run the gate as the handlers do, with a fixed roster and token.
fn gate(req: &Request, ip: IpAddr, rest: &str) -> Result<RemoteServer, Box<Response>> {
    let sessions = SessionStore::new(1);
    authorized_target(req, ip, &sessions, HUB_TOKEN, &roster(), "abc", rest)
}

#[test]
fn a_loopback_read_only_request_is_allowed() {
    let target = gate(&request("GET", "/__srv/abc/api/info"), loopback(), "api/info");
    assert_eq!(target.unwrap().url, "http://192.0.2.10:58901");
}

/// A same-host tunnel reaches the relay from 127.0.0.1 as well, but it comes
/// with a rewritten `Host` and forwarding headers. Without this check the
/// relay would replay the hub's stored upstream credentials for an
/// unauthenticated internet caller.
#[test]
fn a_same_host_tunnel_does_not_inherit_the_loopback_trust() {
    let req = Request::builder()
        .method("GET")
        .uri("/__srv/abc/api/info")
        .header(header::HOST, "abc.ngrok-free.app")
        .header("x-forwarded-for", "203.0.113.7")
        .body(Body::empty())
        .unwrap();
    let resp = gate(&req, loopback(), "api/info").unwrap_err();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
}

/// Either signal alone is enough: `tailscale serve` rewrites both, but a
/// bare `Host`-rewriting proxy or a header-adding proxy must each be caught.
#[test]
fn host_rewrite_or_forwarding_header_alone_disqualifies_loopback() {
    let host_only = Request::builder()
        .method("GET")
        .uri("/__srv/abc/api/info")
        .header(header::HOST, "noah.tailb26b2e.ts.net")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        gate(&host_only, loopback(), "api/info").unwrap_err().status(),
        StatusCode::UNAUTHORIZED
    );

    let header_only = Request::builder()
        .method("GET")
        .uri("/__srv/abc/api/info")
        .header(header::HOST, "127.0.0.1:8999")
        .header("x-forwarded-proto", "https")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        gate(&header_only, loopback(), "api/info").unwrap_err().status(),
        StatusCode::UNAUTHORIZED
    );
}

#[test]
fn an_id_outside_the_roster_is_a_404() {
    let sessions = SessionStore::new(1);
    let resp = authorized_target(
        &request("GET", "/__srv/nope/api/info"),
        loopback(),
        &sessions,
        HUB_TOKEN,
        &roster(),
        "nope",
        "api/info",
    )
    .unwrap_err();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}

/// The roster must not be enumerable by a caller that has not
/// authenticated: a known and an unknown id have to be indistinguishable,
/// so the auth failure must land before the lookup.
#[test]
fn an_unauthenticated_remote_caller_cannot_probe_the_roster() {
    let remote: IpAddr = "192.0.2.7".parse().unwrap();
    let sessions = SessionStore::new(1);
    let mut statuses = Vec::new();
    for id in ["abc", "nope"] {
        let req = request("GET", &format!("/__srv/{id}/api/info"));
        let resp = authorized_target(&req, remote, &sessions, HUB_TOKEN, &roster(), id, "api/info")
            .unwrap_err();
        statuses.push(resp.status());
    }
    assert_eq!(statuses, vec![StatusCode::UNAUTHORIZED, StatusCode::UNAUTHORIZED]);
}

#[test]
fn a_valid_bearer_token_authenticates_a_remote_caller() {
    let remote: IpAddr = "192.0.2.7".parse().unwrap();
    let req = Request::builder()
        .method("GET")
        .uri("/__srv/abc/api/info")
        .header(header::AUTHORIZATION, format!("Bearer {HUB_TOKEN}"))
        .body(Body::empty())
        .unwrap();
    assert!(gate(&req, remote, "api/info").is_ok());
}

#[test]
fn a_wrong_bearer_token_does_not_authenticate_a_remote_caller() {
    let remote: IpAddr = "192.0.2.7".parse().unwrap();
    let req = Request::builder()
        .method("GET")
        .uri("/__srv/abc/api/info")
        .header(header::AUTHORIZATION, "Bearer not-the-hub-token")
        .body(Body::empty())
        .unwrap();
    assert_eq!(gate(&req, remote, "api/info").unwrap_err().status(), StatusCode::UNAUTHORIZED);
}

/// A page the user merely has open must not be able to drive the relay,
/// loopback or not - the request is scriptable and the response readable.
#[test]
fn a_cross_site_browser_request_is_rejected() {
    let req = Request::builder()
        .method("GET")
        .uri("/__srv/abc/api/info")
        .header(header::HOST, "127.0.0.1:8999")
        .header(header::ORIGIN, "https://evil.example")
        .header("sec-fetch-site", "cross-site")
        .body(Body::empty())
        .unwrap();
    assert_eq!(gate(&req, loopback(), "api/info").unwrap_err().status(), StatusCode::FORBIDDEN);
}

/// The Tauri webview and localhost dev servers are cross-origin to the
/// embedded server by design, and `is_cross_site_browser_request` exempts
/// them by origin. If that exemption ever went away the desktop app would
/// lose the relay entirely, so pin it here.
#[test]
fn local_origins_are_not_cross_site() {
    for origin in ["tauri://localhost", "http://tauri.localhost", "http://localhost:5173"] {
        let req = Request::builder()
            .method("GET")
            .uri("/__srv/abc/api/info")
            .header(header::HOST, "127.0.0.1:8999")
            .header(header::ORIGIN, origin)
            .header("sec-fetch-site", "cross-site")
            .body(Body::empty())
            .unwrap();
        assert!(gate(&req, loopback(), "api/info").is_ok(), "{origin} must be exempt");
    }
}

#[test]
fn a_mutating_request_needs_the_csrf_header() {
    let bare = request("POST", "/__srv/abc/api/tabs");
    assert_eq!(gate(&bare, loopback(), "api/tabs").unwrap_err().status(), StatusCode::FORBIDDEN);
    assert_eq!(
        gate(&request("DELETE", "/__srv/abc/api/tabs/1"), loopback(), "api/tabs/1")
            .unwrap_err()
            .status(),
        StatusCode::FORBIDDEN
    );

    let signed = Request::builder()
        .method("POST")
        .uri("/__srv/abc/api/tabs")
        .header(header::HOST, "127.0.0.1:8999")
        .header(RELAY_CSRF_HEADER, "1")
        .body(Body::empty())
        .unwrap();
    assert!(gate(&signed, loopback(), "api/tabs").is_ok(), "a signed write must proceed");
}

#[test]
fn read_only_methods_need_no_csrf_header() {
    for method in ["GET", "HEAD", "OPTIONS"] {
        assert!(!needs_csrf_header(&Method::from_bytes(method.as_bytes()).unwrap()));
    }
    for method in ["POST", "PUT", "PATCH", "DELETE"] {
        assert!(needs_csrf_header(&Method::from_bytes(method.as_bytes()).unwrap()));
    }
}

#[test]
fn an_empty_csrf_header_does_not_count() {
    let req = Request::builder()
        .method("POST")
        .uri("/__srv/abc/api/tabs")
        .header(header::HOST, "127.0.0.1:8999")
        .header(RELAY_CSRF_HEADER, "")
        .body(Body::empty())
        .unwrap();
    assert_eq!(gate(&req, loopback(), "api/tabs").unwrap_err().status(), StatusCode::FORBIDDEN);
}

/// Relaying a login would set the upstream's cookie on the upstream's
/// origin while the page stays on the hub's: it looks like it worked and
/// leaves the user unauthenticated.
#[test]
fn hub_only_paths_are_never_relayed() {
    for rest in [
        "api/auth",
        "api/auth/",
        "api/auth/request-code",
        "api/auth/sessions",
        "api/token",
        "api/token/",
        "api/token/abc",
        "api/tokens",
        "api/tokens/abc",
        "api/auto-token",
        "api/token-configured",
    ] {
        let resp = gate(&request("GET", "/__srv/abc/x"), loopback(), rest).unwrap_err();
        assert_eq!(resp.status(), StatusCode::FORBIDDEN, "{rest} must not be relayed");
    }
    // …and the check must not swallow unrelated paths that share a prefix.
    for rest in ["api/info", "api/authentication", "api/tokenizer"] {
        assert!(!is_hub_only_path(rest), "{rest} is a normal relayed path");
    }
}

/// `Url::parse` collapses dot segments when it builds the upstream URL, so
/// judging the *raw* remainder let a caller spell its way around the
/// hub-only list and read the upstream's stored credential back out of
/// `/api/token`.
#[test]
fn a_dot_segment_cannot_smuggle_a_hub_only_path() {
    for rest in [
        "api/plugins/../../../api/token",
        "api/plugins/../../../api/tokens",
        "api/plugins/../../../api/auth",
        "api/plugins/%2e%2e/%2e%2e/%2e%2e/api/token",
        "api/../../api/token",
        "./api/token",
    ] {
        let resp = gate(&request("GET", "/__srv/abc/x"), loopback(), rest).unwrap_err();
        assert_eq!(resp.status(), StatusCode::FORBIDDEN, "{rest} must not be relayed");
    }
}

/// The gate resolves exactly as the request builder does, so a path that
/// normalizes back to something harmless stays relayable.
#[test]
fn resolving_does_not_reject_ordinary_paths() {
    assert_eq!(normalized_relay_path("api/info").unwrap(), "api/info");
    assert_eq!(normalized_relay_path("api/plugins/x/y").unwrap(), "api/plugins/x/y");
    assert_eq!(normalized_relay_path("api/plugins/../info").unwrap(), "api/info");
    assert_eq!(
        normalized_relay_path("api/plugins/%2e%2e/info").unwrap(),
        "api/info",
        "the encoded spelling of `..` is a `..` to the parser"
    );
}

// ── header handling ─────────────────────────────────────────────────────

#[test]
fn credentials_are_replaced_and_hop_by_hop_headers_dropped() {
    assert!(!should_forward_header("authorization"), "the caller's token is not the upstream's");
    assert!(!should_forward_header("content-length"), "the body is streamed, not measured");
    assert!(!should_forward_header(RELAY_CSRF_HEADER), "hub-internal signalling");
    // The hub's session cookie is scoped to the hub's origin. The upstream
    // is a different machine, so carrying it there would hand a credential
    // to a host that has no business seeing it - and the relay authenticates
    // with the roster token, so the upstream has no use for it anyway.
    assert!(!should_forward_header("cookie"), "the hub's session cookie must not leak");
    for h in [
        "host",
        "connection",
        "keep-alive",
        "te",
        "trailer",
        "transfer-encoding",
        "upgrade",
        "proxy-authenticate",
        "proxy-authorization",
        "origin",
        "sec-fetch-site",
    ] {
        assert!(!should_forward_header(h), "{h} must not reach the upstream");
    }
}

/// The strip has to stay surgical: the relay is otherwise transparent, and
/// an upstream that stopped receiving these would break in ways that look
/// unrelated to credential handling.
#[test]
fn ordinary_request_headers_still_reach_the_upstream() {
    for h in ["content-type", "accept", "user-agent", "x-requested-with"] {
        assert!(should_forward_header(h), "{h} must be forwarded");
    }
}

#[test]
fn the_upstream_origin_is_rebuilt_rather_than_trusted() {
    assert_eq!(upstream_origin("http://192.168.1.5:8999"), Some("http://192.168.1.5:8999".into()));
    // A stray path or trailing slash must not leak into the target.
    assert_eq!(upstream_origin("http://h:1/"), Some("http://h:1".into()));
    assert_eq!(upstream_origin("  http://h:1/base/  "), Some("http://h:1".into()));
    // Credentials in the url are dropped, not carried.
    assert_eq!(upstream_origin("http://user:pass@h:1"), Some("http://h:1".into()));
    for bad in ["ws://h:1", "file:///etc/passwd", "h:1", ""] {
        assert_eq!(upstream_origin(bad), None, "{bad} is not a usable origin");
    }
}

#[test]
fn websocket_urls_mirror_the_upstream_scheme() {
    assert_eq!(
        upstream_ws_url("http://h:8999", "ws/sync", None),
        Some("ws://h:8999/ws/sync".into())
    );
    assert_eq!(
        upstream_ws_url("https://h", "ws/sync", Some("a=1")),
        Some("wss://h/ws/sync?a=1".into())
    );
}

// ── through the router ──────────────────────────────────────────────────

/// A stand-in for the hosts' `AppState`: the dispatcher only needs these
/// three pieces, and building a whole `AppState` in a unit test would tie
/// this file to every subsystem it carries.
#[derive(Clone)]
struct TestState {
    settings: SettingsState,
    sessions: Arc<SessionStore>,
    token: Arc<tokio::sync::RwLock<String>>,
}

impl FromRef<TestState> for SettingsState {
    fn from_ref(state: &TestState) -> Self {
        state.settings.clone()
    }
}

impl FromRef<TestState> for Arc<SessionStore> {
    fn from_ref(state: &TestState) -> Self {
        state.sessions.clone()
    }
}

impl FromRef<TestState> for Arc<tokio::sync::RwLock<String>> {
    fn from_ref(state: &TestState) -> Self {
        state.token.clone()
    }
}

fn app(servers: Vec<RemoteServer>) -> Router {
    let settings = Settings { remote_servers: servers, ..Settings::default() };
    let state = TestState {
        settings: Arc::new(tokio::sync::RwLock::new(settings)),
        sessions: Arc::new(SessionStore::new(1)),
        token: Arc::new(tokio::sync::RwLock::new(HUB_TOKEN.to_string())),
    };
    Router::new()
        .route("/__srv/:id", any(relay_dispatch_handler))
        .route("/__srv/:id/", any(relay_dispatch_handler))
        .route("/__srv/:id/*rest", any(relay_dispatch_handler))
        .with_state(state)
}

/// `ConnectInfo` is normally inserted by `into_make_service_with_connect_info`;
/// without it the extractor rejects and every test would see a 500.
fn from_loopback(method: &str, path: &str) -> Request {
    let mut req = request(method, path);
    req.extensions_mut().insert(ConnectInfo("127.0.0.1:5000".parse::<SocketAddr>().unwrap()));
    req
}

async fn status_of(app: &Router, req: Request) -> StatusCode {
    app.clone().oneshot(req).await.unwrap().status()
}

#[tokio::test]
async fn every_relay_route_shape_reaches_the_gate() {
    for path in ["/__srv/abc", "/__srv/abc/", "/__srv/abc/api/info", "/__srv/abc/ws/sync"] {
        // The roster is empty, so an id can only fail the lookup - which
        // is exactly the proof that the request was dispatched, parsed
        // and gated rather than 404ed by axum's router.
        assert_eq!(
            status_of(&app(Vec::new()), from_loopback("GET", path)).await,
            StatusCode::NOT_FOUND,
            "{path} did not reach the relay dispatcher"
        );
    }
}

#[tokio::test]
async fn the_websocket_branch_runs_the_same_gate() {
    // The gate must reject before the upgrade is handed to
    // `proxy_websocket`, whose origin check is currently a stub.
    let cross_site = Request::builder()
        .method("GET")
        .uri("/__srv/abc/ws/sync")
        .header(header::HOST, "127.0.0.1:8999")
        .header(header::UPGRADE, "websocket")
        .header("connection", "Upgrade")
        .header(header::ORIGIN, "https://evil.example")
        .header("sec-fetch-site", "cross-site")
        .body(Body::empty())
        .unwrap();
    let mut cross_site = cross_site;
    cross_site
        .extensions_mut()
        .insert(ConnectInfo("127.0.0.1:5000".parse::<SocketAddr>().unwrap()));
    assert_eq!(status_of(&app(roster()), cross_site).await, StatusCode::FORBIDDEN);

    let unknown = from_loopback("GET", "/__srv/nope/ws/sync");
    let mut unknown = unknown;
    unknown.headers_mut().insert(header::UPGRADE, "websocket".parse().unwrap());
    assert_eq!(status_of(&app(roster()), unknown).await, StatusCode::NOT_FOUND);
}

/// The end-to-end case: `rest` becomes the upstream's path, the body
/// round-trips, and the upstream sees the roster's credential - not the
/// one the caller sent.
#[tokio::test]
async fn relays_to_the_roster_url_with_the_roster_token() {
    // Reports what actually arrived, so the assertions below are on the
    // upstream's view of the request rather than on the relay's intent.
    async fn echo(uri: axum::http::Uri, headers: HeaderMap) -> String {
        let auth =
            headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).unwrap_or("<none>");
        let csrf = headers.contains_key(RELAY_CSRF_HEADER);
        let cookie = headers.get(header::COOKIE).and_then(|v| v.to_str().ok()).unwrap_or("<none>");
        format!("{}|{auth}|csrf={csrf}|cookie={cookie}", uri)
    }

    // An ephemeral port, so this never collides with the user's running
    // server (8999) or with a sibling test agent.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let upstream = Router::new().route("/*rest", any(echo));
    tokio::spawn(async move {
        let _ = axum::serve(listener, upstream).await;
    });

    let servers = vec![RemoteServer {
        id: "abc".into(),
        name: "A".into(),
        url: format!("http://{addr}"),
        token: Some(SensitiveString::new("upstream-token".into())),
        ..RemoteServer::default()
    }];

    let req = Request::builder()
        .method("GET")
        .uri("/__srv/abc/api/echo?x=1")
        .header(header::HOST, "127.0.0.1:8999")
        .header(header::AUTHORIZATION, "Bearer hub-session-token")
        // The hub's own session cookie, which the upstream must never see.
        .header(header::COOKIE, "dinotty_sid=hub-session-secret")
        .body(Body::empty())
        .unwrap();
    let mut req = req;
    req.extensions_mut().insert(ConnectInfo("127.0.0.1:5000".parse::<SocketAddr>().unwrap()));

    let resp = app(servers.clone()).oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body = axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap();
    assert_eq!(
        String::from_utf8_lossy(&body),
        "/api/echo?x=1|Bearer upstream-token|csrf=false|cookie=<none>",
        "the upstream must see the roster credential and the relayed path, but not the cookie"
    );

    // An unauthenticated upstream gets no Authorization header at all.
    let anonymous = vec![RemoteServer { token: None, ..servers[0].clone() }];
    let req = from_loopback("GET", "/__srv/abc/api/echo");
    let resp = app(anonymous).oneshot(req).await.unwrap();
    let body = axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap();
    assert_eq!(String::from_utf8_lossy(&body), "/api/echo|<none>|csrf=false|cookie=<none>");
}

/// The WebSocket branch strips the cookie itself, before handing the
/// request to `proxy_websocket` - that function forwards `cookie` on
/// purpose for `/preview/`, so it cannot be the one to decide.
///
/// Driven over a real socket rather than through `oneshot`: `proxy_websocket`
/// only reaches its header handling from inside `on_upgrade`, and a bare
/// `oneshot` never performs the upgrade, so it would pass whether the cookie
/// was stripped or not. The upstream is a real handshake for the same
/// reason - this asserts on what the upstream *received*.
// `accept_hdr_async`'s callback returns the whole handshake `Response` in
// its `Err` arm, which is far wider than this test has any use for.
#[allow(clippy::result_large_err)]
#[tokio::test]
async fn the_websocket_branch_does_not_forward_the_hub_cookie() {
    let seen = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let recorded = Arc::clone(&seen);

    let upstream_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let upstream_addr = upstream_listener.local_addr().unwrap();
    tokio::spawn(async move {
        let Ok((stream, _)) = upstream_listener.accept().await else { return };
        let accepted = tokio_tungstenite::accept_hdr_async(stream, {
            let recorded = Arc::clone(&recorded);
            move |req: &tokio_tungstenite::tungstenite::handshake::server::Request,
                  resp: tokio_tungstenite::tungstenite::handshake::server::Response| {
                let cookie = req
                    .headers()
                    .get(header::COOKIE)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("<none>")
                    .to_string();
                recorded.lock().unwrap().push(cookie);
                Ok(resp)
            }
        })
        .await;
        if let Ok(mut ws) = accepted {
            // Hold the upgrade open briefly; the assertion is on the handshake.
            let _ = ws.close(None).await;
        }
    });

    // The relay itself, on a real listener so the upgrade can complete.
    let relay_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let relay_addr = relay_listener.local_addr().unwrap();
    let servers = vec![RemoteServer {
        id: "abc".into(),
        name: "A".into(),
        url: format!("http://{upstream_addr}"),
        token: Some(SensitiveString::new("upstream-token".into())),
        ..RemoteServer::default()
    }];
    tokio::spawn(async move {
        let _ = axum::serve(
            relay_listener,
            app(servers).into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await;
    });

    let mut req = format!("ws://{relay_addr}/__srv/abc/ws/sync").into_client_request().unwrap();
    req.headers_mut().insert(header::COOKIE, "dinotty_sid=hub-session-secret".parse().unwrap());

    // The handshake completing at all proves the relay connected upstream;
    // if the upstream refused, this errors or times out.
    let handshake = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        tokio_tungstenite::connect_async(req),
    )
    .await;

    for _ in 0..100 {
        if !seen.lock().unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let cookies = seen.lock().unwrap().clone();
    assert_eq!(
        cookies,
        vec!["<none>".to_string()],
        "the hub cookie reached the upstream (handshake: {handshake:?})"
    );
}
