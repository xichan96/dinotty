use super::*;
use crate::settings::put_remote_servers;
use axum::extract::State;

// ---------------------------------------------------------------------------
// PUT
// ---------------------------------------------------------------------------

#[tokio::test]
async fn put_keeps_clears_and_overwrites_tokens_per_id() {
    let _env = crate::test_support::EnvGuard::new(&["DINOTTY_CONFIG_SUFFIX"]);
    std::env::set_var("DINOTTY_CONFIG_SUFFIX", TEST_SUFFIX);

    let state = settings_state(vec![stored_server("lab", Some("stored"), true)]);

    // (a) The `token` key is absent - which is what a GET -> edit -> PUT round
    // trip produces, because GET scrubs the secret before answering. Keep the
    // stored one.
    let response = put_remote_servers(
        State(Arc::clone(&state)),
        Json(roster_from_json(r#"[{"id":"lab","name":"Lab","url":"http://192.168.1.5:58901"}]"#)),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    {
        let current = state.read().await;
        assert_eq!(token_of(&current, "lab").as_deref(), Some("stored"));
        assert!(current.remote_servers[0].has_token);
    }

    // (b) An explicit empty string is the "clear this token" instruction.
    let response = put_remote_servers(
        State(Arc::clone(&state)),
        Json(roster_from_json(
            r#"[{"id":"lab","name":"Lab","url":"http://192.168.1.5:58901","token":""}]"#,
        )),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    {
        let current = state.read().await;
        assert_eq!(token_of(&current, "lab").as_deref(), Some(""));
        assert!(!current.remote_servers[0].has_token, "a cleared token must not report has_token");
    }

    // (c) A supplied value overwrites.
    let response = put_remote_servers(
        State(Arc::clone(&state)),
        Json(roster_from_json(
            r#"[{"id":"lab","name":"Lab","url":"http://192.168.1.5:58901","token":"fresh"}]"#,
        )),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let current = state.read().await;
    assert_eq!(token_of(&current, "lab").as_deref(), Some("fresh"));
    assert!(current.remote_servers[0].has_token);
}

#[tokio::test]
async fn put_replaces_the_whole_list_and_only_inherits_per_id() {
    let _env = crate::test_support::EnvGuard::new(&["DINOTTY_CONFIG_SUFFIX"]);
    std::env::set_var("DINOTTY_CONFIG_SUFFIX", TEST_SUFFIX);

    let state = settings_state(vec![
        stored_server("lab", Some("token-lab"), true),
        stored_server("attic", Some("token-attic"), true),
    ]);

    let response = put_remote_servers(
        State(Arc::clone(&state)),
        Json(roster_from_json(
            r#"[{"id":"lab","name":"Lab","url":"http://192.168.1.5:58901"},
                {"id":"new","name":"New","url":"http://192.168.1.6:58902"}]"#,
        )),
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK);
    let current = state.read().await;
    assert_eq!(current.remote_servers.len(), 2, "an omitted entry is deleted, not retained");
    assert!(current.remote_servers.iter().all(|s| s.id != "attic"));
    assert_eq!(token_of(&current, "lab").as_deref(), Some("token-lab"));
    assert!(token_of(&current, "new").is_none(), "a new id has no token to inherit");
    assert!(!current.remote_servers[1].has_token);
}

#[tokio::test]
async fn put_rejects_a_url_that_is_not_a_plain_http_origin() {
    let state = settings_state(vec![]);

    for (url, expected) in [
        ("ws://192.168.1.5:58901", "scheme"),
        ("http://192.168.1.5:58901/ws", "path"),
        ("http://user:pass@192.168.1.5:58901", "credentials"),
        ("", "empty"),
    ] {
        let incoming = serde_json::json!([{ "id": "lab", "name": "Lab", "url": url }]);
        let response = put_remote_servers(
            State(Arc::clone(&state)),
            Json(serde_json::from_value(incoming).unwrap()),
        )
        .await;

        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{url}");
        let body: serde_json::Value = read_json(response).await;
        let message = body["error"]["message"].as_str().unwrap().to_string();
        assert!(message.contains(expected), "{url} produced {message}");
        assert!(state.read().await.remote_servers.is_empty(), "{url} was stored anyway");
    }
}

#[tokio::test]
async fn put_normalizes_a_trailing_slash_to_the_bare_origin() {
    let _env = crate::test_support::EnvGuard::new(&["DINOTTY_CONFIG_SUFFIX"]);
    std::env::set_var("DINOTTY_CONFIG_SUFFIX", TEST_SUFFIX);

    let state = settings_state(vec![]);

    let response = put_remote_servers(
        State(Arc::clone(&state)),
        Json(roster_from_json(r#"[{"id":"lab","name":"Lab","url":"http://192.168.1.5:58901/"}]"#)),
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(state.read().await.remote_servers[0].url, "http://192.168.1.5:58901");
}
