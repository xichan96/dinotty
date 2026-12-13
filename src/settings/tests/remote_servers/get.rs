use super::*;
use crate::settings::get_remote_servers;
use axum::extract::State;

// ---------------------------------------------------------------------------
// GET
// ---------------------------------------------------------------------------

#[tokio::test]
async fn get_recomputes_has_token_instead_of_echoing_the_stored_flag() {
    let state = settings_state(vec![
        // Stale in both directions: the flag is a cache that a PUT can leave
        // behind, so GET has to derive it from the token itself.
        stored_server("lab", Some("s3cret"), false),
        stored_server("nobody", Some(""), true),
        stored_server("missing", None, true),
    ]);

    let response = get_remote_servers(State(state)).await;

    assert_eq!(response.status(), StatusCode::OK);
    let body: serde_json::Value = read_json(response).await;
    assert_eq!(body[0]["has_token"], true, "a stored token must win over a false flag");
    assert_eq!(body[1]["has_token"], false, "an empty token is not a configured token");
    assert_eq!(body[2]["has_token"], false);
}

/// The regression this pair of tests guards, on the read side.
///
/// `RemoteServer::token` has to serialize normally or `save_settings` cannot
/// persist it, so *nothing* about the type keeps it out of a response any more.
/// `get_remote_servers` is what does, and the assertion is on the serialized
/// bytes rather than on the shape of a deserialized `Value`, so a future
/// `skip_serializing_if` or a nested wrapper cannot quietly reintroduce it.
#[tokio::test]
async fn get_never_returns_the_token_itself() {
    let state = settings_state(vec![stored_server("lab", Some("s3cret"), true)]);

    let response = get_remote_servers(State(state)).await;
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let raw = String::from_utf8(bytes.to_vec()).unwrap();

    assert!(!raw.contains("s3cret"), "the token leaked into {raw}");
    assert!(!raw.contains(r#""token""#), "the key must be omitted, not just nulled: {raw}");
    assert!(raw.contains(r#""has_token":true"#), "the scrub must not erase the flag: {raw}");
    // The rest of the entry still has to come through.
    assert!(raw.contains(r#""id":"lab""#), "{raw}");
}
