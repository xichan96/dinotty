use super::super::origin::{is_ip_whitelisted, matches_cidr, matches_wildcard};
use super::super::*;
use axum::body::Body;
use axum::http::HeaderMap;

// ── constant_time_eq ────────────────────────────────────────────

#[test]
fn constant_time_eq_equal_strings() {
    assert!(constant_time_eq("hello", "hello"));
}

#[test]
fn constant_time_eq_different_strings() {
    assert!(!constant_time_eq("hello", "world"));
}

#[test]
fn constant_time_eq_different_lengths() {
    assert!(!constant_time_eq("short", "longer string"));
}

#[test]
fn constant_time_eq_empty_strings() {
    assert!(constant_time_eq("", ""));
}

#[test]
fn constant_time_eq_single_char_diff() {
    assert!(!constant_time_eq("abc", "abd"));
}

// ── matches_wildcard ────────────────────────────────────────────

#[test]
fn wildcard_exact_match() {
    let ip: IpAddr = "192.168.1.100".parse().unwrap();
    assert!(matches_wildcard(ip, "192.168.1.100"));
}

#[test]
fn wildcard_star_matches_any_octet() {
    let ip: IpAddr = "192.168.1.42".parse().unwrap();
    assert!(matches_wildcard(ip, "192.168.*.*"));
}

#[test]
fn wildcard_star_last_octet() {
    let ip: IpAddr = "10.0.0.255".parse().unwrap();
    assert!(matches_wildcard(ip, "10.0.0.*"));
}

#[test]
fn wildcard_mismatch() {
    let ip: IpAddr = "192.168.2.1".parse().unwrap();
    assert!(!matches_wildcard(ip, "192.168.1.*"));
}

#[test]
fn wildcard_ipv6_returns_false() {
    let ip: IpAddr = "::1".parse().unwrap();
    assert!(!matches_wildcard(ip, "*.*.*.*"));
}

#[test]
fn wildcard_invalid_pattern() {
    let ip: IpAddr = "192.168.1.1".parse().unwrap();
    assert!(!matches_wildcard(ip, "192.168.*")); // only 3 parts
}

#[test]
fn wildcard_non_numeric_non_star() {
    let ip: IpAddr = "192.168.1.1".parse().unwrap();
    assert!(!matches_wildcard(ip, "192.168.1.abc"));
}

// ── matches_cidr ────────────────────────────────────────────────

#[test]
fn cidr_matches_in_range() {
    let ip: IpAddr = "192.168.1.100".parse().unwrap();
    assert!(matches_cidr(ip, "192.168.1.0/24"));
}

#[test]
fn cidr_rejects_out_of_range() {
    let ip: IpAddr = "192.168.2.1".parse().unwrap();
    assert!(!matches_cidr(ip, "192.168.1.0/24"));
}

#[test]
fn cidr_prefix_32_exact() {
    let ip: IpAddr = "10.0.0.1".parse().unwrap();
    assert!(matches_cidr(ip, "10.0.0.1/32"));
    assert!(!matches_cidr("10.0.0.2".parse().unwrap(), "10.0.0.1/32"));
}

#[test]
fn cidr_prefix_0_matches_all() {
    let ip: IpAddr = "255.255.255.255".parse().unwrap();
    assert!(matches_cidr(ip, "0.0.0.0/0"));
}

#[test]
fn cidr_ipv6() {
    let ip: IpAddr = "fe80::1".parse().unwrap();
    assert!(matches_cidr(ip, "fe80::/10"));
}

#[test]
fn cidr_ipv6_out_of_range() {
    let ip: IpAddr = "2001:db8::1".parse().unwrap();
    assert!(!matches_cidr(ip, "fe80::/10"));
}

#[test]
fn cidr_invalid_prefix_len() {
    let ip: IpAddr = "192.168.1.1".parse().unwrap();
    assert!(!matches_cidr(ip, "192.168.1.0/33")); // > 32
}

#[test]
fn cidr_mixed_v4_v6() {
    let ip: IpAddr = "192.168.1.1".parse().unwrap();
    assert!(!matches_cidr(ip, "::1/128")); // mismatched families
}

#[test]
fn cidr_no_slash() {
    let ip: IpAddr = "192.168.1.1".parse().unwrap();
    assert!(!matches_cidr(ip, "192.168.1.0"));
}

// ── is_ip_whitelisted ───────────────────────────────────────────

#[test]
fn whitelist_exact_match() {
    let ip: IpAddr = "127.0.0.1".parse().unwrap();
    let whitelist = vec!["127.0.0.1".into()];
    assert!(is_ip_whitelisted(ip, &whitelist));
}

#[test]
fn whitelist_cidr_match() {
    let ip: IpAddr = "192.168.1.50".parse().unwrap();
    let whitelist = vec!["192.168.1.0/24".into()];
    assert!(is_ip_whitelisted(ip, &whitelist));
}

#[test]
fn whitelist_wildcard_match() {
    let ip: IpAddr = "10.0.0.99".parse().unwrap();
    let whitelist = vec!["10.0.0.*".into()];
    assert!(is_ip_whitelisted(ip, &whitelist));
}

#[test]
fn whitelist_no_match() {
    let ip: IpAddr = "172.16.0.1".parse().unwrap();
    let whitelist = vec!["127.0.0.1".into(), "::1".into()];
    assert!(!is_ip_whitelisted(ip, &whitelist));
}

#[test]
fn whitelist_empty_list() {
    let ip: IpAddr = "127.0.0.1".parse().unwrap();
    assert!(!is_ip_whitelisted(ip, &[]));
}

#[test]
fn whitelist_multiple_entries() {
    let ip: IpAddr = "192.168.1.5".parse().unwrap();
    let whitelist = vec!["127.0.0.1".into(), "::1".into(), "192.168.0.0/16".into()];
    assert!(is_ip_whitelisted(ip, &whitelist));
}

#[test]
fn whitelist_whitespace_trimmed() {
    let ip: IpAddr = "127.0.0.1".parse().unwrap();
    let whitelist = vec!["  127.0.0.1  ".into()];
    assert!(is_ip_whitelisted(ip, &whitelist));
}

// ── check_token ─────────────────────────────────────────────────

#[test]
fn check_token_bearer_header() {
    let req = Request::builder()
        .header(header::AUTHORIZATION, "Bearer my-secret-token")
        .body(Body::empty())
        .unwrap();
    assert!(check_token(&req, "my-secret-token"));
}

#[test]
fn check_token_bearer_wrong_token() {
    let req = Request::builder()
        .header(header::AUTHORIZATION, "Bearer wrong-token")
        .body(Body::empty())
        .unwrap();
    assert!(!check_token(&req, "my-secret-token"));
}

#[test]
fn check_token_no_auth_returns_false() {
    let req = Request::builder().uri("/api/something").body(Body::empty()).unwrap();
    assert!(!check_token(&req, "my-secret-token"));
}

#[test]
fn check_token_query_param_ignored() {
    // ?token= is no longer accepted; only Bearer header works.
    let req =
        Request::builder().uri("/api/something?token=my-secret-token").body(Body::empty()).unwrap();
    assert!(!check_token(&req, "my-secret-token"));
}

#[test]
fn check_token_scheme_is_case_sensitive() {
    // RFC 7235 makes the scheme case-insensitive, but this gate has always
    // required `Bearer `; keep that contract explicit.
    let req = Request::builder()
        .header(header::AUTHORIZATION, "bearer my-secret-token")
        .body(Body::empty())
        .unwrap();
    assert!(!check_token(&req, "my-secret-token"));
}

#[test]
fn check_token_requires_the_space_after_bearer() {
    let req =
        Request::builder().header(header::AUTHORIZATION, "Bearer").body(Body::empty()).unwrap();
    assert!(!check_token(&req, "my-secret-token"));
}

// ── extract_session_cookie ─────────────────────────────────────

#[test]
fn extract_session_cookie_handles_missing_and_malformed_headers() {
    let no_cookie = Request::builder().body(Body::empty()).unwrap();
    assert_eq!(extract_session_cookie(&no_cookie, 8999), None);

    let empty = Request::builder().header(header::COOKIE, "").body(Body::empty()).unwrap();
    assert_eq!(extract_session_cookie(&empty, 8999), None);

    // Prefix match must include the port delimiter, not just the name prefix.
    let wrong_port_prefix = Request::builder()
        .header(header::COOKIE, "dinotty_session_89990=other")
        .body(Body::empty())
        .unwrap();
    assert_eq!(extract_session_cookie(&wrong_port_prefix, 8999), None);
}

// ── is_agent_managed_path ──────────────────────────────────────

#[test]
fn agent_managed_paths_cover_only_the_token_routes() {
    for path in [
        "/api/sessions/p1/run",
        "/api/sessions/p1/send",
        "/api/sessions/p1/read",
        "/api/sessions/p1/viewer",
        "/api/tokens",
        "/api/tokens/abc",
        "/mcp/sse",
        "/mcp/message",
    ] {
        assert!(is_agent_managed_path(path), "{path} must be delegated to the token middleware");
    }

    for path in [
        "/api/sessions/p1/kill",
        "/api/sessions/p1/run/extra",
        "/api/settings",
        "/api/tokensx",
        "/mcp/other",
        "/ws/events",
        "/",
    ] {
        assert!(!is_agent_managed_path(path), "{path} must stay on the main auth gate");
    }
}

// ── real_client_ip ─────────────────────────────────────────────

fn headers_with(name: &'static str, value: &'static str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(name, value.parse().unwrap());
    headers
}

#[test]
fn real_client_ip_ignores_forwarding_headers_from_an_untrusted_peer() {
    let peer: IpAddr = "203.0.113.5".parse().unwrap();
    let headers = headers_with("x-forwarded-for", "198.51.100.7");
    assert_eq!(real_client_ip(&headers, peer, &[]), peer);
    assert_eq!(
        real_client_ip(&headers, peer, &["127.0.0.1".to_string()]),
        peer,
        "a direct peer outside the trusted list is authoritative"
    );
}

#[test]
fn real_client_ip_reads_the_first_untrusted_hop_from_a_trusted_proxy() {
    let proxy: IpAddr = "127.0.0.1".parse().unwrap();
    let trusted = vec!["127.0.0.1".to_string()];

    let single = headers_with("x-forwarded-for", "198.51.100.7");
    assert_eq!(real_client_ip(&single, proxy, &trusted), "198.51.100.7".parse::<IpAddr>().unwrap());

    // Chained proxies: skip the trusted hops.
    let chain = headers_with("x-forwarded-for", "127.0.0.1, 198.51.100.8, 10.0.0.1");
    assert_eq!(real_client_ip(&chain, proxy, &trusted), "198.51.100.8".parse::<IpAddr>().unwrap());

    // All hops trusted: fall back to the direct peer.
    let all_trusted = headers_with("x-forwarded-for", "127.0.0.1, 127.0.0.1");
    assert_eq!(real_client_ip(&all_trusted, proxy, &trusted), proxy);
}

#[test]
fn real_client_ip_ignores_missing_invalid_and_empty_headers() {
    let proxy: IpAddr = "127.0.0.1".parse().unwrap();
    let trusted = vec!["127.0.0.1".to_string()];

    assert_eq!(real_client_ip(&HeaderMap::new(), proxy, &trusted), proxy);

    let invalid = headers_with("x-forwarded-for", "not-an-ip");
    assert_eq!(real_client_ip(&invalid, proxy, &trusted), proxy);

    let empty = headers_with("x-forwarded-for", "");
    assert_eq!(real_client_ip(&empty, proxy, &trusted), proxy);
}

// ── check_ws_origin ────────────────────────────────────────────
// Origin/Host reconciliation for WebSocket upgrades. X-Forwarded-Host is only
// consulted for a configured trusted proxy, and a plain localhost origin gets
// no special treatment: another app on this machine is same-host, so the
// loopback whitelist already lets it past authentication.

#[test]
fn ws_origin_no_origin_from_loopback_is_allowed() {
    let headers = HeaderMap::new();
    let loopback: IpAddr = "127.0.0.1".parse().unwrap();
    assert!(check_ws_origin(&headers, &[], loopback, &[]));
}

#[test]
fn ws_origin_no_origin_header_allowed() {
    let headers = HeaderMap::new();
    let ip: IpAddr = "192.168.1.100".parse().unwrap();
    assert!(check_ws_origin(&headers, &[], ip, &[]));
}

#[test]
fn ws_origin_same_origin_matches() {
    let mut headers = HeaderMap::new();
    headers.insert(header::ORIGIN, "https://nas.example.com".parse().unwrap());
    headers.insert(header::HOST, "nas.example.com".parse().unwrap());
    let ip: IpAddr = "192.168.1.100".parse().unwrap();
    assert!(check_ws_origin(&headers, &[], ip, &[]));
}

#[test]
fn ws_origin_mismatch_behind_proxy_fails_without_trusted() {
    // Proxy rewrites Host to internal address; Origin stays external.
    let mut headers = HeaderMap::new();
    headers.insert(header::ORIGIN, "https://nas.example.com".parse().unwrap());
    headers.insert(header::HOST, "192.168.1.100:8999".parse().unwrap());
    let ip: IpAddr = "192.168.1.100".parse().unwrap();
    assert!(!check_ws_origin(&headers, &[], ip, &[]));
}

#[test]
fn ws_origin_x_forwarded_host_with_trusted_proxy() {
    let mut headers = HeaderMap::new();
    headers.insert(header::ORIGIN, "https://nas.example.com".parse().unwrap());
    headers.insert(header::HOST, "192.168.1.100:8999".parse().unwrap());
    headers.insert("x-forwarded-host", "nas.example.com".parse().unwrap());
    let ip: IpAddr = "192.168.1.100".parse().unwrap();
    let trusted = vec!["192.168.1.0/24".to_string()];
    assert!(check_ws_origin(&headers, &[], ip, &trusted));
}

#[test]
fn ws_origin_x_forwarded_host_not_used_for_untrusted() {
    let mut headers = HeaderMap::new();
    headers.insert(header::ORIGIN, "https://nas.example.com".parse().unwrap());
    headers.insert(header::HOST, "192.168.1.100:8999".parse().unwrap());
    headers.insert("x-forwarded-host", "nas.example.com".parse().unwrap());
    let ip: IpAddr = "10.0.0.1".parse().unwrap();
    let trusted = vec!["192.168.1.0/24".to_string()];
    assert!(!check_ws_origin(&headers, &[], ip, &trusted));
}

#[test]
fn ws_origin_hostname_only_fallback() {
    // Proxy strips port from Host header.
    let mut headers = HeaderMap::new();
    headers.insert(header::ORIGIN, "https://nas.example.com:8443".parse().unwrap());
    headers.insert(header::HOST, "nas.example.com".parse().unwrap());
    let ip: IpAddr = "192.168.1.100".parse().unwrap();
    assert!(check_ws_origin(&headers, &[], ip, &[]));
}

#[test]
fn ws_origin_allowed_origins_fallback() {
    let mut headers = HeaderMap::new();
    headers.insert(header::ORIGIN, "https://custom.domain.com".parse().unwrap());
    headers.insert(header::HOST, "192.168.1.100:8999".parse().unwrap());
    let ip: IpAddr = "192.168.1.100".parse().unwrap();
    let allowed = vec!["https://custom.domain.com".to_string()];
    assert!(check_ws_origin(&headers, &allowed, ip, &[]));
}

#[test]
fn ws_origin_x_forwarded_host_with_port() {
    let mut headers = HeaderMap::new();
    headers.insert(header::ORIGIN, "https://nas.example.com:8443".parse().unwrap());
    headers.insert(header::HOST, "192.168.1.100:8999".parse().unwrap());
    headers.insert("x-forwarded-host", "nas.example.com:8443".parse().unwrap());
    let ip: IpAddr = "192.168.1.100".parse().unwrap();
    let trusted = vec!["192.168.1.0/24".to_string()];
    assert!(check_ws_origin(&headers, &[], ip, &trusted));
}

#[test]
fn ws_origin_x_forwarded_host_comma_separated() {
    let mut headers = HeaderMap::new();
    headers.insert(header::ORIGIN, "https://nas.example.com".parse().unwrap());
    headers.insert(header::HOST, "192.168.1.100:8999".parse().unwrap());
    headers.insert("x-forwarded-host", "nas.example.com, proxy.internal".parse().unwrap());
    let ip: IpAddr = "192.168.1.100".parse().unwrap();
    let trusted = vec!["192.168.1.0/24".to_string()];
    assert!(check_ws_origin(&headers, &[], ip, &trusted));
}

#[test]
fn ws_origin_another_localhost_port_is_rejected() {
    // The bug-2 shape: another app on this machine. Same host, different port,
    // so the origin is the only thing that can say no.
    let mut headers = HeaderMap::new();
    headers.insert(header::ORIGIN, "http://localhost:58953".parse().unwrap());
    headers.insert(header::HOST, "127.0.0.1:58911".parse().unwrap());
    let loopback: IpAddr = "127.0.0.1".parse().unwrap();
    assert!(!check_ws_origin(&headers, &[], loopback, &[]));
}

#[test]
fn ws_origin_same_localhost_port_is_allowed() {
    // The app's own page, served by the server it is talking to.
    let mut headers = HeaderMap::new();
    headers.insert(header::ORIGIN, "http://127.0.0.1:58911".parse().unwrap());
    headers.insert(header::HOST, "127.0.0.1:58911".parse().unwrap());
    let loopback: IpAddr = "127.0.0.1".parse().unwrap();
    assert!(check_ws_origin(&headers, &[], loopback, &[]));
}

#[test]
fn ws_origin_null_is_rejected() {
    // A sandboxed iframe sends the literal string `null`.
    let mut headers = HeaderMap::new();
    headers.insert(header::ORIGIN, "null".parse().unwrap());
    headers.insert(header::HOST, "127.0.0.1:8999".parse().unwrap());
    let loopback: IpAddr = "127.0.0.1".parse().unwrap();
    assert!(!check_ws_origin(&headers, &[], loopback, &[]));
}

#[test]
fn ws_origin_app_shell_scheme_is_allowed_from_a_remote_server() {
    // The desktop shell driving a hub or a remote server: its Origin is its own
    // scheme while Host is the remote host. A website cannot forge either.
    let mut headers = HeaderMap::new();
    headers.insert(header::ORIGIN, "tauri://localhost".parse().unwrap());
    headers.insert(header::HOST, "192.168.1.5:8999".parse().unwrap());
    let remote: IpAddr = "192.168.1.5".parse().unwrap();
    assert!(check_ws_origin(&headers, &[], remote, &[]));
}

#[test]
fn ws_origin_proxy_stripped_port_is_not_a_loopback_escape() {
    // Host without a port happens when a proxy strips it; that fallback is for
    // named hosts and must not hand a different localhost port a pass.
    let mut headers = HeaderMap::new();
    headers.insert(header::ORIGIN, "http://localhost:5173".parse().unwrap());
    headers.insert(header::HOST, "localhost".parse().unwrap());
    let loopback: IpAddr = "127.0.0.1".parse().unwrap();
    assert!(!check_ws_origin(&headers, &[], loopback, &[]));
}

#[test]
fn ws_origin_allowed_origins_match_is_exact() {
    let mut headers = HeaderMap::new();
    headers.insert(header::ORIGIN, "https://custom.domain.com".parse().unwrap());
    headers.insert(header::HOST, "192.168.1.100:8999".parse().unwrap());
    let ip: IpAddr = "192.168.1.100".parse().unwrap();
    assert!(check_ws_origin(&headers, &["https://custom.domain.com".to_string()], ip, &[]));
    assert!(!check_ws_origin(&headers, &["https://custom.domain.com.evil".to_string()], ip, &[]));
}

#[test]
fn cross_site_browser_request_detection() {
    let mk = |pairs: &[(&str, &str)]| {
        use axum::http::{HeaderName, HeaderValue};
        let mut h = HeaderMap::new();
        for (k, v) in pairs {
            h.insert(
                HeaderName::from_bytes(k.as_bytes()).unwrap(),
                HeaderValue::from_str(v).unwrap(),
            );
        }
        h
    };

    // Non-browser clients: no Origin, no Sec-Fetch-Site.
    assert!(!is_cross_site_browser_request(&mk(&[])));
    assert!(!is_cross_site_browser_request(&mk(&[("user-agent", "curl/8.7.1")])));

    // Same-origin browser fetch: Origin authority matches Host.
    assert!(!is_cross_site_browser_request(&mk(&[
        ("origin", "http://127.0.0.1:58999"),
        ("host", "127.0.0.1:58999"),
    ])));

    // Cross-site fetch from evil.com via the local browser.
    assert!(is_cross_site_browser_request(&mk(&[
        ("origin", "http://evil.com"),
        ("host", "127.0.0.1:58999"),
    ])));
    // Origin "null" (sandboxed iframe) is treated as cross-site.
    assert!(is_cross_site_browser_request(&mk(
        &[("origin", "null"), ("host", "127.0.0.1:58999"),]
    )));

    // No-cors subresource loads (`<img>`, `<script>`, `<link>`) send
    // Sec-Fetch-Site but no Origin; their response body is unreadable by the
    // initiating page, so they must pass. This is exactly how the Tauri
    // webview loads preview images from the embedded server.
    assert!(!is_cross_site_browser_request(&mk(&[
        ("sec-fetch-site", "cross-site"),
        ("host", "127.0.0.1:58999"),
    ])));
    // Address-bar navigation sends sec-fetch-site: none and no Origin.
    assert!(!is_cross_site_browser_request(&mk(&[
        ("sec-fetch-site", "none"),
        ("host", "127.0.0.1:58999"),
    ])));

    // Tauri webview origins talk to the embedded server cross-origin by design.
    assert!(!is_cross_site_browser_request(&mk(&[
        ("origin", "tauri://localhost"),
        ("host", "127.0.0.1:48999"),
    ])));
    assert!(!is_cross_site_browser_request(&mk(&[
        ("origin", "http://tauri.localhost"),
        ("host", "127.0.0.1:48999"),
    ])));
    assert!(!is_cross_site_browser_request(&mk(&[
        ("origin", "http://localhost:5173"),
        ("host", "127.0.0.1:48999"),
    ])));

    // The desktop-app regression: WKWebView sends BOTH `Origin:
    // tauri://localhost` and `Sec-Fetch-Site: cross-site` on its cross-origin
    // calls to the embedded server. The local-origin exemption must win over
    // the fetch-metadata label.
    assert!(!is_cross_site_browser_request(&mk(&[
        ("origin", "tauri://localhost"),
        ("sec-fetch-site", "cross-site"),
        ("host", "127.0.0.1:48999"),
    ])));
    assert!(!is_cross_site_browser_request(&mk(&[
        ("origin", "http://localhost:5173"),
        ("sec-fetch-site", "cross-site"),
        ("host", "127.0.0.1:8999"),
    ])));

    // A same-origin call through a Host-rewriting reverse proxy: the browser
    // honestly labels it `same-origin`, which must override the Origin/Host
    // mismatch dinotty sees.
    assert!(!is_cross_site_browser_request(&mk(&[
        ("origin", "https://nas.example.com"),
        ("sec-fetch-site", "same-origin"),
        ("host", "192.168.1.100:8999"),
    ])));

    // Remote sites stay blocked with either signal.
    assert!(is_cross_site_browser_request(&mk(&[
        ("origin", "http://evil.com"),
        ("sec-fetch-site", "cross-site"),
        ("host", "127.0.0.1:58999"),
    ])));

    // The desktop-app `<img>` regression: WKWebView loads subresources from
    // the embedded server with `Sec-Fetch-Site: cross-site` and NO Origin
    // header. These are no-cors loads and must not be rejected.
    assert!(!is_cross_site_browser_request(&mk(&[
        ("sec-fetch-site", "cross-site"),
        ("accept", "image/avif,image/webp,image/png,image/svg+xml,*/*"),
        ("host", "127.0.0.1:8999"),
    ])));
}
