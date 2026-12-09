#![allow(
    clippy::too_many_lines,
    clippy::unused_async,
    clippy::needless_pass_by_value,
    clippy::missing_errors_doc,
    clippy::missing_panics_doc,
    clippy::manual_let_else,
    clippy::format_push_string
)]
use axum::{
    extract::{FromRef, Path, State},
    http::StatusCode,
    middleware,
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use dashmap::DashMap;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::RwLock;
use tracing::{error, info};

use crate::agent::{self, AgentState};
use crate::error::AppError;
use crate::mcp::transport::{self, McpState, SseState};
use crate::session::SessionManager;
use crate::settings::{config_dir, SettingsState};
use crate::workspace;

/// An agent token with capabilities and scopes, as persisted in `tokens.json`.
///
/// This is the on-disk record: it keeps the hash that authentication compares
/// against, so it must never be serialized into an HTTP response or a log.
/// [`AgentTokenView`] is the wire shape the token API returns.
#[derive(Clone, Serialize, Deserialize)]
pub struct AgentToken {
    pub id: String,
    pub name: String,
    pub token_hash: String,
    pub token_prefix: String,
    pub capabilities: HashSet<String>,
    #[serde(default)]
    pub scopes: HashMap<String, Vec<String>>,
    pub created_at: u64,
    #[serde(default)]
    pub expires_at: Option<u64>,
    #[serde(default)]
    pub last_used_at: Option<u64>,
    #[serde(default)]
    pub description: String,
}

/// The on-disk record keeps the hash, but a `{:?}` of it must not.
impl std::fmt::Debug for AgentToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AgentToken")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("token_hash", &"<redacted>")
            .field("token_prefix", &self.token_prefix)
            .field("capabilities", &self.capabilities)
            .field("scopes", &self.scopes)
            .field("created_at", &self.created_at)
            .field("expires_at", &self.expires_at)
            .field("last_used_at", &self.last_used_at)
            .field("description", &self.description)
            .finish()
    }
}

/// An [`AgentToken`] as the token API returns it: the metadata only, never the
/// `token_hash` that stays in `tokens.json`.
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Clone, Debug, Serialize)]
pub struct AgentTokenView {
    pub id: String,
    pub name: String,
    pub token_prefix: String,
    pub capabilities: HashSet<String>,
    pub scopes: HashMap<String, Vec<String>>,
    #[cfg_attr(feature = "typegen", ts(type = "number"))]
    pub created_at: u64,
    #[cfg_attr(feature = "typegen", ts(type = "number | null"))]
    pub expires_at: Option<u64>,
    #[cfg_attr(feature = "typegen", ts(type = "number | null"))]
    pub last_used_at: Option<u64>,
    pub description: String,
}

impl From<&AgentToken> for AgentTokenView {
    fn from(token: &AgentToken) -> Self {
        Self {
            id: token.id.clone(),
            name: token.name.clone(),
            token_prefix: token.token_prefix.clone(),
            capabilities: token.capabilities.clone(),
            scopes: token.scopes.clone(),
            created_at: token.created_at,
            expires_at: token.expires_at,
            last_used_at: token.last_used_at,
            description: token.description.clone(),
        }
    }
}

impl From<AgentToken> for AgentTokenView {
    fn from(token: AgentToken) -> Self {
        Self::from(&token)
    }
}

/// Response of `POST /api/tokens`: the raw token is shown once.
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize)]
pub struct CreateTokenResponse {
    pub token: String,
    pub token_info: AgentTokenView,
}

/// Response of `GET /api/tokens`.
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize)]
pub struct TokenListResponse {
    pub tokens: Vec<AgentTokenView>,
}

/// Minimal token info stored in request extensions for handler extraction.
#[derive(Clone, Debug)]
pub struct TokenInfo {
    pub token_id: String,
    pub is_global: bool,
    pub capabilities: HashSet<String>,
    pub scopes: HashMap<String, Vec<String>>,
}

impl TokenInfo {
    /// Global token has all capabilities.
    #[must_use]
    pub fn global() -> Self {
        let caps: HashSet<String> =
            ALL_CAPABILITIES.iter().map(std::string::ToString::to_string).collect();
        Self {
            token_id: "global".into(),
            is_global: true,
            capabilities: caps,
            scopes: HashMap::new(),
        }
    }

    #[must_use]
    pub fn has_capability(&self, cap: &str) -> bool {
        self.is_global || self.capabilities.contains(cap)
    }

    #[must_use]
    pub fn check_scope(&self, cap: &str, resource: &str) -> bool {
        if self.is_global {
            return true;
        }
        if !self.capabilities.contains(cap) {
            return false;
        }
        match self.scopes.get(cap) {
            Some(scopes) => scopes.iter().any(|s| s == resource),
            None => true, // no scope restriction = allowed
        }
    }

    /// Path variant of [`Self::check_scope`] for workspace capabilities.
    /// Each scope entry is a directory (`~` expanded, canonicalized); `path`
    /// must be inside (or equal to) one of them. Unresolvable entries are
    /// skipped. `path` is expected to be already canonicalized by the caller.
    #[must_use]
    pub fn check_path_scope(&self, cap: &str, path: &std::path::Path) -> bool {
        if self.is_global {
            return true;
        }
        if !self.capabilities.contains(cap) {
            return false;
        }
        match self.scopes.get(cap) {
            None => true, // no scope restriction = allowed
            Some(scopes) => scopes.iter().any(|s| {
                let expanded = if let Some(rest) = s.strip_prefix("~/") {
                    dirs::home_dir().map_or_else(|| PathBuf::from(s), |h| h.join(rest))
                } else {
                    PathBuf::from(s)
                };
                match expanded.canonicalize() {
                    Ok(dir) => path.starts_with(&dir),
                    Err(_) => false,
                }
            }),
        }
    }
}

pub const ALL_CAPABILITIES: &[&str] = &[
    "terminal:read",
    "terminal:write",
    "terminal:create",
    "terminal:kill",
    "workspace:read",
    "workspace:write",
    "workspace:execute",
    "plugin:exec",
    "settings:read",
    "settings:write",
];

fn tokens_path() -> PathBuf {
    config_dir().join("tokens.json")
}

fn now_unix() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

/// SHA-256 hash for token strings.
fn hash_token(token: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());
    hex_encode(&hasher.finalize())
}

fn generate_token_string() -> String {
    use rand::RngExt;
    let mut rng = rand::rng();
    let bytes: Vec<u8> = (0..32).map(|_| rng.random::<u8>()).collect();
    format!("dnt_{}", hex_encode(&bytes))
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(s, "{b:02x}");
    }
    s
}

pub struct TokenManager {
    tokens: DashMap<String, AgentToken>,
    revoked: DashMap<String, u64>,
    global_token: Arc<RwLock<String>>,
}

pub type TokenState = Arc<TokenManager>;

impl TokenManager {
    #[must_use]
    pub fn new(global_token: Arc<RwLock<String>>) -> Self {
        let mgr = Self { tokens: DashMap::new(), revoked: DashMap::new(), global_token };
        mgr.load();
        mgr
    }

    fn load(&self) {
        let path = tokens_path();
        if !path.exists() {
            return;
        }
        match std::fs::read_to_string(&path) {
            Ok(data) => match serde_json::from_str::<Vec<AgentToken>>(&data) {
                Ok(tokens) => {
                    for t in tokens {
                        self.tokens.insert(t.id.clone(), t);
                    }
                    info!("Loaded {} agent tokens", self.tokens.len());
                }
                Err(e) => error!("parse tokens: {}", e),
            },
            Err(e) => error!("read tokens: {}", e),
        }
    }

    fn save(&self) -> Result<(), String> {
        let dir = config_dir();
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let tokens: Vec<AgentToken> = self.tokens.iter().map(|e| e.value().clone()).collect();
        let json = serde_json::to_string_pretty(&tokens).map_err(|e| e.to_string())?;
        std::fs::write(tokens_path(), json).map_err(|e| e.to_string())
    }

    /// Create a new agent token. Returns (`raw_token_string`, `agent_token`).
    pub fn create(
        &self,
        name: String,
        description: String,
        capabilities: HashSet<String>,
        scopes: HashMap<String, Vec<String>>,
        expires_in: Option<u64>,
    ) -> Result<(String, AgentToken), String> {
        let raw = generate_token_string();
        let hash = hash_token(&raw);
        let prefix = raw[..12.min(raw.len())].to_string();

        let id = uuid::Uuid::new_v4().to_string();
        let now = now_unix();
        let agent_token = AgentToken {
            id: id.clone(),
            name,
            token_hash: hash,
            token_prefix: format!("{prefix}..."),
            capabilities,
            scopes,
            created_at: now,
            expires_at: expires_in.map(|s| now + s),
            last_used_at: None,
            description,
        };
        self.tokens.insert(id, agent_token.clone());
        self.save()?;
        Ok((raw, agent_token))
    }

    #[must_use]
    pub fn list(&self) -> Vec<AgentToken> {
        self.tokens.iter().map(|e| e.value().clone()).collect()
    }

    #[must_use]
    pub fn get(&self, id: &str) -> Option<AgentToken> {
        self.tokens.get(id).map(|e| e.value().clone())
    }

    pub fn update(
        &self,
        id: &str,
        name: Option<String>,
        capabilities: Option<HashSet<String>>,
        scopes: Option<HashMap<String, Vec<String>>>,
    ) -> Result<AgentToken, String> {
        let mut entry = self.tokens.get_mut(id).ok_or("token not found")?;
        if let Some(n) = name {
            entry.name = n;
        }
        if let Some(c) = capabilities {
            entry.capabilities = c;
        }
        if let Some(s) = scopes {
            entry.scopes = s;
        }
        let token = entry.value().clone();
        drop(entry);
        self.save()?;
        Ok(token)
    }

    pub fn revoke(&self, id: &str) -> Result<(), String> {
        let token = self.tokens.remove(id).map(|(_, t)| t).ok_or("token not found")?;
        self.revoked.insert(token.token_hash, now_unix());
        self.save()?;
        Ok(())
    }

    /// Validate a raw token string. Returns `TokenInfo` if valid.
    #[must_use]
    pub fn validate(&self, raw: &str) -> Option<TokenInfo> {
        // Check global token first
        let global = self.global_token.try_read().ok()?;
        if !global.is_empty() && crate::auth::constant_time_eq(raw, &global) {
            return Some(TokenInfo::global());
        }

        // Hash and look up
        let hash = hash_token(raw);
        let entry = self.tokens.iter().find(|e| e.value().token_hash == hash)?;
        let token = entry.value();

        // Check revoked
        if self.revoked.contains_key(&hash) {
            return None;
        }

        // Check expired
        if let Some(exp) = token.expires_at {
            if now_unix() > exp {
                return None;
            }
        }

        Some(TokenInfo {
            token_id: token.id.clone(),
            is_global: false,
            capabilities: token.capabilities.clone(),
            scopes: token.scopes.clone(),
        })
    }

    /// Update `last_used_at` for a token by hash.
    pub fn touch(&self, raw: &str) {
        let hash = hash_token(raw);
        if let Some(mut entry) = self.tokens.iter_mut().find(|e| e.value().token_hash == hash) {
            entry.last_used_at = Some(now_unix());
        }
    }

    pub fn start_cleanup_task(self: &Arc<Self>) {
        let mgr = Arc::clone(self);
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(std::time::Duration::from_hours(1));
            loop {
                interval.tick().await;
                let now = now_unix();
                // Remove expired tokens
                let expired: Vec<String> = mgr
                    .tokens
                    .iter()
                    .filter_map(|e| {
                        let t = e.value();
                        if t.expires_at.is_some_and(|exp| now > exp) {
                            Some(t.id.clone())
                        } else {
                            None
                        }
                    })
                    .collect();
                for id in expired {
                    if let Some((_, token)) = mgr.tokens.remove(&id) {
                        info!("Expired token removed: {}", token.name);
                    }
                }
                // Clean revoked entries older than 24h
                let old_revoked: Vec<String> =
                    mgr.revoked
                        .iter()
                        .filter_map(|e| {
                            if now - *e.value() > 86400 {
                                Some(e.key().clone())
                            } else {
                                None
                            }
                        })
                        .collect();
                for key in old_revoked {
                    mgr.revoked.remove(&key);
                }
            }
        });
    }
}

// ── Sessions Token Middleware ──

/// State for the sessions token middleware, holding both the global token and token manager.
#[derive(Clone)]
pub struct SessionsAuthState {
    pub global_token: Arc<tokio::sync::RwLock<String>>,
    pub tokens: TokenState,
    pub sessions: std::sync::Arc<crate::auth::session::SessionStore>,
}

/// Middleware that validates tokens and injects `TokenInfo` into request extensions.
/// Dual-track: accepts agent Bearer (with capability), global Bearer (full caps),
/// `?token=` query param (browser WS compatibility), or a valid session cookie.
///
/// These routes are exempt from the outer `auth_middleware` (which would reject
/// agent tokens), so the cookie check cannot be delegated - it happens here.
/// WS upgrade requests additionally MUST carry a Bearer header or `?token=`
/// query param - otherwise 401.
pub async fn sessions_token_middleware(
    State(auth): State<SessionsAuthState>,
    mut request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    // Extract Bearer token from Authorization header
    let bearer = request
        .headers()
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(str::trim);

    // Fall back to ?token= query param (browser WS clients can't set headers)
    let query_token = request.uri().query().and_then(|q| {
        q.split('&').find_map(|pair| {
            let (k, v) = pair.split_once('=')?;
            if k == "token" {
                Some(v.to_string())
            } else {
                None
            }
        })
    });

    let raw_token = bearer.or(query_token.as_deref());

    let Some(raw_token) = raw_token else {
        // No Bearer and no ?token= query param.
        let is_ws_upgrade = request
            .headers()
            .get(axum::http::header::UPGRADE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.eq_ignore_ascii_case("websocket"));
        if is_ws_upgrade {
            // WS routes are in the outer auth_middleware exempt list, so we can't
            // assume a session cookie was validated. Require explicit token.
            return AppError::new(
                StatusCode::UNAUTHORIZED,
                "UNAUTHORIZED",
                "WS requires Bearer or ?token= query param",
            )
            .into_response();
        }
        // HTTP request without token: validate the session cookie directly.
        // These routes are exempt from the outer `auth_middleware`, so the
        // cookie check cannot be delegated to it.
        if crate::auth::has_valid_session_cookie(&request, &auth.sessions) {
            request.extensions_mut().insert(TokenInfo::global());
            return next.run(request).await;
        }
        return AppError::new(
            StatusCode::UNAUTHORIZED,
            "UNAUTHORIZED",
            "Missing or invalid credentials",
        )
        .into_response();
    };

    // Check global token first
    {
        let global = auth.global_token.read().await;
        if !global.is_empty() && crate::auth::constant_time_eq(raw_token, &global) {
            request.extensions_mut().insert(TokenInfo::global());
            return next.run(request).await;
        }
    }

    // Check agent token
    match auth.tokens.validate(raw_token) {
        Some(info) => {
            auth.tokens.touch(raw_token);
            request.extensions_mut().insert(info);
            next.run(request).await
        }
        None => AppError::new(StatusCode::UNAUTHORIZED, "UNAUTHORIZED", "Invalid or expired token")
            .into_response(),
    }
}

// ── HTTP Handlers ──

#[derive(Deserialize)]
pub struct CreateTokenRequest {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub capabilities: HashSet<String>,
    #[serde(default)]
    pub scopes: HashMap<String, Vec<String>>,
    #[serde(default)]
    pub expires_in: Option<u64>,
}

#[derive(Deserialize)]
pub struct UpdateTokenRequest {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub capabilities: Option<HashSet<String>>,
    #[serde(default)]
    pub scopes: Option<HashMap<String, Vec<String>>>,
}

pub async fn create_token(
    State(state): State<TokenState>,
    axum::Extension(token_info): axum::Extension<TokenInfo>,
    Json(req): Json<CreateTokenRequest>,
) -> impl IntoResponse {
    // Check capability
    if !token_info.has_capability("settings:write") {
        return AppError::new(
            StatusCode::FORBIDDEN,
            "CAPABILITY_DENIED",
            "Token lacks settings:write capability",
        )
        .into_response();
    }

    // Validate capabilities
    let valid_caps: HashSet<&str> = ALL_CAPABILITIES.iter().copied().collect();
    for cap in &req.capabilities {
        if !valid_caps.contains(cap.as_str()) {
            return AppError::new(
                StatusCode::BAD_REQUEST,
                "INVALID_REQUEST",
                format!("unknown capability: {cap}"),
            )
            .into_response();
        }
    }

    match state.create(req.name, req.description, req.capabilities, req.scopes, req.expires_in) {
        Ok((raw, token)) => (
            StatusCode::CREATED,
            Json(CreateTokenResponse { token: raw, token_info: AgentTokenView::from(token) }),
        )
            .into_response(),
        Err(e) => {
            AppError::new(StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL_ERROR", e).into_response()
        }
    }
}

pub async fn list_tokens(
    State(state): State<TokenState>,
    axum::Extension(token_info): axum::Extension<TokenInfo>,
) -> impl IntoResponse {
    if !token_info.has_capability("settings:read") {
        return AppError::new(
            StatusCode::FORBIDDEN,
            "CAPABILITY_DENIED",
            "Token lacks settings:read capability",
        )
        .into_response();
    }
    let tokens: Vec<AgentTokenView> = state.list().iter().map(AgentTokenView::from).collect();
    Json(TokenListResponse { tokens }).into_response()
}

pub async fn get_token_detail(
    State(state): State<TokenState>,
    axum::Extension(token_info): axum::Extension<TokenInfo>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    if !token_info.has_capability("settings:read") {
        return AppError::new(
            StatusCode::FORBIDDEN,
            "CAPABILITY_DENIED",
            "Token lacks settings:read capability",
        )
        .into_response();
    }
    match state.get(&id) {
        Some(t) => Json(AgentTokenView::from(t)).into_response(),
        None => AppError::not_found("NOT_FOUND", "token not found").into_response(),
    }
}

pub async fn update_token(
    State(state): State<TokenState>,
    axum::Extension(token_info): axum::Extension<TokenInfo>,
    Path(id): Path<String>,
    Json(req): Json<UpdateTokenRequest>,
) -> impl IntoResponse {
    if !token_info.has_capability("settings:write") {
        return AppError::new(
            StatusCode::FORBIDDEN,
            "CAPABILITY_DENIED",
            "Token lacks settings:write capability",
        )
        .into_response();
    }
    match state.update(&id, req.name, req.capabilities, req.scopes) {
        Ok(t) => Json(AgentTokenView::from(t)).into_response(),
        Err(e) => AppError::not_found("NOT_FOUND", e).into_response(),
    }
}

pub async fn revoke_token(
    State(state): State<TokenState>,
    axum::Extension(token_info): axum::Extension<TokenInfo>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    if !token_info.has_capability("settings:write") {
        return AppError::new(
            StatusCode::FORBIDDEN,
            "CAPABILITY_DENIED",
            "Token lacks settings:write capability",
        )
        .into_response();
    }
    match state.revoke(&id) {
        Ok(()) => StatusCode::OK.into_response(),
        Err(e) => AppError::not_found("NOT_FOUND", e).into_response(),
    }
}

/// Routes gated by [`sessions_token_middleware`], shared by every host.
///
/// The sessions run/send/read/viewer endpoints, the events socket, token
/// management, and the MCP transport accept agent tokens, so they sit behind
/// this middleware instead of the host's outer `auth_middleware`. The layer
/// wraps only the routes registered before it, which is why the group is built
/// in one place: a host that mounted one of these routes on its own would
/// publish it without the auth check.
///
/// Unlike the other shared builders this one takes the host state by value:
/// axum 0.7's `middleware::from_fn` fixes the middleware state to `()`, so the
/// layer needs the concrete [`SessionsAuthState`]. It is derived from the host
/// state through `FromRef`, the same adapter the other builders rely on, and
/// the hosts no longer assemble it by hand.
pub fn router<S>(state: S) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
    SessionsAuthState: FromRef<S>,
    AgentState: FromRef<S>,
    SettingsState: FromRef<S>,
    Arc<SessionManager>: FromRef<S>,
    TokenState: FromRef<S>,
    McpState: FromRef<S>,
    Arc<SseState>: FromRef<S>,
{
    Router::new()
        .route("/api/sessions/:pane_id/run", post(agent::sessions_run))
        .route("/api/sessions/:pane_id/send", post(agent::sessions_send))
        .route("/api/sessions/:pane_id/read", get(agent::sessions_read))
        .route("/api/sessions/:pane_id/viewer", post(workspace::open_viewer_handler))
        .route("/ws/events", get(agent::events_ws_handler))
        .route("/api/tokens", post(create_token).get(list_tokens))
        .route("/api/tokens/:id", get(get_token_detail).put(update_token).delete(revoke_token))
        .route("/mcp/sse", get(transport::mcp_sse_handler))
        .route("/mcp/message", post(transport::mcp_message_handler))
        .layer(middleware::from_fn_with_state(
            SessionsAuthState::from_ref(&state),
            sessions_token_middleware,
        ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_manager() -> Arc<TokenManager> {
        Arc::new(TokenManager::new(Arc::new(RwLock::new("test-global-token".into()))))
    }

    fn sample_token() -> AgentToken {
        AgentToken {
            id: "token-id".into(),
            name: "sample".into(),
            token_hash: "deadbeef".into(),
            token_prefix: "dnt_1234...".into(),
            capabilities: ["terminal:read".to_string()].into_iter().collect(),
            scopes: HashMap::new(),
            created_at: 1,
            expires_at: None,
            last_used_at: None,
            description: String::new(),
        }
    }

    #[test]
    fn test_debug_redacts_token_hash() {
        let rendered = format!("{:?}", sample_token());
        assert!(!rendered.contains("deadbeef"), "debug output leaked the hash: {rendered}");
        assert!(rendered.contains("<redacted>"), "debug output should mark the hash: {rendered}");
    }

    #[test]
    fn test_view_omits_token_hash_but_persisted_record_keeps_it() {
        let token = sample_token();

        // The on-disk record keeps the hash used for authentication.
        let persisted = serde_json::to_value(&token).unwrap();
        assert_eq!(persisted["token_hash"], "deadbeef");

        // The wire view does not.
        let view = serde_json::to_value(AgentTokenView::from(&token)).unwrap();
        assert!(view.get("token_hash").is_none(), "the token view serialized the hash: {view}");
        assert_eq!(view["id"], "token-id");
        assert_eq!(view["token_prefix"], "dnt_1234...");
    }

    #[test]
    fn test_create_and_validate() {
        let mgr = make_manager();
        let caps: HashSet<String> =
            ["terminal:read", "terminal:write"].iter().map(|s| s.to_string()).collect();
        let (raw, token) =
            mgr.create("test".into(), "desc".into(), caps, HashMap::new(), None).unwrap();
        assert!(raw.starts_with("dnt_"));
        assert_eq!(token.name, "test");

        // Validate with the raw token
        let info = mgr.validate(&raw).unwrap();
        assert!(!info.is_global);
        assert!(info.has_capability("terminal:read"));
        assert!(info.has_capability("terminal:write"));
        assert!(!info.has_capability("workspace:write"));
    }

    #[test]
    fn test_validate_global_token() {
        let mgr = make_manager();
        let info = mgr.validate("test-global-token").unwrap();
        assert!(info.is_global);
        assert!(info.has_capability("terminal:read"));
        assert!(info.has_capability("workspace:write"));
    }

    #[test]
    fn test_revoke() {
        let mgr = make_manager();
        let caps: HashSet<String> = ["terminal:read"].iter().map(|s| s.to_string()).collect();
        let (raw, token) =
            mgr.create("test".into(), "".into(), caps, HashMap::new(), None).unwrap();
        assert!(mgr.validate(&raw).is_some());

        mgr.revoke(&token.id).unwrap();
        assert!(mgr.validate(&raw).is_none());
    }

    #[test]
    fn test_expiration() {
        let mgr = make_manager();
        let caps: HashSet<String> = ["terminal:read"].iter().map(|s| s.to_string()).collect();
        // expires_in=1 so it expires 1 second from now, then manually set to past
        let (raw, mut token) =
            mgr.create("test".into(), "".into(), caps, HashMap::new(), Some(1)).unwrap();
        // Manually set to past
        token.expires_at = Some(now_unix() - 10);
        mgr.tokens.insert(token.id.clone(), token);
        assert!(mgr.validate(&raw).is_none());
    }

    #[test]
    fn test_update() {
        let mgr = make_manager();
        let caps: HashSet<String> = ["terminal:read"].iter().map(|s| s.to_string()).collect();
        let (_, token) = mgr.create("test".into(), "".into(), caps, HashMap::new(), None).unwrap();

        let new_caps: HashSet<String> = ["workspace:read"].iter().map(|s| s.to_string()).collect();
        let updated = mgr.update(&token.id, Some("updated".into()), Some(new_caps), None).unwrap();
        assert_eq!(updated.name, "updated");
        assert!(updated.capabilities.contains("workspace:read"));
        assert!(!updated.capabilities.contains("terminal:read"));
    }

    #[test]
    fn test_scope_check() {
        let mut info = TokenInfo {
            token_id: "test".into(),
            is_global: false,
            capabilities: ["terminal:write"].iter().map(|s| s.to_string()).collect(),
            scopes: HashMap::new(),
        };
        // No scope restriction = allowed
        assert!(info.check_scope("terminal:write", "any-pane"));

        // With scope restriction
        info.scopes.insert("terminal:write".into(), vec!["pane-1".into()]);
        assert!(info.check_scope("terminal:write", "pane-1"));
        assert!(!info.check_scope("terminal:write", "pane-2"));
    }

    fn path_info(scope_dirs: Vec<String>) -> TokenInfo {
        let mut scopes: HashMap<String, Vec<String>> = HashMap::new();
        if !scope_dirs.is_empty() {
            scopes.insert("workspace:read".into(), scope_dirs);
        }
        TokenInfo {
            token_id: "test".into(),
            is_global: false,
            capabilities: ["workspace:read"].iter().map(|s| s.to_string()).collect(),
            scopes,
        }
    }

    #[test]
    fn test_path_scope_check() {
        let tmp = std::env::temp_dir().canonicalize().unwrap();
        let scoped = tmp.join("dinotty-path-scope-test");
        std::fs::create_dir_all(scoped.join("sub")).unwrap();
        let scoped = scoped.canonicalize().unwrap();

        // No scope restriction = allowed anywhere under sandbox
        let info = path_info(vec![]);
        assert!(info.check_path_scope("workspace:read", &tmp));

        // Scoped dir itself and children allowed; siblings denied
        let info = path_info(vec![scoped.to_string_lossy().into_owned()]);
        assert!(info.check_path_scope("workspace:read", &scoped));
        assert!(info.check_path_scope("workspace:read", &scoped.join("sub").join("f.txt")));
        assert!(!info.check_path_scope("workspace:read", &tmp));

        // Component-wise prefix: /tmp/x does not cover /tmp/x2
        let info = path_info(vec![scoped.to_string_lossy().into_owned()]);
        let sibling =
            scoped.with_file_name(format!("{}2", scoped.file_name().unwrap().to_string_lossy()));
        assert!(!info.check_path_scope("workspace:read", &sibling));

        // `~` expansion. Windows temp_dir() lives under the home directory,
        // so use a sibling of home to get a path guaranteed outside it.
        let home = dirs::home_dir().unwrap().canonicalize().unwrap();
        let info = path_info(vec!["~/".into()]);
        assert!(info.check_path_scope("workspace:read", &home));
        let outside_home = home.parent().unwrap().join("definitely-not-home");
        assert!(!info.check_path_scope("workspace:read", &outside_home));

        // Nonexistent scope entries are skipped
        let info = path_info(vec!["/nonexistent/dinotty-scope-dir".into()]);
        assert!(!info.check_path_scope("workspace:read", &tmp));

        // Global token always allowed
        assert!(TokenInfo::global().check_path_scope("workspace:read", &tmp));
    }
}
