use super::*;
use crate::session::SessionManager;
use crate::settings::get_settings;
use crate::settings::io::save_settings;
use axum::extract::State;

// ---------------------------------------------------------------------------
// persistence and the /api/settings response
// ---------------------------------------------------------------------------

/// The secret both of the tests below plant, named once so an assertion that
/// accidentally stops matching the fixture is obvious rather than passing.
const PERSISTED: &str = "a-real-looking-persisted-token";

/// The raw body of a response, so the assertions below run against the bytes a
/// client actually receives rather than a re-deserialized `Value`.
async fn read_raw(response: axum::response::Response) -> String {
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

fn state_with_persisted_token() -> SettingsState {
    settings_state(vec![stored_server("lab", Some(PERSISTED), true)])
}

/// The bug this change exists for: a token that never reaches `settings.json`
/// makes the user re-paste it after every restart.
///
/// Asserted through `load_settings` and not merely by inspecting the file, so
/// the whole round trip is covered. Making the token survive
/// `to_string_pretty` without making it survive `from_str` would still lose it.
#[tokio::test]
async fn save_settings_writes_the_token_and_load_settings_reads_it_back() {
    // The config dir is process-global state, so this test has to own the
    // suffix for as long as it reads it - `EnvGuard` also serializes it against
    // every other test that touches the same variable.
    let _env = crate::test_support::EnvGuard::new(&["DINOTTY_CONFIG_SUFFIX"]);
    std::env::set_var("DINOTTY_CONFIG_SUFFIX", "-rsrv-fix-secrets-save");

    let stored = state_with_persisted_token().read().await.clone();
    save_settings(&stored).unwrap();

    let on_disk =
        std::fs::read_to_string(crate::settings::config_dir().join("settings.json")).unwrap();
    assert!(
        on_disk.contains(PERSISTED),
        "the token must be written to settings.json, got: {on_disk}"
    );

    let reloaded = crate::settings::load_settings();
    assert_eq!(token_of(&reloaded, "lab").as_deref(), Some(PERSISTED));
    assert!(reloaded.remote_servers[0].has_token);
}

/// The other half of the same fix: the token is on disk *and* nowhere in the
/// settings response. `get_settings` is the only handler that returns a whole
/// `Settings`, and it is the one that has to scrub.
#[tokio::test]
async fn get_settings_response_never_contains_the_token() {
    let _env = crate::test_support::EnvGuard::new(&["DINOTTY_CONFIG_SUFFIX"]);
    std::env::set_var("DINOTTY_CONFIG_SUFFIX", "-rsrv-fix-secrets-get");

    // `get_settings` extracts the manager alongside the settings state.
    let manager = Arc::new(SessionManager::new());
    let response = get_settings(State(crate::context::SessionCtx {
        manager,
        settings: state_with_persisted_token(),
    }))
    .await;

    let raw = read_raw(response.into_response()).await;
    assert!(!raw.contains(PERSISTED), "the token leaked into {raw}");

    // The key check has to be scoped to the roster entry: the rest of this body
    // legitimately contains the *word* token (`"login_method":"token"`), so a
    // whole-body substring test would fail for reasons that have nothing to do
    // with the secret.
    let body: serde_json::Value = serde_json::from_str(&raw).unwrap();
    let entry = &body["remote_servers"][0];
    assert_eq!(entry["id"], "lab");
    assert!(entry.get("token").is_none(), "the key must be omitted, not just nulled: {entry}");
    assert_eq!(entry["has_token"], true, "the flag must survive the scrub: {entry}");
}
