use super::*;
use axum::extract::State;
use crate::settings::{
    probe_remote_server, ProbeRemoteServerRequest, ProbeRemoteServerResponse,
};

async fn probe_by_id(state: &SettingsState, id: Option<&str>) -> ProbeRemoteServerResponse {
    probe_by_id_request(state, id, "", None).await
}

/// Probe an existing roster entry.
///
/// `url` and `token` are the *forged* values a hostile or confused client would
/// send alongside the id; the tests pass a real one where they want that
/// proven ignored.
async fn probe_by_id_request(
    state: &SettingsState,
    id: Option<&str>,
    url: &str,
    token: Option<&str>,
) -> ProbeRemoteServerResponse {
    let request = ProbeRemoteServerRequest {
        id: id.map(str::to_string),
        url: url.to_string(),
        token: token.map(str::to_string),
    };
    read_json(probe_remote_server(State(Arc::clone(state)), Json(request)).await).await
}

// ---------------------------------------------------------------------------
// probe by roster id
// ---------------------------------------------------------------------------

/// The defect this whole shape exists for.
///
/// `GET /api/remote-servers` never returns a token, so a frontend switching to
/// an existing entry has no credential to send. Probing by URL therefore cannot
/// authenticate against a token-protected server at all - it would come back
/// `reachable: true` off the public step with the authenticated step 401ing,
/// and the switch would abort. Resolving both the URL and the token hub-side is
/// what makes "switch to a server that has a token" possible.
#[tokio::test]
async fn probe_by_id_uses_the_stored_token_to_reach_the_version_step() {
    let upstream =
        spawn_dinotty_guarded(true, true, json!({"settings_version": 15}), Some("stored")).await;
    let state = settings_state(vec![RemoteServer {
        id: "lab".to_string(),
        name: "Lab".to_string(),
        url: upstream.origin.clone(),
        token: Some(SensitiveString::new("stored".to_string())),
        has_token: true,
        ..RemoteServer::default()
    }]);

    let result = probe_by_id(&state, Some("lab")).await;

    assert!(result.reachable, "{:?}", result.error);
    assert_eq!(result.token_valid, Some(true), "the stored token must have been used");
    assert_eq!(result.settings_version, Some(15), "the version step must have been reached");
    assert_eq!(upstream.info_hits.load(Ordering::SeqCst), 1);
    assert_eq!(
        upstream.info_auth.lock().unwrap().as_slice(),
        ["Bearer stored"],
        "the roster token is the only credential the upstream may see"
    );
}

/// The security assertion for the by-id shape: a request that names a roster id
/// gets *that* entry's origin and *that* entry's token, whatever it puts in its
/// own `url` and `token` fields.
///
/// Both halves are load-bearing. The forged URL is pointed at a second live
/// upstream, so "the request url was ignored" is proved by *which server
/// answered* rather than by reading the code; the forged token is what that
/// second server would have accepted, so a probe that let it through would
/// still have to explain `token_valid: Some(true)` here. Accepting either field
/// would turn a roster id into a way to aim the hub's probe at an arbitrary
/// host with an arbitrary credential.
#[tokio::test]
async fn probe_by_id_ignores_a_supplied_url_and_token() {
    let roster_upstream =
        spawn_dinotty_guarded(true, true, json!({"settings_version": 15}), Some("stored")).await;
    // The decoy accepts a *different* token, so the two candidate credentials
    // are distinguishable by outcome and not just by the recorded header.
    let forged_upstream =
        spawn_dinotty_guarded(true, true, json!({"settings_version": 15}), Some("forged")).await;

    let state = settings_state(vec![RemoteServer {
        id: "lab".to_string(),
        name: "Lab".to_string(),
        url: roster_upstream.origin.clone(),
        token: Some(SensitiveString::new("stored".to_string())),
        has_token: true,
        ..RemoteServer::default()
    }]);

    let result =
        probe_by_id_request(&state, Some("lab"), &forged_upstream.origin, Some("forged")).await;

    assert!(result.reachable, "{:?}", result.error);
    assert_eq!(
        forged_upstream.info_hits.load(Ordering::SeqCst),
        0,
        "the probe must not have contacted the url supplied alongside the id"
    );
    assert_eq!(
        roster_upstream.info_hits.load(Ordering::SeqCst),
        1,
        "the probe must have contacted the roster entry's own url"
    );
    assert_eq!(
        roster_upstream.info_auth.lock().unwrap().as_slice(),
        ["Bearer stored"],
        "the roster token must have been used, not the supplied one"
    );
    assert_eq!(result.token_valid, Some(true));
}

/// An id that is not in the roster is an error, and the error must not describe
/// the roster - not the ids it does hold, not how many, and not any URL. The
/// answer has to be the same shape as any other unknown id, so the endpoint
/// cannot be used to enumerate what the hub is configured to reach.
#[tokio::test]
async fn probe_by_id_rejects_an_unknown_id_without_describing_the_roster() {
    let upstream = spawn_dinotty(true, true, json!({"settings_version": 15})).await;
    let state = settings_state(vec![RemoteServer {
        id: "lab".to_string(),
        name: "Lab".to_string(),
        url: upstream.origin.clone(),
        token: Some(SensitiveString::new("stored".to_string())),
        has_token: true,
        ..RemoteServer::default()
    }]);

    let result = probe_by_id_request(&state, Some("attic"), &upstream.origin, Some("stored")).await;

    assert!(!result.reachable, "an unknown id must not be probed");
    let error = result.error.clone().unwrap_or_default();
    assert!(error.contains("attic"), "the unknown id should be named: {error}");
    assert!(
        !error.contains("lab") && !error.contains(&upstream.origin),
        "the error must not leak the roster: {error}"
    );
    assert_eq!(
        upstream.info_hits.load(Ordering::SeqCst),
        0,
        "an unknown id must fail before any network call"
    );
}

/// The wire shapes the frontend actually sends, pinned as raw JSON.
///
/// `{"id": "…"}` is the one that matters: a caller probing a roster entry has
/// no URL to send and no way to learn the stored one, so the endpoint has to
/// accept the id on its own. Building the request through the Rust struct would
/// not catch a `url` that went back to being a required field, because the
/// struct's `Default` always supplies one.
#[test]
fn probe_request_accepts_the_shapes_clients_send() {
    // By id alone - the switch path.
    let by_id: ProbeRemoteServerRequest = serde_json::from_str(r#"{"id":"lab"}"#).unwrap();
    assert_eq!(by_id.id.as_deref(), Some("lab"));
    assert_eq!(by_id.url, "");
    assert!(by_id.token.is_none());

    // By url, with and without a candidate token - the add/edit "Test
    // connection" button.
    let by_url: ProbeRemoteServerRequest =
        serde_json::from_str(r#"{"url":"http://192.168.1.5:58901"}"#).unwrap();
    assert!(by_url.id.is_none());
    assert_eq!(by_url.url, "http://192.168.1.5:58901");
    assert!(by_url.token.is_none());

    let with_token: ProbeRemoteServerRequest =
        serde_json::from_str(r#"{"url":"http://192.168.1.5:58901","token":"candidate"}"#).unwrap();
    assert_eq!(with_token.token.as_deref(), Some("candidate"));

    // A request that names neither still deserializes, so the failure is the
    // actionable "url is empty" rather than a field-name complaint.
    let neither: ProbeRemoteServerRequest = serde_json::from_str("{}").unwrap();
    assert!(neither.id.is_none());
    assert_eq!(neither.url, "");
}