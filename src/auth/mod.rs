#![allow(clippy::missing_panics_doc, clippy::manual_assert)]
use axum::{
    extract::Request,
    http::{header, HeaderValue, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use dashmap::DashMap;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::{net::IpAddr, sync::OnceLock, time::Instant};

use crate::auth::session::SessionStore;
use crate::error::AppError;
use crate::settings::SettingsState;

pub mod handlers;
mod origin;
pub mod session;
pub mod types;
pub mod verification_code;

use origin::is_ip_whitelisted;
pub use origin::{
    check_ws_origin, is_cross_site_browser_request, is_local_request, real_client_ip,
};

static SESSION_COOKIE_PORT: OnceLock<u16> = OnceLock::new();

#[must_use]
pub fn session_cookie_name(port: u16) -> String {
    format!("dinotty_session_{port}")
}

fn check_port_conflict(existing: u16, new: u16) -> bool {
    existing != new
}

#[expect(
    clippy::expect_used,
    reason = "the preceding set() failed, so the OnceLock is initialized"
)]
pub fn set_session_cookie_port(port: u16) {
    if SESSION_COOKIE_PORT.set(port).is_err() {
        let existing = *SESSION_COOKIE_PORT.get().expect("session cookie port must be initialized");
        if check_port_conflict(existing, port) {
            panic!(
                "session cookie port already configured as {existing}; cannot reconfigure to {port}"
            );
        }
    }
}

fn default_port() -> u16 {
    option_env!("DINOTTY_DEFAULT_PORT").and_then(|s| s.parse().ok()).unwrap_or(8999)
}

fn configured_session_cookie_port() -> u16 {
    SESSION_COOKIE_PORT.get().copied().unwrap_or_else(default_port)
}

struct FailRecord {
    count: u32,
    last_fail: Instant,
}

fn fail_map() -> &'static DashMap<IpAddr, FailRecord> {
    static MAP: OnceLock<DashMap<IpAddr, FailRecord>> = OnceLock::new();
    MAP.get_or_init(DashMap::new)
}

static GLOBAL_FAIL_COUNT: AtomicU32 = AtomicU32::new(0);
static GLOBAL_FAIL_WINDOW_START: AtomicU64 = AtomicU64::new(0);

/// Record a failed auth attempt for the given IP. Called by the login handler.
/// Returns the updated per-IP attempt count.
pub fn record_auth_failure(ip: IpAddr, global_lockout_secs: u64) -> u32 {
    // Per-IP tracking
    let map = fail_map();
    let mut rec = map.entry(ip).or_insert(FailRecord { count: 0, last_fail: Instant::now() });
    rec.count += 1;
    rec.last_fail = Instant::now();
    let count = rec.count;

    // Global tracking
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let window_start = GLOBAL_FAIL_WINDOW_START.load(Ordering::Relaxed);
    if now.saturating_sub(window_start) > global_lockout_secs {
        GLOBAL_FAIL_COUNT.store(1, Ordering::Relaxed);
        GLOBAL_FAIL_WINDOW_START.store(now, Ordering::Relaxed);
    } else {
        GLOBAL_FAIL_COUNT.fetch_add(1, Ordering::Relaxed);
    }
    count
}

/// Read the current per-IP failure count without mutating it.
#[must_use]
pub fn get_fail_count(ip: IpAddr) -> u32 {
    fail_map().get(&ip).map_or(0, |r| r.count)
}

/// Check whether the given IP (or global state) is currently locked out.
/// Returns `Some(retry_after_secs)` if locked out, `None` if allowed.
#[must_use]
pub fn check_lockout(
    real_ip: IpAddr,
    strategy: &str,
    max_failures: u32,
    lockout_secs: u64,
    global_max_failures: u32,
    global_lockout_secs: u64,
) -> Option<u64> {
    match strategy {
        "off" => None,
        "global" => {
            let count = GLOBAL_FAIL_COUNT.load(Ordering::Relaxed);
            let window_start = GLOBAL_FAIL_WINDOW_START.load(Ordering::Relaxed);
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            if count >= global_max_failures
                && now.saturating_sub(window_start) < global_lockout_secs
            {
                Some(global_lockout_secs - now.saturating_sub(window_start))
            } else {
                None
            }
        }
        _ => {
            // "ip" (default): per-IP lockout
            let map = fail_map();
            if let Some(rec) = map.get(&real_ip) {
                if rec.count >= max_failures {
                    let elapsed = rec.last_fail.elapsed().as_secs();
                    if elapsed < lockout_secs {
                        return Some(lockout_secs - elapsed);
                    }
                    drop(rec);
                    map.remove(&real_ip);
                }
            }
            None
        }
    }
}

#[allow(clippy::too_many_lines, clippy::too_many_arguments)]
pub async fn auth_middleware(
    request: Request,
    next: Next,
    token: &str,
    settings: &SettingsState,
    sessions: &SessionStore,
    client_ip: IpAddr,
    port: u16,
    local_access: bool,
) -> Response {
    let path = request.uri().path();

    if path == "/"
        || path == "/api/token-configured"
        // Probes are reachable without credentials: orchestrators and systemd
        // run them before a session exists, and the bodies carry no
        // configuration or user data.
        || path == "/healthz"
        || path == "/readyz"
        || path == "/manifest.json"
        || path == "/sw.js"
        || path == "/logo.png"
        || path.starts_with("/assets/")
        || path.starts_with("/icons/")
    {
        return next.run(request).await;
    }

    // Event stream WS has its own sessions-token middleware; skip main auth so
    // agent clients (which carry an agent token, not a session cookie) can connect.
    if path == "/ws/events" {
        return next.run(request).await;
    }

    // /preview/* still bypasses here; the proxy handler enforces its own
    // loopback / session check.
    if path.starts_with("/preview/") {
        return next.run(request).await;
    }

    // /preview-ws/<token>/* is the workspace HTML preview's own asset reader.
    // The frame is sandboxed without `allow-same-origin`, so it cannot send the
    // session cookie; the minted path token is the credential, and the handler
    // confines it to one directory (see `workspace::preview_ws`).
    if path.starts_with("/preview-ws/") {
        return next.run(request).await;
    }

    // /__srv/* is the hub relay, which carries *another* server's credentials
    // and therefore enforces a stricter gate of its own (loopback-or-valid-auth
    // AND not cross-site AND target in the roster AND the X-Dinotty-Relay
    // header on writes). Checking it here as well would only produce a 403 that
    // hides which of those failed, and would break the browser mode where the
    // session cookie belongs to the hub, not the upstream.
    if path.starts_with("/__srv/") {
        return next.run(request).await;
    }

    // Resolve real client IP (respects trusted_proxies for X-Forwarded-For).
    // This fixes a pre-existing vuln: behind a same-host tunnel, all traffic
    // appeared from 127.0.0.1 and bypassed auth via the loopback whitelist.
    let (real_ip, ip_whitelist) = {
        let s = settings.read().await;
        let real = real_client_ip(request.headers(), client_ip, &s.auth.trusted_proxies);
        (real, s.ip_whitelist.clone())
    };

    // Loopback-bound server: a request that is genuinely from this host needs
    // no credentials. Scoped to loopback binds on purpose. On a network-reachable
    // bind every caller must authenticate, because a loopback peer address cannot
    // tell the local user apart from an `ssh -L` forward or another local
    // account. `is_local_request` additionally requires a loopback `Host` and no
    // forwarding headers, so DNS rebinding cannot claim to be local.
    if local_access && is_local_request(request.headers(), client_ip) {
        if is_cross_site_browser_request(request.headers()) {
            tracing::warn!("auth: reject cross-site local request to {path}");
            return AppError::forbidden(
                "cross_site_request",
                "cross-site requests are not allowed",
            )
            .into_response();
        }
        return next.run(request).await;
    }

    // No token configured and the request is not local. `main` already refuses
    // to start a non-loopback bind without a token; this is defense in depth.
    if token.is_empty() {
        tracing::warn!(
            "auth: reject {} {} from {} (no token configured, non-local request)",
            request.method(),
            path,
            real_ip
        );
        return AppError::forbidden(
            "no_token_configured",
            "no auth token configured; local access only",
        )
        .no_store()
        .into_response();
    }

    // /api/auto-token exposes the raw auth token - local requests only.
    // The gate is `is_local_request`, not the peer address: a same-host tunnel
    // (cloudflared, ngrok, `tailscale serve`) also connects from 127.0.0.1.
    if path == "/api/auto-token" {
        let cross_site = is_cross_site_browser_request(request.headers());
        if !is_local_request(request.headers(), real_ip) || cross_site {
            tracing::warn!(
                "auth: reject {path} from {real_ip} (loopback-only, cross_site_browser={cross_site})"
            );
            return AppError::forbidden(
                "auto_token_local_only",
                "auto-token is only available from localhost",
            )
            .no_store()
            .into_response();
        }
    }

    // IP whitelist check - uses real IP, not the direct peer.
    //
    // A loopback match is honoured only for a request that is genuinely local.
    // Every same-host forwarder (cloudflared, ngrok, `tailscale serve`, nginx,
    // `ssh -L`) dials this server from 127.0.0.1, so the peer address alone
    // cannot tell the user's own browser apart from the internet arriving
    // through a tunnel; `is_local_request` adds the two properties the forwarder
    // cannot hide. Non-loopback entries (a LAN CIDR the user added on purpose)
    // keep their previous unconditional meaning.
    //
    // Cross-site browser requests are rejected even from whitelisted peers
    // (see is_cross_site_browser_request).
    if is_ip_whitelisted(real_ip, &ip_whitelist) {
        if real_ip.is_loopback() && !is_local_request(request.headers(), real_ip) {
            tracing::warn!(
                "auth: refusing loopback whitelist bypass for forwarded request {} {} (host {:?}, x-forwarded-for {:?}); falling back to credentials",
                request.method(),
                path,
                request.headers().get(header::HOST).and_then(|v| v.to_str().ok()),
                request.headers().get("x-forwarded-for").and_then(|v| v.to_str().ok())
            );
        } else {
            if is_cross_site_browser_request(request.headers()) {
                tracing::warn!(
                    "auth: reject cross-site browser request to {path} via whitelisted {real_ip} (origin {:?})",
                    request.headers().get(header::ORIGIN).and_then(|v| v.to_str().ok())
                );
                return AppError::forbidden(
                    "cross_site_request",
                    "cross-site requests are not allowed",
                )
                .into_response();
            }
            return next.run(request).await;
        }
    }

    // /api/auth is the login endpoint - exempt from IP whitelist so non-loopback
    // users can authenticate. The login handler does its own token validation
    // and brute-force accounting. /api/auth/request-code is the verification
    // code request endpoint - same exemption rationale.
    if path == "/api/auth" || path == "/api/auth/request-code" {
        return next.run(request).await;
    }

    // Brute-force lockout check (strategy-driven).
    let (lockout_strategy, max_failures, lockout_secs, global_max_failures, global_lockout_secs) = {
        let s = settings.read().await;
        (
            s.auth.lockout_strategy.clone(),
            s.auth.lockout_max_failures,
            s.auth.lockout_secs,
            s.auth.global_lockout_max_failures,
            s.auth.global_lockout_secs,
        )
    };

    if let Some(retry_after) = check_lockout(
        real_ip,
        &lockout_strategy,
        max_failures,
        lockout_secs,
        global_max_failures,
        global_lockout_secs,
    ) {
        return AppError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "too_many_attempts",
            "too many failed attempts, please try again later",
        )
        .no_store()
        .with_header(header::RETRY_AFTER, HeaderValue::from(retry_after))
        .into_response();
    }

    // Routes that carry their own `sessions_token_middleware`: it validates
    // session cookies, the global token AND scoped agent tokens, while this
    // middleware only knows cookie + global token and would reject agent
    // tokens before they ever reach the capability checks.
    if is_agent_managed_path(path) {
        return next.run(request).await;
    }

    // Cookie session check (browser login).
    if let Some(session_id) = extract_session_cookie(&request, port) {
        if sessions.validate(&session_id) {
            return next.run(request).await;
        }
    }

    // Bearer header check (programmatic clients + Tauri).
    if check_token(&request, token) {
        return next.run(request).await;
    }

    tracing::warn!(
        "auth: reject {} {} from {} (no valid session/token)",
        request.method(),
        path,
        real_ip
    );
    AppError::unauthorized("unauthorized", "unauthorized").no_store().into_response()
}

/// Check whether a request carries a valid session cookie or Bearer token.
pub fn has_valid_auth(request: &Request, sessions: &SessionStore, token: &str) -> bool {
    if let Some(sid) = extract_session_cookie(request, configured_session_cookie_port()) {
        if sessions.validate(&sid) {
            return true;
        }
    }
    check_token(request, token)
}

/// Check whether a request carries a valid session cookie (no token involved).
/// Used by `sessions_token_middleware`, whose routes are exempt from
/// `auth_middleware` and therefore cannot delegate the cookie check.
pub fn has_valid_session_cookie(request: &Request, sessions: &SessionStore) -> bool {
    extract_session_cookie(request, configured_session_cookie_port())
        .is_some_and(|sid| sessions.validate(&sid))
}

/// Paths authenticated by `sessions_token_middleware` instead of
/// `auth_middleware` (it accepts agent tokens in addition to cookies and the
/// global token). Must stay in sync with the routes mounted under that
/// middleware in `main.rs`.
fn is_agent_managed_path(path: &str) -> bool {
    let segments: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    match segments.as_slice() {
        ["api", "sessions", _, action] => matches!(*action, "run" | "send" | "read" | "viewer"),
        ["api", "tokens", ..] => true,
        ["mcp", action] => matches!(*action, "sse" | "message"),
        _ => false,
    }
}

fn extract_session_cookie(request: &Request, port: u16) -> Option<String> {
    let header = request.headers().get(header::COOKIE)?;
    let raw = header.to_str().ok()?;
    let cookie_prefix = format!("{}=", session_cookie_name(port));
    for pair in raw.split(';') {
        let pair = pair.trim();
        if let Some(rest) = pair.strip_prefix(&cookie_prefix) {
            return Some(rest.to_string());
        }
    }
    None
}

fn check_token(request: &Request, token: &str) -> bool {
    if let Some(auth) = request.headers().get(header::AUTHORIZATION) {
        if let Ok(v) = auth.to_str() {
            if let Some(t) = v.strip_prefix("Bearer ") {
                return constant_time_eq(t.trim(), token);
            }
        }
    }

    false
}

#[must_use]
pub fn constant_time_eq(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[cfg(test)]
mod tests;
