use super::super::origin::FORWARDING_HEADERS;
use super::super::*;
use axum::http::HeaderMap;

// ── relay path early return ─────────────────────────────────────

/// The hub relay owns its own gate (roster membership, the `X-Dinotty-Relay`
/// CSRF header, upstream token injection), so `auth_middleware` must pass
/// `/__srv/*` through untouched. If this early return is ever dropped, every
/// relayed request from a non-whitelisted peer becomes a 403 *before* the
/// relay can apply its stricter-but-different rules, and browser mode breaks
/// outright because the session cookie belongs to the hub, not the upstream.
///
/// The `/preview/` precedent has the same shape, so both are asserted here.
#[tokio::test]
async fn relay_and_preview_paths_bypass_the_global_auth_gate() {
    use axum::{body::Body, middleware, routing::any, Router};
    use std::sync::Arc;
    use tower::ServiceExt;

    async fn assert_reaches_inner(path: &str) {
        let settings: crate::settings::SettingsState =
            Arc::new(tokio::sync::RwLock::new(crate::settings::Settings::default()));
        let sessions = SessionStore::new(30);
        // A non-empty token is what arms the gate; an empty one makes the whole
        // middleware a no-op and would make this test pass vacuously.
        let token = "configured-token";
        let settings_for_layer = settings.clone();
        let app = Router::new()
            .route("/__srv/:id/*rest", any(|| async { "reached the relay" }))
            .route("/preview/:port/*path", any(|| async { "reached the proxy" }))
            .layer(middleware::from_fn(move |req, next| {
                let settings = settings_for_layer.clone();
                let sessions = sessions.clone();
                async move {
                    auth_middleware(
                        req,
                        next,
                        token,
                        &settings,
                        &sessions,
                        "203.0.113.9".parse().unwrap(),
                        8999,
                        false,
                    )
                    .await
                }
            }));

        let resp = app
            .oneshot(axum::http::Request::builder().uri(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::OK,
            "{path} was stopped by the global auth gate instead of reaching its handler"
        );
    }

    assert_reaches_inner("/__srv/abc/api/info").await;
    assert_reaches_inner("/__srv/abc/ws/sync").await;
    assert_reaches_inner("/preview/8999/api/info").await;
}

/// Guard the guard: an unrelated `/api/` path from the same non-whitelisted
/// peer must still be rejected, so the test above cannot pass because the
/// middleware turned into a no-op.
#[tokio::test]
async fn a_plain_api_path_is_still_gated_from_a_non_whitelisted_peer() {
    use axum::{body::Body, middleware, routing::any, Router};
    use std::sync::Arc;
    use tower::ServiceExt;

    let settings: crate::settings::SettingsState =
        Arc::new(tokio::sync::RwLock::new(crate::settings::Settings::default()));
    let sessions = SessionStore::new(30);
    let settings_for_layer = settings.clone();
    let app = Router::new().route("/api/settings", any(|| async { "reached settings" })).layer(
        middleware::from_fn(move |req, next| {
            let settings = settings_for_layer.clone();
            let sessions = sessions.clone();
            async move {
                auth_middleware(
                    req,
                    next,
                    "configured-token",
                    &settings,
                    &sessions,
                    "203.0.113.9".parse().unwrap(),
                    8999,
                    false,
                )
                .await
            }
        }),
    );

    let resp = app
        .oneshot(axum::http::Request::builder().uri("/api/settings").body(Body::empty()).unwrap())
        .await
        .unwrap();
    // 401 (`UNAUTHORIZED`, no session and no Bearer), not 403 - 403 is the
    // separate cross-site-from-a-whitelisted-peer branch.
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
}

// ── is_local_request (loopback whitelist hardening) ────────────
//
// The peer address is 127.0.0.1 for every same-host forwarder, so the loopback
// whitelist bypass must not be decided by the peer alone. These cases mirror
// what was measured on the wire: `tailscale serve` forwards
// `host: <node>.ts.net` plus `x-forwarded-for/-host/-proto`; cloudflared and
// ngrok add the same family of headers.

fn hdr(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
    use axum::http::HeaderValue;
    let mut h = HeaderMap::new();
    for (k, v) in pairs {
        h.insert(*k, HeaderValue::from_str(v).unwrap());
    }
    h
}

fn loopback_ip() -> IpAddr {
    "127.0.0.1".parse().unwrap()
}

#[test]
fn local_request_accepts_every_share_of_a_genuine_local_caller() {
    // Desktop app webview and a local browser: Host is a loopback authority.
    assert!(is_local_request(&hdr(&[("host", "127.0.0.1:8999")]), loopback_ip()));
    assert!(is_local_request(&hdr(&[("host", "localhost:8999")]), loopback_ip()));
    assert!(is_local_request(&hdr(&[("host", "LOCALHOST")]), loopback_ip()));
    assert!(is_local_request(&hdr(&[("host", "[::1]:8999")]), loopback_ip()));
    assert!(is_local_request(&hdr(&[("host", "app.localhost:8999")]), loopback_ip()));
}

#[test]
fn local_request_rejects_the_tunnel_shapes_measured_on_the_wire() {
    // tailscale serve / cloudflared / ngrok rewrite Host to the public name.
    assert!(!is_local_request(&hdr(&[("host", "noah.tailb26b2e.ts.net")]), loopback_ip()));
    assert!(!is_local_request(&hdr(&[("host", "abc.ngrok-free.app")]), loopback_ip()));

    // Forwarding headers are enough on their own, even with a loopback Host:
    // the proxy writes them after receiving the request, so a remote caller
    // cannot strip them.
    for name in FORWARDING_HEADERS {
        assert!(
            !is_local_request(
                &hdr(&[("host", "127.0.0.1:8999"), (name, "203.0.113.7")]),
                loopback_ip()
            ),
            "header {name} must disqualify the loopback bypass"
        );
    }
}

#[test]
fn local_request_rejects_missing_host_and_non_loopback_peers() {
    // No Host (HTTP/1.0 clients) cannot be proven local.
    assert!(!is_local_request(&hdr(&[]), loopback_ip()));
    assert!(!is_local_request(&hdr(&[("host", "")]), loopback_ip()));
    // A loopback Host claimed by a remote peer is still remote.
    assert!(!is_local_request(&hdr(&[("host", "127.0.0.1:8999")]), "203.0.113.9".parse().unwrap()));
}

/// The bypass must still work for the two callers it exists for, and must not
/// hand a tunnel the settings API, the auto-token endpoint or a PTY.
#[tokio::test]
async fn loopback_whitelist_is_bypassed_locally_but_not_through_a_tunnel() {
    use axum::{body::Body, middleware, routing::any, Router};
    use std::sync::Arc;
    use tower::ServiceExt;

    async fn status(
        whitelist: Vec<String>,
        peer: &str,
        pairs: &[(&'static str, &'static str)],
    ) -> StatusCode {
        let settings = crate::settings::Settings {
            ip_whitelist: whitelist,
            ..crate::settings::Settings::default()
        };
        let settings: crate::settings::SettingsState = Arc::new(tokio::sync::RwLock::new(settings));
        let sessions = SessionStore::new(30);
        let settings_for_layer = settings.clone();
        let peer_ip: IpAddr = peer.parse().unwrap();
        let app = Router::new().route("/api/settings", any(|| async { "reached" })).layer(
            middleware::from_fn(move |req, next| {
                let settings = settings_for_layer.clone();
                let sessions = sessions.clone();
                async move {
                    auth_middleware(
                        req,
                        next,
                        "configured-token",
                        &settings,
                        &sessions,
                        peer_ip,
                        8999,
                        false,
                    )
                    .await
                }
            }),
        );

        let mut builder = axum::http::Request::builder().uri("/api/settings");
        for (k, v) in pairs {
            builder = builder.header(*k, *v);
        }
        app.oneshot(builder.body(Body::empty()).unwrap()).await.unwrap().status()
    }

    let loopback = vec!["127.0.0.1".to_string(), "::1".to_string()];

    // Unchanged: the local browser and the desktop webview keep zero-config access.
    assert_eq!(
        status(loopback.clone(), "127.0.0.1", &[("host", "127.0.0.1:8999")]).await,
        StatusCode::OK
    );

    // The bug: a tunnel arrives from 127.0.0.1 as well.
    assert_eq!(
        status(
            loopback.clone(),
            "127.0.0.1",
            &[("host", "abc.ngrok-free.app"), ("x-forwarded-for", "203.0.113.7")]
        )
        .await,
        StatusCode::UNAUTHORIZED,
        "tunnel-shaped request must fall back to credentials"
    );
    // Host rewrite alone is enough to disqualify; no forwarding header needed.
    assert_eq!(
        status(loopback.clone(), "127.0.0.1", &[("host", "noah.tailb26b2e.ts.net")]).await,
        StatusCode::UNAUTHORIZED
    );
    // Forwarding header alone is enough too.
    assert_eq!(
        status(
            loopback.clone(),
            "127.0.0.1",
            &[("host", "127.0.0.1:8999"), ("x-forwarded-proto", "https")]
        )
        .await,
        StatusCode::UNAUTHORIZED
    );

    // A real credential still works through the tunnel: the refusal is a
    // fallback to auth, not a hard 403 that would lock the owner out.
    assert_eq!(
        status(
            loopback,
            "127.0.0.1",
            &[
                ("host", "abc.ngrok-free.app"),
                ("x-forwarded-for", "203.0.113.7"),
                ("authorization", "Bearer configured-token"),
            ]
        )
        .await,
        StatusCode::OK
    );

    // Non-loopback whitelist entries keep their unconditional meaning: the user
    // opted into trusting that network.
    assert_eq!(
        status(vec!["192.168.0.0/16".to_string()], "192.168.1.20", &[("host", "192.168.1.5:8999")])
            .await,
        StatusCode::OK
    );
}

/// A loopback-bound server is local-only, so local requests need no token.
/// A network-reachable bind never gets this bypass.
#[tokio::test]
async fn loopback_bound_server_allows_local_requests_without_a_token() {
    use axum::{body::Body, middleware, routing::any, Router};
    use std::sync::Arc;
    use tower::ServiceExt;

    async fn status(
        token: &'static str,
        local_access: bool,
        peer: &str,
        pairs: &[(&'static str, &'static str)],
    ) -> StatusCode {
        let settings: crate::settings::SettingsState =
            Arc::new(tokio::sync::RwLock::new(crate::settings::Settings {
                ip_whitelist: vec![],
                ..crate::settings::Settings::default()
            }));
        let sessions = SessionStore::new(30);
        let settings_for_layer = settings.clone();
        let peer_ip: IpAddr = peer.parse().unwrap();
        let app = Router::new().route("/api/settings", any(|| async { "reached" })).layer(
            middleware::from_fn(move |req, next| {
                let settings = settings_for_layer.clone();
                let sessions = sessions.clone();
                async move {
                    auth_middleware(
                        req,
                        next,
                        token,
                        &settings,
                        &sessions,
                        peer_ip,
                        8999,
                        local_access,
                    )
                    .await
                }
            }),
        );
        let mut builder = axum::http::Request::builder().uri("/api/settings");
        for (k, v) in pairs {
            builder = builder.header(*k, *v);
        }
        app.oneshot(builder.body(Body::empty()).unwrap()).await.unwrap().status()
    }

    // Loopback bind + no token: the local browser just works.
    assert_eq!(status("", true, "127.0.0.1", &[("host", "127.0.0.1:8999")]).await, StatusCode::OK);
    // Loopback bind + configured token: local still needs no token.
    assert_eq!(
        status("configured-token", true, "127.0.0.1", &[("host", "127.0.0.1:8999")]).await,
        StatusCode::OK
    );
    // A non-local peer is rejected even on a loopback bind (ssh -L shape).
    assert_eq!(
        status("", true, "203.0.113.9", &[("host", "127.0.0.1:8999")]).await,
        StatusCode::FORBIDDEN
    );
    // A Host-rewriting forwarder falls back to credentials.
    assert_eq!(
        status("", true, "127.0.0.1", &[("host", "abc.ngrok-free.app")]).await,
        StatusCode::FORBIDDEN
    );
    // Cross-site browser requests from a local page are rejected.
    assert_eq!(
        status(
            "",
            true,
            "127.0.0.1",
            &[("host", "127.0.0.1:8999"), ("origin", "https://evil.example")]
        )
        .await,
        StatusCode::FORBIDDEN
    );
    // Network bind: a loopback peer still authenticates.
    assert_eq!(
        status("", false, "127.0.0.1", &[("host", "127.0.0.1:8999")]).await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        status(
            "configured-token",
            false,
            "127.0.0.1",
            &[("host", "127.0.0.1:8999"), ("authorization", "Bearer configured-token")]
        )
        .await,
        StatusCode::OK
    );
}
