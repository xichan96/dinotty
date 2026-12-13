//! Hub relay: re-serve a *remote* dinotty server's HTTP and WebSocket traffic
//! under this hub's own origin, at `/__srv/<server id>/…`.
//!
//! The frontend never talks to a remote server's origin directly. It keeps
//! talking to the origin that served the page (the hub) and the hub forwards,
//! injecting the upstream `Authorization` header from its own roster. That is
//! what makes the switch purely a transport concern: no CORS allowlisting on
//! either side, no remote-side auth change, and the upstream token never
//! reaches JavaScript.
//!
//! The relay is transparent: the same application protocol runs on both ends,
//! so - unlike `/preview/` - it rewrites no URLs, injects no script and touches
//! no policy headers. The only things it changes are the hop-by-hop headers,
//! the credentials it substitutes, and the paths it refuses to carry at all.

use axum::{
    body::Body,
    extract::{ConnectInfo, Path, Request, State},
    http::{header, HeaderMap, Method, StatusCode},
    response::{IntoResponse, Response},
};
use futures_util::StreamExt;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use crate::auth::session::SessionStore;
use crate::settings::{RemoteServer, SensitiveString, SettingsState};

/// Reserved path prefix for relayed requests: `/__srv/<server id>/<rest>`.
///
/// Must stay in sync with the `/__srv/` early return in
/// `crate::auth::auth_middleware` - the relay owns its own gate, so the global
/// middleware has to let these paths through untouched. (Both hosts share that
/// one middleware: the Tauri router calls into the same core function.)
pub const RELAY_PREFIX: &str = "/__srv";

/// Anti-CSRF header required on every mutating relayed request.
///
/// The relay holds *another server's credentials*, so it must not be drivable
/// by a page the user merely happens to have open. A cross-origin `no-cors`
/// request cannot set a custom header (doing so would make it preflighted, and
/// `allowed_origins` blocks the preflight), while a same-origin request can.
/// This is strictly stronger than the `/preview/` rules, which tolerate
/// header-less requests for `<img>`-style subresources.
pub const RELAY_CSRF_HEADER: &str = "x-dinotty-relay";

/// Tells a relayed `/preview` response where the browser will reach it.
///
/// The remote server rewrites the previewed app's URLs to `/preview/...`, but
/// the browser is on the *hub* origin: without this hint those URLs skip the
/// relay and hit the hub's own server. Written by the hub on every relayed
/// request (never forwarded from the client) and read only by the preview
/// handler, which validates the shape before embedding it in a page.
pub const RELAY_PREFIX_HEADER: &str = "x-dinotty-relay-prefix";

/// Split `/__srv/<id>/<rest>` into its server id and the remainder.
///
/// Returns `None` when the path is not under [`RELAY_PREFIX`] or carries an
/// empty id. `rest` is returned without a leading slash and is `""` for a
/// request to the server root.
#[must_use]
pub fn parse_relay_path(path: &str) -> Option<(&str, &str)> {
    let after = path.strip_prefix(RELAY_PREFIX)?.strip_prefix('/')?;
    if after.is_empty() {
        return None;
    }
    match after.split_once('/') {
        Some((id, rest)) if !id.is_empty() => Some((id, rest)),
        Some(_) => None,
        None => Some((after, "")),
    }
}

/// Headers that describe *this* connection rather than the request's
/// destination. RFC 7230 §6.1 requires a proxy to strip them in both
/// directions; `proxy-` covers `Proxy-Authenticate`/`Proxy-Authorization`.
fn is_hop_by_hop(name: &str) -> bool {
    matches!(name, "connection" | "keep-alive" | "te" | "trailer" | "transfer-encoding" | "upgrade")
        || name.starts_with("proxy-")
}

/// Whether a client header survives the hop to the upstream.
///
/// [`super::should_forward_header`] already drops `host` (the upstream URL
/// decides it), `accept-encoding` (so the relay's own HTTP client, not the
/// caller, controls compression) and the browser↔dinotty pair `origin` /
/// `sec-fetch-*` - those describe the caller's relationship to *the hub*, and
/// forwarding them would make a dinotty upstream judge a request that never
/// came from a browser. On top of those the relay drops:
///
/// - `authorization`: the caller's credential is the hub's own; the upstream
///   gets the roster token instead (see [`forward_http`]);
/// - `cookie`: the relay crosses a trust boundary. The caller's cookies were
///   issued by *this* hub for *this* hub's origin, and the upstream is a
///   different machine - so forwarding them leaks the hub's session credential
///   to a host that has no business seeing it. The upstream gains nothing
///   either: the relay authenticates with the roster token. This is the one
///   place the relay is deliberately *less* transparent than `/preview/`, which
///   forwards cookies because it drives a dev server the user is logged into;
/// - `content-length`: the body is streamed with an unknown size and reqwest
///   frames it itself. A length header next to a stream is how a body gets
///   truncated;
/// - [`RELAY_CSRF_HEADER`]: hub-internal signalling, not the upstream's
///   business.
fn should_forward_header(name: &str) -> bool {
    !is_hop_by_hop(name)
        && name != RELAY_CSRF_HEADER
        && name != RELAY_PREFIX_HEADER
        && !matches!(name, "authorization" | "cookie" | "content-length")
        && super::should_forward_header(name)
}

/// Methods that must carry [`RELAY_CSRF_HEADER`].
///
/// The exempt set is the read-only one the frontend issues without any custom
/// header; every other method can have a side effect on the upstream, so the
/// caller has to prove it is not a cross-site `no-cors` request.
fn needs_csrf_header(method: &Method) -> bool {
    !matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS)
}

fn has_csrf_header(headers: &HeaderMap) -> bool {
    headers
        .get(RELAY_CSRF_HEADER)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| !v.trim().is_empty())
}

/// Paths that must always resolve against the *hub*, never be relayed.
///
/// In browser mode `apiUrl('/api/auth')` becomes `/__srv/<id>/api/auth`, and
/// relaying it would send the credentials to the upstream, which would set its
/// session cookie for the *upstream's* origin while the page stays on the
/// hub's - a login that looks like it worked and leaves the next request
/// unauthenticated anyway. There is nothing to log into remotely regardless:
/// the hub holds the upstream's token, so authentication always lands here.
///
/// `/api/auto-token` (loopback-only) and `/api/token-configured` (public) are
/// hub endpoints by `auth_middleware`'s own lists, and `/api/token*` /
/// `/api/tokens*` hand out the hub's credentials.
///
/// `rest` must already be the *resolved* path - see [`normalized_relay_path`].
/// Handing this the raw remainder is what let `api/plugins/../../../api/token`
/// through: no prefix here matches that string, but the upstream receives
/// `/api/token`.
fn is_hub_only_path(rest: &str) -> bool {
    // A trailing slash must not turn an excluded path into a relayable one.
    let path = rest.trim_end_matches('/');
    path == "api/auth"
        || path.starts_with("api/auth/")
        || path == "api/token"
        || path.starts_with("api/token/")
        || path == "api/auto-token"
        || path == "api/token-configured"
        // `/api/tokens` and `/api/tokens/:id`. The bare `starts_with` also
        // covers any future `api/tokens…` sibling, which is the safe side to
        // err on.
        || path.starts_with("api/tokens")
}

/// The path a relayed request will *actually* resolve to on the upstream.
///
/// The gate has to run on this rather than on the raw remainder, because
/// `Url::parse` - the very call [`forward_http`] builds the upstream URL with -
/// normalizes the path on the way: `.` and `..` segments, including their
/// `%2e` spellings, are collapsed before the request leaves the hub. So
/// `api/plugins/../../../api/token` arrives upstream as `/api/token`, while a
/// check against the raw string sees no `api/token` prefix anywhere and waves
/// it through - handing the caller the upstream's own credential.
///
/// Resolving here with that same parser is the point: the verdict and the
/// request cannot disagree about where the request goes. The origin is
/// irrelevant (only the path is normalized) and `.invalid` is reserved by
/// RFC 2606, so this never names a host that could be reached.
fn normalized_relay_path(rest: &str) -> Option<String> {
    let url = reqwest::Url::parse(&format!("http://relay.invalid/{rest}")).ok()?;
    Some(url.path().trim_start_matches('/').to_string())
}

fn forbidden(msg: &str) -> Response {
    (StatusCode::FORBIDDEN, msg.to_string()).into_response()
}

/// The relay's gate, in one place.
///
/// Order matters only for what the caller learns: the roster is consulted
/// last, so an unauthenticated caller cannot probe which ids exist, and a
/// *missing* id answers exactly like an id the roster no longer has.
///
/// The loopback test combines the address with
/// [`crate::auth::is_local_request`] rather than using the raw peer address:
/// behind a same-host tunnel every caller's peer is 127.0.0.1 and the request
/// arrives with a rewritten `Host` plus `X-Forwarded-*`, which is exactly the
/// shape that must authenticate. [`crate::auth::real_client_ip`] alone does not
/// close that (it only consults `X-Forwarded-For` for configured
/// `trusted_proxies`).
///
/// The rejection is boxed to keep the happy path small - `Response` is much
/// wider than the `RemoteServer` it competes with - matching how
/// [`super::extract_request`] reports its own failures.
fn authorized_target(
    req: &Request,
    real_ip: IpAddr,
    sessions: &SessionStore,
    token: &str,
    servers: &[RemoteServer],
    id: &str,
    rest: &str,
) -> Result<RemoteServer, Box<Response>> {
    if !crate::auth::is_local_request(req.headers(), real_ip)
        && !crate::auth::has_valid_auth(req, sessions, token)
    {
        tracing::warn!(
            "relay: reject {} {} from {real_ip} (no valid session or token)",
            req.method(),
            req.uri().path()
        );
        return Err(Box::new((StatusCode::UNAUTHORIZED, "relay: unauthorized").into_response()));
    }

    // Loopback is trusted, but not when the connection was scripted by a
    // website in the local user's browser - the same rule `/preview/` applies.
    if crate::auth::is_cross_site_browser_request(req.headers()) {
        tracing::warn!(
            "relay: reject cross-site browser request to {} (origin {:?})",
            req.uri().path(),
            req.headers().get(header::ORIGIN).and_then(|v| v.to_str().ok())
        );
        return Err(Box::new(forbidden("Cross-site requests are not allowed")));
    }

    // Resolve before judging: `is_hub_only_path` must see the path the upstream
    // will see, not the one the caller spelled.
    let Some(resolved) = normalized_relay_path(rest) else {
        return Err(Box::new((StatusCode::BAD_REQUEST, "malformed relay path").into_response()));
    };
    if is_hub_only_path(&resolved) {
        tracing::warn!(
            "relay: refuse hub-only path {} (resolves to {resolved}, id {id})",
            req.uri().path()
        );
        return Err(Box::new(forbidden("This endpoint is not relayed; use it on the hub")));
    }

    if needs_csrf_header(req.method()) && !has_csrf_header(req.headers()) {
        tracing::warn!(
            "relay: reject {} {} without the {RELAY_CSRF_HEADER} header",
            req.method(),
            req.uri().path()
        );
        return Err(Box::new(forbidden("Missing X-Dinotty-Relay header")));
    }

    servers.iter().find(|s| s.id == id).cloned().ok_or_else(|| {
        // Deliberately terse and identical to a malformed id: the roster is
        // not the caller's to enumerate.
        Box::new((StatusCode::NOT_FOUND, "Unknown server").into_response())
    })
}

/// A roster `url` reduced to a scheme+authority origin.
///
/// The roster is documented as storing a normalized origin, but the relay does
/// not take that on faith: it parses and rebuilds, so a hand-edited
/// `settings.json` can neither smuggle a path into the target nor make the
/// relay carry a `user:pass@` credential the roster never validated.
fn upstream_origin(raw: &str) -> Option<String> {
    let url = reqwest::Url::parse(raw.trim()).ok()?;
    if url.scheme() != "http" && url.scheme() != "https" {
        return None;
    }
    if matches!(url.host_str(), None | Some("")) {
        return None;
    }
    Some(url.origin().ascii_serialization())
}

/// The WebSocket URL for the same origin and remainder.
///
/// `origin` comes from [`upstream_origin`], so the scheme is always http(s)
/// and the mapping to ws(s) is total.
fn upstream_ws_url(origin: &str, rest: &str, query: Option<&str>) -> Option<String> {
    let base = match origin.split_once("://") {
        Some(("http", host)) => format!("ws://{host}"),
        Some(("https", host)) => format!("wss://{host}"),
        _ => return None,
    };
    let query = query.map_or(String::new(), |q| format!("?{q}"));
    Some(format!("{base}/{rest}{query}"))
}

fn bad_gateway(msg: String) -> Response {
    tracing::error!("relay: {msg}");
    (StatusCode::BAD_GATEWAY, msg).into_response()
}

/// Forward a non-WebSocket relayed request to the roster server named in the
/// path.
///
/// The gate is [`authorized_target`]; everything below it is transport.
pub async fn relay_http_handler(
    Path(id): Path<String>,
    State(settings): State<SettingsState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(sessions): State<Arc<SessionStore>>,
    State(auth_token): State<Arc<tokio::sync::RwLock<String>>>,
    req: Request,
) -> Response {
    // The dispatcher already parsed this out of the same path; re-reading it
    // here is what keeps one gate for all three `/__srv` route shapes.
    let path = req.uri().path().to_string();
    let Some((_, rest)) = parse_relay_path(&path) else {
        return (StatusCode::BAD_REQUEST, "Malformed relay path").into_response();
    };

    let hub_token = auth_token.read().await.clone();
    let (servers, real_ip) = {
        let s = settings.read().await;
        let ip = crate::auth::real_client_ip(req.headers(), addr.ip(), &s.auth.trusted_proxies);
        (s.remote_servers.clone(), ip)
    };

    let target = match authorized_target(&req, real_ip, &sessions, &hub_token, &servers, &id, rest)
    {
        Ok(t) => t,
        Err(denied) => return *denied,
    };
    let Some(origin) = upstream_origin(&target.url) else {
        return bad_gateway(format!("server '{id}' has no usable http(s) url"));
    };
    // Empty upstream token means the upstream runs unauthenticated; injecting
    // `Bearer ` there would only add a header that authenticates nothing.
    let upstream_token = target.token.as_ref().map_or("", SensitiveString::expose);

    forward_http(req, &origin, rest, upstream_token, &id).await
}

/// Copy `req` to `origin/rest` and stream the answer back.
///
/// The body is streamed in both directions rather than buffered: the relayed
/// traffic includes workspace uploads, and the buffered `/preview/` path's
/// 10 MB ceiling does not exist on the hub's own upload route, so imposing it
/// here would break exactly the calls the relay exists to carry.
#[expect(clippy::expect_used, reason = "an axum `Method` always holds a valid method token")]
async fn forward_http(
    req: Request,
    origin: &str,
    rest: &str,
    upstream_token: &str,
    id: &str,
) -> Response {
    let query = req.uri().query().map_or(String::new(), |q| format!("?{q}"));
    let Ok(target_url) = reqwest::Url::parse(&format!("{origin}/{rest}{query}")) else {
        return (StatusCode::BAD_REQUEST, "Cannot build the upstream url").into_response();
    };

    let method = req.method().clone();
    let is_event_stream = req
        .headers()
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.contains("text/event-stream"));
    let (parts, body) = req.into_parts();
    let headers = parts.headers;
    // `content-length: 0` is the only positive proof that there is nothing to
    // forward. The inverse rule ("no length, no body") would silently drop the
    // body of an HTTP/2 request, which may carry one with neither
    // `content-length` nor `transfer-encoding`; the cost of erring the other
    // way is one empty `chunked` frame on a bodyless request.
    let has_body = headers.get(header::CONTENT_LENGTH).is_none_or(|v| v.as_bytes() != b"0");

    // Both clients pin `redirect::Policy::none()`: following a redirect would
    // let an upstream steer the hub at a host the roster never named. The
    // streaming one is used for `text/event-stream`, which the 30s timeout on
    // the regular client would cut off mid-stream.
    let client =
        if is_event_stream { &*super::HTTP_CLIENT_STREAMING } else { &*super::HTTP_CLIENT };
    let mut proxy_req = client.request(
        reqwest::Method::from_bytes(method.as_str().as_bytes())
            .expect("an axum `Method` always holds a valid method token"),
        target_url,
    );
    for (name, value) in &headers {
        if !should_forward_header(name.as_str()) {
            continue;
        }
        if let Ok(v) = value.to_str() {
            proxy_req = proxy_req.header(name.as_str(), v);
        }
    }
    if !upstream_token.is_empty() {
        proxy_req = proxy_req.header(header::AUTHORIZATION, format!("Bearer {upstream_token}"));
    }
    // Injected last so a client-supplied value can never steer the remote's
    // rewrite prefixes.
    proxy_req = proxy_req.header(RELAY_PREFIX_HEADER, format!("{RELAY_PREFIX}/{id}"));
    if has_body {
        proxy_req = proxy_req.body(reqwest::Body::wrap_stream(body.into_data_stream()));
    }

    let upstream = match proxy_req.send().await {
        Ok(r) => r,
        Err(e) => {
            return bad_gateway(format!("cannot reach {origin}: {e}"));
        }
    };
    relay_response(upstream)
}

/// Hand the upstream's answer back, minus the hop-by-hop headers.
///
/// Straight copy otherwise: a dinotty upstream's `set-cookie`, `location` and
/// `content-length` describe the same resources the caller asked for, and
/// rewriting them would break the very identity the relay is preserving.
#[expect(
    clippy::expect_used,
    reason = "every header is copied from a parsed upstream response and body building is infallible"
)]
fn relay_response(upstream: reqwest::Response) -> Response {
    let mut builder = Response::builder().status(upstream.status().as_u16());
    for (name, value) in upstream.headers() {
        if is_hop_by_hop(name.as_str()) {
            continue;
        }
        builder = builder.header(name, value);
    }
    let stream = upstream.bytes_stream().map(|r| r.map_err(std::io::Error::other));
    builder.body(Body::from_stream(stream)).expect("headers come from a parsed upstream response")
}

/// Forward a relayed WebSocket upgrade.
///
/// Same gate as the HTTP path, run before anything is handed to
/// [`super::proxy_websocket`]: that function's own `check_ws_origin` is
/// currently stubbed to always allow (`crate::auth::check_ws_origin`), so it
/// must not carry any of the relay's security weight.
pub async fn relay_ws_handler(
    Path(id): Path<String>,
    State(settings): State<SettingsState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(sessions): State<Arc<SessionStore>>,
    State(auth_token): State<Arc<tokio::sync::RwLock<String>>>,
    req: Request,
) -> Response {
    let path = req.uri().path().to_string();
    let Some((_, rest)) = parse_relay_path(&path) else {
        return (StatusCode::BAD_REQUEST, "Malformed relay path").into_response();
    };

    let hub_token = auth_token.read().await.clone();
    let (servers, allowed_origins, trusted_proxies, real_ip) = {
        let s = settings.read().await;
        let ip = crate::auth::real_client_ip(req.headers(), addr.ip(), &s.auth.trusted_proxies);
        (
            s.remote_servers.clone(),
            s.auth.allowed_origins.clone(),
            s.auth.trusted_proxies.clone(),
            ip,
        )
    };

    let target = match authorized_target(&req, real_ip, &sessions, &hub_token, &servers, &id, rest)
    {
        Ok(t) => t,
        Err(denied) => return *denied,
    };
    let Some(origin) = upstream_origin(&target.url) else {
        return bad_gateway(format!("server '{id}' has no usable http(s) url"));
    };
    let Some(ws_url) = upstream_ws_url(&origin, rest, req.uri().query()) else {
        return bad_gateway(format!("cannot build a websocket url for '{id}'"));
    };
    // Injected last by `proxy_websocket`, so a `sec-websocket-*` header the
    // caller happened to send cannot shadow the credential.
    let inject_headers: Vec<(String, String)> =
        match target.token.as_ref().map_or("", SensitiveString::expose) {
            "" => Vec::new(),
            t => vec![(header::AUTHORIZATION.to_string(), format!("Bearer {t}"))],
        };

    // `proxy_websocket` forwards `cookie` on purpose - `/preview/` shares it,
    // and there the cookie belongs to the server being previewed. Here it does
    // not: the cookie was issued by this hub for this hub's origin, and the
    // upstream is a different machine. Strip it from the request *before*
    // handing it over, rather than adding a relay/preview switch to a function
    // that would then need a flag to keep its existing callers correct.
    let mut req = req;
    req.headers_mut().remove(header::COOKIE);

    super::proxy_websocket(req, ws_url, &allowed_origins, &trusted_proxies, &inject_headers).await
}

/// Single entry point for all three `/__srv` route shapes
/// (`/:id`, `/:id/`, `/:id/*rest`).
///
/// axum dispatches on a route pattern, but the same relay has to serve the
/// server root and every path below it, and only one of those can extract the
/// id positionally. Parsing the path here keeps one implementation for all
/// three and mirrors how [`crate::proxy::proxy_handler_wildcard`] already
/// handles its own wildcard.
///
/// The WebSocket/HTTP split is a header check, so one handler covers both.
pub async fn relay_dispatch_handler(
    State(settings): State<SettingsState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(sessions): State<Arc<SessionStore>>,
    State(auth_token): State<Arc<tokio::sync::RwLock<String>>>,
    req: Request,
) -> Response {
    let Some((id, _rest)) = parse_relay_path(req.uri().path()) else {
        return (StatusCode::BAD_REQUEST, "malformed relay path").into_response();
    };
    let is_websocket = req
        .headers()
        .get(header::UPGRADE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.eq_ignore_ascii_case("websocket"));

    let path = Path(id.to_string());
    if is_websocket {
        relay_ws_handler(
            path,
            State(settings),
            ConnectInfo(addr),
            State(sessions),
            State(auth_token),
            req,
        )
        .await
    } else {
        relay_http_handler(
            path,
            State(settings),
            ConnectInfo(addr),
            State(sessions),
            State(auth_token),
            req,
        )
        .await
    }
}

#[cfg(test)]
#[path = "relay_tests.rs"]
mod tests;
