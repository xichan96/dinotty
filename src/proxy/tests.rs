use super::{
    encode_preview_target, is_valid_proxy_host, normalize_mount_prefix, parse_preview_path,
    relay_prefix, same_origin_headers, should_forward_header,
};

/// The regression this file exists for. A dev server that guards its API
/// with `Origin.host === Host.host` 403s every proxied request if the
/// browser's `Origin` survives, because dropping `host` makes reqwest set
/// `Host` to the upstream authority. The failure is silent from dinotty's
/// side — it just relays the upstream's 403 — so nothing else would catch a
/// refactor that put `origin` back in the pass-through set.
#[test]
fn browser_origin_is_never_forwarded() {
    assert!(!should_forward_header("origin"));
}

/// `Sec-Fetch-Site: cross-site` is an *independent* rejection path: an
/// upstream can refuse on it with no `Origin` present at all. A browser
/// reaching dinotty over a tunnel labels the preview iframe's requests
/// `cross-site`, which describes browser→dinotty and is a false positive
/// for the proxy→upstream hop.
#[test]
fn fetch_metadata_describes_the_browser_hop_and_is_dropped() {
    for h in ["sec-fetch-site", "sec-fetch-mode", "sec-fetch-dest", "sec-fetch-user"] {
        assert!(!should_forward_header(h), "{h} must not leak to the upstream");
    }
}

#[test]
fn hop_by_hop_headers_are_dropped() {
    for h in ["host", "connection", "upgrade", "accept-encoding"] {
        assert!(!should_forward_header(h), "{h} describes this connection, not the upstream");
    }
}

/// The mount prefix describes how the *caller's* proxy exposes Dinotty;
/// the previewed app has no use for it and must not see it.
#[test]
fn mount_prefix_headers_are_dropped() {
    for h in ["x-dinotty-relay-prefix", "x-forwarded-prefix"] {
        assert!(!should_forward_header(h), "{h} must not leak to the upstream");
    }
}

/// `/preview/*` is exempt from `auth_middleware` and applies its own gate.
/// A same-host tunnel must not inherit the loopback trust, or the preview
/// proxy becomes an unauthenticated server-side fetch (SSRF into
/// localhost/LAN) for anyone who can reach the tunnel URL.
#[test]
fn a_tunnel_is_not_granted_the_loopback_preview_trust() {
    use super::check_preview_auth;
    use crate::auth::session::SessionStore;
    use axum::body::Body;
    use axum::extract::Request;
    use axum::http::{header, StatusCode};

    let sessions = SessionStore::new(1);
    let loopback = "127.0.0.1".parse().unwrap();
    let uri = "/preview/abc/http://127.0.0.1:5173/";

    let local = Request::builder()
        .uri(uri)
        .header(header::HOST, "127.0.0.1:8999")
        .body(Body::empty())
        .unwrap();
    assert!(
        check_preview_auth(&local, loopback, true, &sessions, "token").is_none(),
        "a genuine local request keeps zero-config preview access"
    );

    for (host, forwarded_for) in
        [("abc.ngrok-free.app", None), ("127.0.0.1:8999", Some("203.0.113.7"))]
    {
        let mut builder = Request::builder().uri(uri).header(header::HOST, host);
        if let Some(xff) = forwarded_for {
            builder = builder.header("x-forwarded-for", xff);
        }
        let req = builder.body(Body::empty()).unwrap();
        let resp = check_preview_auth(&req, loopback, true, &sessions, "token")
            .expect("tunnel-shaped preview request must be rejected");
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    }
}

/// The rewrite must stay surgical. If credentials or `Sec-WebSocket-*`
/// stopped flowing, previews of authenticated dev servers would break in a
/// way that looks unrelated to this code.
#[test]
fn credentials_and_content_headers_still_reach_upstream() {
    for h in [
        "cookie",
        "authorization",
        "content-type",
        "content-length",
        "accept",
        "user-agent",
        "referer",
        "sec-websocket-key",
        "sec-websocket-protocol",
        "x-requested-with",
    ] {
        assert!(should_forward_header(h), "{h} must be forwarded");
    }
}

/// The two headers are only useful if they agree; a fence compares them to
/// each other. `Host` is whatever reqwest derives from the target URL's
/// authority, so `Origin` must be built from that same authority.
#[test]
fn injected_origin_matches_the_upstream_authority() {
    // 203.0.113.0/24 is RFC 5737 documentation space.
    let headers = same_origin_headers("http", "203.0.113.7", 5173);
    assert_eq!(headers[0], ("origin", "http://203.0.113.7:5173".to_string()));
    assert_eq!(headers[1], ("sec-fetch-site", "same-origin".to_string()));
}

/// The port is always explicit, including for 80/443. Omitting it would
/// make `Origin` and `Host` disagree as strings even when they name the
/// same authority, and the fence is a string comparison.
#[test]
fn injected_origin_keeps_the_port_explicit() {
    assert_eq!(same_origin_headers("http", "127.0.0.1", 8080)[0].1, "http://127.0.0.1:8080");
    assert!(same_origin_headers("http", "localhost", 3000)[0].1.ends_with(":3000"));
    assert_eq!(same_origin_headers("https", "10.1.2.3", 443)[0].1, "https://10.1.2.3:443");
}

/// Header names arrive lowercased from `HeaderMap`, but a match arm is an
/// exact comparison — pin that assumption so a future caller passing raw
/// bytes cannot silently bypass the filter.
#[test]
fn unrelated_headers_are_unaffected() {
    assert!(should_forward_header("x-sec-fetch-site"), "only a prefix match should apply");
    assert!(should_forward_header("origination-id"), "substring of `origin` is not `origin`");
}

fn parts(after: &str) -> Option<(String, String, u16, String, String)> {
    parse_preview_path(after).map(|t| (t.scheme, t.host, t.port, t.prefix, t.path))
}

/// The canonical form keeps the whole origin in one opaque segment and
/// leaves the upstream path alone, so a multi-segment app route cannot be
/// mistaken for host/port segments.
#[test]
fn canonical_preview_paths_use_the_encoded_origin() {
    let seg = encode_preview_target("http", "10.70.11.20", 8089);
    let after = format!("{seg}/slaves/04403aa6fc000a00/workflow-manage");
    assert_eq!(
        parts(&after),
        Some((
            "http".into(),
            "10.70.11.20".into(),
            8089,
            format!("/preview/{seg}"),
            "/slaves/04403aa6fc000a00/workflow-manage".into()
        ))
    );
}

#[test]
fn decoded_origin_keeps_tls_and_root_paths() {
    let seg = encode_preview_target("https", "intranet.example.test", 8443);
    assert_eq!(
        parts(&format!("{seg}/")),
        Some((
            "https".into(),
            "intranet.example.test".into(),
            8443,
            format!("/preview/{seg}"),
            "/".into()
        ))
    );
    let root = encode_preview_target("https", "intranet.example.test", 443);
    assert_eq!(parts(&root).map(|p| (p.0, p.4)), Some(("https".into(), "/".into())));
}

/// The readable legacy forms stay accepted so saved links keep working.
#[test]
fn legacy_preview_paths_still_parse() {
    assert_eq!(
        parts("http/172.25.26.252/80/index.html"),
        Some((
            "http".into(),
            "172.25.26.252".into(),
            80,
            "/preview/http/172.25.26.252/80".into(),
            "/index.html".into()
        ))
    );
    assert_eq!(
        parts("http/8080/x"),
        Some((
            "http".into(),
            "127.0.0.1".into(),
            8080,
            "/preview/http/127.0.0.1/8080".into(),
            "/x".into()
        ))
    );
    assert_eq!(
        parts("172.25.26.252/80/app"),
        Some((
            "http".into(),
            "172.25.26.252".into(),
            80,
            "/preview/172.25.26.252/80".into(),
            "/app".into()
        ))
    );
    assert_eq!(
        parts("5173/"),
        Some(("http".into(), "127.0.0.1".into(), 5173, "/preview/5173".into(), "/".into()))
    );
}

/// A segment that merely happens to be valid base64 must fall through to
/// the legacy parser instead of being decoded into a bogus origin.
#[test]
fn non_origin_base64_falls_back_to_legacy() {
    assert_eq!(
        parts("aGVsbG8/80/x").map(|p| (p.1, p.2, p.4)),
        Some(("aGVsbG8".into(), 80, "/x".into()))
    );
}

/// The relay prefix is appended in front of the canonical prefix and is
/// rejected unless it is exactly one safe id segment.
#[test]
fn relay_prefix_is_validated() {
    use axum::http::HeaderMap;
    let mut headers = HeaderMap::new();
    assert_eq!(relay_prefix(&headers), "");
    headers.insert("x-dinotty-relay-prefix", "/__srv/abc-1".parse().unwrap());
    assert_eq!(relay_prefix(&headers), "/__srv/abc-1");
    headers.insert("x-dinotty-relay-prefix", "/__srv/a/b".parse().unwrap());
    assert_eq!(relay_prefix(&headers), "");
    headers.insert("x-dinotty-relay-prefix", "/evil".parse().unwrap());
    assert_eq!(relay_prefix(&headers), "");
}

/// A path-mounting reverse proxy (Dojo's `/apps/<slug>`) sets
/// `x-forwarded-prefix`; the preview's own URLs must carry it back or they
/// resolve against the parent's root and escape the mount.
#[test]
fn forwarded_prefix_is_accepted_as_mount_prefix() {
    use axum::http::HeaderMap;
    let mut headers = HeaderMap::new();
    headers.insert("x-forwarded-prefix", "/apps/macmini".parse().unwrap());
    assert_eq!(relay_prefix(&headers), "/apps/macmini");

    headers.insert("x-forwarded-prefix", "/apps/macmini/".parse().unwrap());
    assert_eq!(relay_prefix(&headers), "/apps/macmini");

    // Missing leading slash is tolerated for proxies that emit it bare.
    headers.insert("x-forwarded-prefix", "apps/terminal".parse().unwrap());
    assert_eq!(relay_prefix(&headers), "/apps/terminal");
}

/// The mount prefix is interpolated into a `<base href>` and an inline
/// script, so anything that could break out of a path context is refused.
#[test]
fn forwarded_prefix_rejects_unsafe_values() {
    let bad = [
        "/apps/\"><script>",
        "/apps/a b",
        "/../etc",
        "http://evil.com/x",
        "//evil.com",
        "/apps//double",
        "",
    ];
    for value in bad {
        assert_eq!(normalize_mount_prefix(value), "", "value {value:?} must be rejected");
    }
}

/// The hub's own header wins over a generic one: a remote server reached
/// through the relay must keep `/__srv/<id>` so its preview stays routed
/// to *that* server, not to the hub.
#[test]
fn relay_header_takes_precedence() {
    use axum::http::HeaderMap;
    let mut headers = HeaderMap::new();
    headers.insert("x-dinotty-relay-prefix", "/__srv/abc-1".parse().unwrap());
    headers.insert("x-forwarded-prefix", "/apps/macmini".parse().unwrap());
    assert_eq!(relay_prefix(&headers), "/__srv/abc-1");
}

/// An IPv6 literal arrives bracketed from `Url::host_str()`. It is a valid
/// target, while a `host:port` string must still be rejected.
#[test]
fn ipv6_literals_are_valid_hosts_but_ports_are_not() {
    assert!(is_valid_proxy_host("[::1]"));
    assert!(is_valid_proxy_host("[2001:db8::1]"));
    assert!(!is_valid_proxy_host("[::1]:8080"));
    assert!(!is_valid_proxy_host("10.0.0.5:8080"));
}

/// `</script>` in a path must not be able to close the injected block.
#[test]
fn js_literal_escapes_html_sensitive_characters() {
    assert_eq!(super::js_literal("</script>"), "\"\\u003c/script\\u003e\"");
    assert_eq!(super::js_literal("a\"b\\c"), "\"a\\\"b\\\\c\"");
}
