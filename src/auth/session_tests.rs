use super::*;

fn entry_last_used(store: &SessionStore, id: &str) -> Instant {
    store.sessions.get(id).map(|e| e.last_used).expect("session exists")
}

fn backdate_last_used(store: &SessionStore, id: &str, age: Duration) {
    let mut entry = store.sessions.get_mut(id).expect("session exists");
    entry.last_used = Instant::now().checked_sub(age).expect("host uptime exceeds age");
}

#[test]
fn create_and_validate_session() {
    let store = SessionStore::new(7);
    let id = store.create(None, None);
    assert_ne!(id, "");
    assert!(store.validate(&id));
}

#[test]
fn validate_unknown_session_returns_false() {
    let store = SessionStore::new(7);
    assert!(!store.validate("nonexistent"));
}

#[test]
fn revoke_removes_session() {
    let store = SessionStore::new(7);
    let id = store.create(None, None);
    assert!(store.revoke(&id));
    assert!(!store.validate(&id));
    assert!(!store.revoke(&id));
}

#[test]
fn revoke_all_clears_everything() {
    let store = SessionStore::new(7);
    let _a = store.create(None, None);
    let _b = store.create(None, None);
    assert_eq!(store.list().len(), 2);
    store.revoke_all();
    assert_eq!(store.list().len(), 0);
}

#[test]
fn revoke_all_except_keeps_one() {
    let store = SessionStore::new(7);
    let keep = store.create(None, None);
    let _drop = store.create(None, None);
    store.revoke_all_except(&keep);
    assert!(store.validate(&keep));
    assert_eq!(store.list().len(), 1);
}

#[test]
fn list_returns_info() {
    let store = SessionStore::new(7);
    let id = store.create(Some("127.0.0.1".parse().unwrap()), Some("test-ua".into()));
    let list = store.list();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, id);
    assert_eq!(list[0].source_ip, Some("127.0.0.1".parse().unwrap()));
    assert_eq!(list[0].user_agent.as_deref(), Some("test-ua"));
}

#[test]
fn update_ttl_days() {
    let store = SessionStore::new(7);
    store.update_ttl_days(1);
    assert_eq!(store.current_ttl(), Duration::from_secs(SECS_PER_DAY));
    store.update_ttl_days(0);
    assert_eq!(store.current_ttl(), Duration::from_secs(DEFAULT_SESSION_TTL_DAYS * SECS_PER_DAY));
}

#[test]
fn validate_within_throttle_window_skips_last_used_write() {
    let store = SessionStore::new(7);
    let id = store.create(None, None);
    let before = entry_last_used(&store, &id);
    assert!(store.validate(&id));
    assert_eq!(entry_last_used(&store, &id), before);
}

#[test]
fn validate_beyond_throttle_window_updates_last_used() {
    let store = SessionStore::with_throttle(
        DEFAULT_SESSION_TTL_DAYS * SECS_PER_DAY,
        Duration::from_millis(100),
    );
    let id = store.create(None, None);
    backdate_last_used(&store, &id, Duration::from_millis(500));
    let stale = entry_last_used(&store, &id);
    assert!(store.validate(&id));
    assert!(entry_last_used(&store, &id) > stale);
}

#[test]
fn validate_removes_expired_session_even_within_throttle_window() {
    let store = SessionStore::with_throttle(1, Duration::from_mins(1));
    let id = store.create(None, None);
    backdate_last_used(&store, &id, Duration::from_secs(2));
    assert!(!store.validate(&id));
    assert!(store.sessions.get(&id).is_none());
    assert!(!store.validate(&id));
}

#[test]
fn list_excludes_sessions_past_their_ttl() {
    let store = SessionStore::with_throttle(1, Duration::from_mins(1));
    let fresh = store.create(None, None);
    let stale = store.create(None, None);
    backdate_last_used(&store, &stale, Duration::from_secs(2));

    let ids: Vec<String> = store.list().into_iter().map(|info| info.id).collect();
    assert_eq!(ids, vec![fresh]);
}

#[test]
fn revoke_all_except_an_unknown_id_clears_everything() {
    let store = SessionStore::new(7);
    let _a = store.create(None, None);
    let _b = store.create(None, None);
    store.revoke_all_except("not-a-session");
    assert!(store.list().is_empty());
}

#[test]
fn session_info_carries_optional_source_fields() {
    let store = SessionStore::new(7);
    let id = store.create(None, None);
    let info = store.list().into_iter().find(|info| info.id == id).expect("session listed");
    assert!(info.source_ip.is_none());
    assert!(info.user_agent.is_none());
    assert!(info.created_at > 0);
    assert!(info.last_used > 0);
}
