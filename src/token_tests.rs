use super::*;

use crate::test_support::EnvGuard;

/// Redirect `config_dir()` at an isolated directory for the duration of a test.
///
/// `DINOTTY_CONFIG_DIR` is the only override that works on every platform
/// (Windows resolves the roaming `AppData` folder regardless of `HOME` or
/// `XDG_CONFIG_HOME`). The `EnvGuard` also serializes config-touching tests, so
/// no test observes another test's temporary directory.
struct IsolatedConfig {
    _env: EnvGuard,
    dir: tempfile::TempDir,
}

impl IsolatedConfig {
    fn new() -> Self {
        let env = EnvGuard::new(&["DINOTTY_CONFIG_DIR"]);
        let dir = tempfile::TempDir::new().unwrap();
        std::env::set_var("DINOTTY_CONFIG_DIR", dir.path());
        Self { _env: env, dir }
    }

    fn tokens_path(&self) -> PathBuf {
        self.dir.path().join("tokens.json")
    }
}

fn make_manager() -> (IsolatedConfig, Arc<TokenManager>) {
    let cfg = IsolatedConfig::new();
    let mgr = Arc::new(TokenManager::new(Arc::new(RwLock::new("test-global-token".into()))));
    (cfg, mgr)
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
    let (_cfg, mgr) = make_manager();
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
    let (_cfg, mgr) = make_manager();
    let info = mgr.validate("test-global-token").unwrap();
    assert!(info.is_global);
    assert!(info.has_capability("terminal:read"));
    assert!(info.has_capability("workspace:write"));
}

#[test]
fn test_revoke() {
    let (_cfg, mgr) = make_manager();
    let caps: HashSet<String> = ["terminal:read"].iter().map(|s| s.to_string()).collect();
    let (raw, token) = mgr.create("test".into(), "".into(), caps, HashMap::new(), None).unwrap();
    assert!(mgr.validate(&raw).is_some());

    mgr.revoke(&token.id).unwrap();
    assert!(mgr.validate(&raw).is_none());
}

#[test]
fn test_expiration() {
    let (_cfg, mgr) = make_manager();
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
    let (_cfg, mgr) = make_manager();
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

    // Capability missing = denied, even when the path is inside the scope.
    let mut info = path_info(vec![scoped.to_string_lossy().into_owned()]);
    info.capabilities.clear();
    assert!(!info.check_path_scope("workspace:read", &scoped));
}

#[test]
fn test_created_token_stores_hash_and_short_prefix_not_the_raw_value() {
    let (_cfg, mgr) = make_manager();
    let caps: HashSet<String> = ["terminal:read"].iter().map(|s| s.to_string()).collect();
    let (raw, token) = mgr.create("test".into(), "".into(), caps, HashMap::new(), None).unwrap();

    // `dnt_` + 32 random bytes hex-encoded.
    assert_eq!(raw.len(), 4 + 64);
    assert_eq!(token.token_hash, hash_token(&raw));
    assert_ne!(token.token_hash, raw);
    assert_eq!(token.token_prefix, format!("{}...", &raw[..12]));
    // The stored prefix must not be enough to reconstruct the secret.
    assert!(!token.token_prefix.contains(&raw[12..]));
}

#[test]
fn test_validate_rejects_unknown_token() {
    let (_cfg, mgr) = make_manager();
    assert!(mgr
        .validate("dnt_0000000000000000000000000000000000000000000000000000000000000000")
        .is_none());
    assert!(mgr.validate("").is_none());
}

#[test]
fn test_empty_global_token_is_never_valid() {
    let _cfg = IsolatedConfig::new();
    // An empty stored token must not authenticate an empty Bearer value.
    let mgr = TokenManager::new(Arc::new(RwLock::new(String::new())));
    assert!(mgr.validate("").is_none());
    assert!(mgr.validate("anything").is_none());
}

#[test]
fn test_update_and_revoke_unknown_ids_error() {
    let (_cfg, mgr) = make_manager();
    assert_eq!(mgr.update("missing", Some("x".into()), None, None).unwrap_err(), "token not found");
    assert_eq!(mgr.revoke("missing").unwrap_err(), "token not found");
}

#[test]
fn test_update_replaces_scopes_and_can_clear_them() {
    let (_cfg, mgr) = make_manager();
    let caps: HashSet<String> = ["workspace:read"].iter().map(|s| s.to_string()).collect();
    let scopes = HashMap::from([("workspace:read".to_string(), vec!["/a".to_string()])]);
    let (_, token) = mgr.create("test".into(), "".into(), caps, scopes, None).unwrap();

    let new_scopes = HashMap::from([("workspace:read".to_string(), vec!["/b".to_string()])]);
    let updated = mgr.update(&token.id, None, None, Some(new_scopes.clone())).unwrap();
    assert_eq!(updated.scopes, new_scopes);

    let cleared = mgr.update(&token.id, None, None, Some(HashMap::new())).unwrap();
    assert!(cleared.scopes.is_empty());
}

#[test]
fn test_touch_updates_last_used_only_for_the_matching_token() {
    let (_cfg, mgr) = make_manager();
    let caps: HashSet<String> = ["terminal:read"].iter().map(|s| s.to_string()).collect();
    let (raw, token) = mgr.create("test".into(), "".into(), caps, HashMap::new(), None).unwrap();
    assert!(mgr.get(&token.id).unwrap().last_used_at.is_none());

    mgr.touch(&raw);
    let touched = mgr.get(&token.id).unwrap();
    let last_used = touched.last_used_at.expect("matching token gets a touch timestamp");
    assert!(last_used >= token.created_at);

    // A different raw value must not touch this token.
    let before = mgr.get(&token.id).unwrap().last_used_at;
    mgr.touch("dnt_not_the_token");
    assert_eq!(mgr.get(&token.id).unwrap().last_used_at, before);
}

#[test]
fn test_expires_in_sets_absolute_expiry() {
    let (_cfg, mgr) = make_manager();
    let caps: HashSet<String> = ["terminal:read"].iter().map(|s| s.to_string()).collect();
    let before = now_unix();
    let (_, token) = mgr.create("test".into(), "".into(), caps, HashMap::new(), Some(60)).unwrap();
    let expires = token.expires_at.expect("expires_in sets expires_at");
    assert!(expires >= before + 59 && expires <= before + 61, "unexpected expiry {expires}");
}

#[test]
fn test_scope_with_empty_allow_list_denies_everything() {
    let info = TokenInfo {
        token_id: "test".into(),
        is_global: false,
        capabilities: ["terminal:write"].iter().map(|s| s.to_string()).collect(),
        scopes: HashMap::from([("terminal:write".to_string(), Vec::new())]),
    };
    assert!(!info.check_scope("terminal:write", "pane-1"));
}

#[test]
fn test_scope_denies_a_capability_the_token_does_not_hold() {
    let info = TokenInfo {
        token_id: "test".into(),
        is_global: false,
        capabilities: ["terminal:read"].iter().map(|s| s.to_string()).collect(),
        scopes: HashMap::new(),
    };
    assert!(!info.check_scope("terminal:write", "pane-1"));
    assert!(!info.check_scope("workspace:read", "/tmp"));
}

#[test]
fn test_global_info_has_every_capability() {
    let global = TokenInfo::global();
    assert!(global.is_global);
    for cap in ALL_CAPABILITIES {
        assert!(global.has_capability(cap), "{cap} missing from the global token");
        assert!(global.check_scope(cap, "anything"));
    }
    // The global token is `is_global`, so even an unknown capability is not
    // denied by `has_capability`; capability names are validated at creation.
    assert!(global.has_capability("not:a:capability"));
}

#[test]
fn test_tokens_persist_and_reload_from_disk() {
    let cfg = IsolatedConfig::new();
    let path = cfg.tokens_path();

    let global = Arc::new(RwLock::new("test-global-token".into()));
    let mgr = TokenManager::new(Arc::clone(&global));
    let caps: HashSet<String> = ["terminal:read"].iter().map(|s| s.to_string()).collect();
    let (raw, token) =
        mgr.create("persisted".into(), "d".into(), caps, HashMap::new(), None).unwrap();

    // The persisted record lives in the same isolated config dir the manager
    // was redirected to.
    let persisted = std::fs::read_to_string(&path).unwrap();
    assert!(!persisted.contains(&raw), "the raw token must never be written to disk");
    assert!(persisted.contains(&hash_token(&raw)), "the hash is what gets persisted");

    drop(mgr);
    let reloaded = TokenManager::new(global);
    let info = reloaded.validate(&raw).expect("reloaded manager accepts the token");
    assert_eq!(info.token_id, token.id);
    assert_eq!(reloaded.list().len(), 1);
    assert_eq!(reloaded.get(&token.id).unwrap().name, "persisted");
}

#[test]
fn test_corrupt_token_file_is_ignored_instead_of_panicking() {
    let cfg = IsolatedConfig::new();
    std::fs::write(cfg.tokens_path(), b"not json").unwrap();

    let mgr = TokenManager::new(Arc::new(RwLock::new("g".into())));
    assert!(mgr.list().is_empty());
}

mod sessions_middleware_local_access {
    use super::*;
    use axum::{
        body::Body,
        extract::ConnectInfo,
        http::{Request, StatusCode},
        middleware,
        routing::get,
        Router,
    };
    use std::net::{IpAddr, Ipv4Addr, SocketAddr};
    use tower::ServiceExt;

    fn app(local_access: bool) -> Router {
        let token_manager = Arc::new(TokenManager::new(Arc::new(RwLock::new(String::new()))));
        let state = SessionsAuthState {
            global_token: Arc::new(RwLock::new(String::new())),
            tokens: token_manager,
            sessions: Arc::new(crate::auth::session::SessionStore::new(30)),
            local_access,
        };
        Router::new()
            .route("/ws/events", get(|| async { "ok" }))
            .layer(middleware::from_fn_with_state(state, sessions_token_middleware))
    }

    fn ws_request(peer: IpAddr, origin: Option<&str>) -> Request<Body> {
        let mut builder = Request::builder()
            .uri("/ws/events")
            .header("host", "127.0.0.1:8999")
            .header("upgrade", "websocket")
            .header("connection", "Upgrade");
        if let Some(origin) = origin {
            builder = builder.header("origin", origin);
        }
        let mut request = builder.body(Body::empty()).unwrap();
        request
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::new(peer, 50_000)));
        request
    }

    #[tokio::test]
    async fn local_access_allows_loopback_ws_without_a_token() {
        let response = app(true)
            .oneshot(ws_request(IpAddr::V4(Ipv4Addr::LOCALHOST), None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn local_access_rejects_cross_site_browser_ws_without_a_token() {
        let response = app(true)
            .oneshot(ws_request(
                IpAddr::V4(Ipv4Addr::LOCALHOST),
                Some("https://evil.example"),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn local_access_still_rejects_remote_ws_without_a_token() {
        let response = app(true)
            .oneshot(ws_request("203.0.113.9".parse().unwrap(), None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn non_local_mode_requires_a_token_for_loopback_ws() {
        let response = app(false)
            .oneshot(ws_request(IpAddr::V4(Ipv4Addr::LOCALHOST), None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
}
