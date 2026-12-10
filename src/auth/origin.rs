use axum::http::{header, HeaderMap};
use std::net::IpAddr;

/// Resolve the real client IP. If the direct connection IP is in `trusted_proxies`
/// (CIDR list), parse `X-Forwarded-For` and return the first non-trusted hop.
/// Otherwise return the direct connection IP unchanged.
///
/// This matters for the loopback bypass: behind a same-host tunnel (e.g.
/// cloudflared/ngrok/`tailscale serve` on 127.0.0.1) the direct peer is always
/// loopback. With `trusted_proxies` empty (the default) this function therefore
/// returns `127.0.0.1` for tunnel traffic - it does **not** recover the remote
/// client's IP, because the header is only parsed for configured proxies.
/// Distinguishing a tunnel from the local user is [`is_local_request`]'s job,
/// not this function's; treating the peer as authoritative is exactly why the
/// whitelist bypass needs that extra check.
#[must_use]
pub fn real_client_ip(headers: &HeaderMap, conn_ip: IpAddr, trusted_proxies: &[String]) -> IpAddr {
    if !is_ip_whitelisted(conn_ip, trusted_proxies) {
        return conn_ip;
    }
    let Some(xff) = headers.get("x-forwarded-for") else {
        return conn_ip;
    };
    let Ok(s) = xff.to_str() else {
        return conn_ip;
    };
    for part in s.split(',') {
        let part = part.trim();
        if let Ok(ip) = part.parse::<IpAddr>() {
            if !is_ip_whitelisted(ip, trusted_proxies) {
                return ip;
            }
        }
    }
    conn_ip
}

/// Headers that only a forwarding proxy adds. The proxy appends them after it
/// receives the request, so a remote client cannot strip them back out.
pub(super) const FORWARDING_HEADERS: &[&str] = &[
    "forwarded",
    "x-forwarded-for",
    "x-forwarded-host",
    "x-forwarded-proto",
    "x-real-ip",
    "cf-connecting-ip",
    "true-client-ip",
];

fn has_forwarding_headers(headers: &HeaderMap) -> bool {
    FORWARDING_HEADERS.iter().any(|name| headers.contains_key(*name))
}

/// Whether `Host` names a loopback authority (`localhost`, `*.localhost`,
/// `127.0.0.0/8`, `[::1]`), ignoring any port.
fn host_header_is_loopback(headers: &HeaderMap) -> bool {
    let Some(raw) = headers.get(header::HOST).and_then(|v| v.to_str().ok()) else {
        return false;
    };
    let authority = raw.trim();
    if authority.is_empty() {
        return false;
    }
    // Bracketed IPv6 literal, with or without a port: `[::1]`, `[::1]:8999`.
    if let Some(rest) = authority.strip_prefix('[') {
        let Some((addr, _)) = rest.split_once(']') else { return false };
        return addr.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback());
    }
    let host = authority.rsplit_once(':').map_or(authority, |(host, _port)| host);
    if host.eq_ignore_ascii_case("localhost") || host.to_ascii_lowercase().ends_with(".localhost") {
        return true;
    }
    host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// Whether a request may be treated as a genuine on-host request - which is what
/// the loopback entries of `ip_whitelist` mean by "local".
///
/// The peer address alone cannot answer that: every same-host forwarder
/// (cloudflared, ngrok, `tailscale serve`, nginx, `ssh -L`) dials the server from
/// 127.0.0.1, so a request arriving through a tunnel looks identical to the local
/// user's browser. Two properties the forwarder cannot hide are checked instead:
///
/// * `Host` must name a loopback authority. Tunnels rewrite `Host` to the public
///   hostname (measured against `tailscale serve`: it forwards
///   `host: <node>.ts.net` plus `x-forwarded-*`; cloudflared and ngrok behave the
///   same way), so a public-URL request fails even though its peer is loopback.
/// * No forwarding header may be present, because the proxy adds those itself.
///
/// Residual, accepted: `ssh -L` forwards the far-end browser's own
/// `Host: localhost` and adds no headers, so it still looks local. Whoever can
/// open that tunnel already has shell access to this host, and dropping the
/// bypass outright would break the desktop app's zero-config local access.
#[must_use]
pub fn is_local_request(headers: &HeaderMap, peer: IpAddr) -> bool {
    peer.is_loopback() && !has_forwarding_headers(headers) && host_header_is_loopback(headers)
}

/// Split `scheme://authority...` into its scheme and authority.
fn split_scheme_authority(url: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    if scheme.is_empty() || authority.is_empty() {
        return None;
    }
    Some((scheme, authority))
}

/// Split `host[:port]`, respecting `[::1]:8999` literals.
fn split_host_port(authority: &str) -> (&str, Option<&str>) {
    if let Some(rest) = authority.strip_prefix('[') {
        if let Some(end) = rest.find(']') {
            let host_end = end + 2; // bracketed host, inclusive
            let host = authority.get(..host_end).unwrap_or(authority);
            let port = authority
                .get(host_end..)
                .and_then(|tail| tail.strip_prefix(':'))
                .map(str::trim)
                .filter(|port| !port.is_empty());
            return (host, port);
        }
        return (authority, None);
    }
    match authority.rsplit_once(':') {
        Some((host, port)) if !host.is_empty() && !port.is_empty() => (host, Some(port)),
        _ => (authority, None),
    }
}

fn is_loopback_hostname(host: &str) -> bool {
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    if bare.eq_ignore_ascii_case("localhost") {
        return true;
    }
    if bare.to_ascii_lowercase().ends_with(".localhost") {
        return true;
    }
    bare.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// The desktop shell's own origin. Browsers set `Origin` themselves and only the
/// app shell uses these schemes, so a website cannot forge one. The shell still
/// authenticates normally; this is only the cross-site gate.
fn is_app_shell_origin(origin: &str) -> bool {
    let Some((scheme, authority)) = split_scheme_authority(origin) else { return false };
    let (host, _port) = split_host_port(authority);
    match scheme.to_ascii_lowercase().as_str() {
        "tauri" | "asset" => is_loopback_hostname(host),
        "http" | "https" => host.eq_ignore_ascii_case("tauri.localhost"),
        _ => false,
    }
}

fn authority_matches(origin_authority: &str, host: &str) -> bool {
    if origin_authority.eq_ignore_ascii_case(host) {
        return true;
    }
    let (origin_host, origin_port) = split_host_port(origin_authority);
    let (host_host, host_port) = split_host_port(host);
    if !origin_host.eq_ignore_ascii_case(host_host) {
        return false;
    }
    // Same hostname but the ports disagree or are absent. The only benign
    // explanation is a proxy that dropped the port from `Host`; a loopback URL
    // always carries its port, so a missing one there is indistinguishable from
    // another local app on a different port - which is the case to reject.
    host_port.is_none() && origin_port.is_some() && !is_loopback_hostname(host_host)
}

/// Whether a WebSocket request's `Origin` may be trusted.
///
/// Rejecting a cross-origin browser handshake is the WebSocket equivalent of
/// CSRF protection: `/ws` and `/ws/sync` accept terminal input, so a page on
/// another origin must not be able to open one. Rules, in order:
///
/// 1. No `Origin` header: not a browser-driven request (agents, curl,
///    `tauri_fetch`). Nothing to judge, and authentication already ran.
/// 2. The desktop shell's own scheme (`tauri://`, `asset://`,
///    `http(s)://tauri.localhost`). Only the app shell uses these.
/// 3. An exact entry in `auth.allowed_origins` - the escape hatch for reverse
///    proxies that rewrite `Host` and `Origin` in ways this cannot reconcile.
/// 4. `Origin`'s authority must equal `Host`, or `X-Forwarded-Host` when the
///    caller is in `trusted_proxies` (first value wins; chained proxies append).
///
/// A plain `localhost` origin gets no special treatment. A page served by any
/// other app on this machine is exactly what this check exists to stop: it is
/// same-host, so the loopback whitelist already lets it past authentication.
#[must_use]
pub fn check_ws_origin(
    headers: &HeaderMap,
    allowed_origins: &[String],
    client_ip: IpAddr,
    trusted_proxies: &[String],
) -> bool {
    let Some(raw_origin) = headers.get(header::ORIGIN) else {
        return true;
    };
    let Ok(origin) = raw_origin.to_str() else {
        return false;
    };
    let origin = origin.trim();
    if origin.is_empty() {
        return true;
    }
    if is_app_shell_origin(origin) {
        return true;
    }
    if allowed_origins.iter().any(|allowed| allowed.trim() == origin) {
        return true;
    }
    let Some((_scheme, origin_authority)) = split_scheme_authority(origin) else {
        // `Origin: null` (sandboxed iframe) and anything unparseable.
        return false;
    };
    let forwarded_host = if is_ip_whitelisted(client_ip, trusted_proxies) {
        headers
            .get("x-forwarded-host")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.split(',').next())
            .map(str::trim)
            .filter(|value| !value.is_empty())
    } else {
        None
    };
    let host = forwarded_host
        .or_else(|| headers.get(header::HOST).and_then(|value| value.to_str().ok()).map(str::trim))
        .filter(|value| !value.is_empty());
    let Some(host) = host else {
        return false;
    };
    authority_matches(origin_authority, host)
}

/// True when the request looks like a script-readable cross-site browser call.
///
/// Loopback/whitelisted peers are trusted without a session, but that trust
/// must not extend to requests scripted by a random website in the local
/// user's browser - the browser connects from 127.0.0.1 yet is controlled by
/// the site that opened the connection. Cross-origin fetch/XHR, WS handshakes
/// and cross-site form POSTs always carry `Origin`, so only requests WITH an
/// `Origin` header are examined here.
///
/// Requests WITHOUT `Origin` are never blocked: they are either native
/// clients (curl, the Tauri shell) or no-cors subresource loads (`<img>`,
/// `<script>`, `<link>`), whose response body the initiating page cannot
/// read. Blocking those broke every `<img>` from the Tauri webview
/// (`tauri://localhost` page -> `http://127.0.0.1:port` server), whose loads
/// send `Sec-Fetch-Site: cross-site` but no `Origin`.
///
/// Decision order: local origins (localhost / 127.0.0.1 / tauri.localhost,
/// e.g. the Tauri webview and localhost dev servers) are exempt first because
/// their calls to the embedded server are legitimately cross-origin and are
/// labeled `Sec-Fetch-Site: cross-site`; `Sec-Fetch-Site` then decides when
/// present (browser-set, stays `same-origin` behind Host-rewriting reverse
/// proxies); the Origin-vs-Host comparison is only the legacy fallback.
#[must_use]
pub fn is_cross_site_browser_request(headers: &HeaderMap) -> bool {
    let origin_authority = headers.get("origin").and_then(|v| v.to_str().ok()).map(|o| {
        o.strip_prefix("https://")
            .or_else(|| o.strip_prefix("http://"))
            .or_else(|| o.strip_prefix("tauri://"))
            .or_else(|| o.strip_prefix("asset://"))
            .unwrap_or(o)
    });

    // No Origin means not script-readable: cross-origin fetch/XHR/WS and
    // cross-site form POSTs always send it. Everything else (native clients,
    // no-cors subresource loads) cannot have its response read by a page.
    let Some(authority) = &origin_authority else {
        return false;
    };

    // 1. Local-origin exemption, checked FIRST. The Tauri webview
    // (tauri://localhost, http://tauri.localhost) and localhost dev servers
    // call the embedded server cross-origin by design, so they legitimately
    // pair a local Origin with `Sec-Fetch-Site: cross-site`. A remote page
    // cannot forge any of these origins.
    let origin_host = authority.rsplit(':').next_back().unwrap_or(authority);
    if origin_host.eq_ignore_ascii_case("localhost")
        || origin_host.eq_ignore_ascii_case("127.0.0.1")
        || origin_host.eq_ignore_ascii_case("tauri.localhost")
    {
        return false;
    }

    // 2. Sec-Fetch-Site is browser-set and labels scripted requests honestly:
    // a website scripting the local browser says `cross-site`, while a
    // same-origin call through a Host-rewriting reverse proxy still says
    // `same-origin` and must pass.
    if let Some(s) = headers.get("sec-fetch-site").and_then(|v| v.to_str().ok()) {
        return s.eq_ignore_ascii_case("cross-site");
    }

    // 3. Legacy fallback without fetch metadata: an Origin authority that
    // disagrees with Host means cross-site.
    if let Some(host) = headers.get("host").and_then(|v| v.to_str().ok()) {
        return !authority.eq_ignore_ascii_case(host);
    }
    false
}

pub(super) fn is_ip_whitelisted(ip: IpAddr, whitelist: &[String]) -> bool {
    for entry in whitelist {
        let entry = entry.trim();
        // CIDR: 192.168.1.0/24
        if entry.contains('/') {
            if matches_cidr(ip, entry) {
                return true;
            }
            continue;
        }
        // Wildcard: 192.168.0.*
        if entry.contains('*') {
            if matches_wildcard(ip, entry) {
                return true;
            }
            continue;
        }
        // Exact match
        if let Ok(listed) = entry.parse::<IpAddr>() {
            if listed == ip {
                return true;
            }
        }
    }
    false
}

// Wildcard match only applies to IPv4
pub(super) fn matches_wildcard(ip: IpAddr, pattern: &str) -> bool {
    let IpAddr::V4(ipv4) = ip else { return false };
    let octets = ipv4.octets();
    let parts: Vec<&str> = pattern.split('.').collect();
    if parts.len() != 4 {
        return false;
    }
    for (i, part) in parts.iter().enumerate() {
        if *part == "*" {
            continue;
        }
        if let Ok(n) = part.parse::<u8>() {
            if octets[i] != n {
                return false;
            }
        } else {
            return false;
        }
    }
    true
}

pub(super) fn matches_cidr(ip: IpAddr, cidr: &str) -> bool {
    let Some((addr_str, prefix_str)) = cidr.split_once('/') else { return false };
    let Ok(prefix_len) = prefix_str.parse::<u32>() else { return false };
    match (ip, addr_str.parse::<IpAddr>()) {
        (IpAddr::V4(ip4), Ok(IpAddr::V4(net4))) => {
            if prefix_len > 32 {
                return false;
            }
            let mask = if prefix_len == 0 { 0u32 } else { !0u32 << (32 - prefix_len) };
            let ip_bits = u32::from(ip4);
            let net_bits = u32::from(net4);
            (ip_bits & mask) == (net_bits & mask)
        }
        (IpAddr::V6(ip6), Ok(IpAddr::V6(net6))) => {
            if prefix_len > 128 {
                return false;
            }
            let ip_bits = u128::from(ip6);
            let net_bits = u128::from(net6);
            let mask = if prefix_len == 0 { 0u128 } else { !0u128 << (128 - prefix_len) };
            (ip_bits & mask) == (net_bits & mask)
        }
        _ => false,
    }
}
