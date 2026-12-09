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
    let (raw, token) = mgr.create("test".into(), "".into(), caps, HashMap::new(), None).unwrap();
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
