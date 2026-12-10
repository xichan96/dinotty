use super::*;
use axum::extract::State;
use crate::settings::{
    probe_remote_server, ProbeRemoteServerRequest, ProbeRemoteServerResponse,
};

async fn probe(url: &str, token: Option<&str>) -> ProbeRemoteServerResponse {
    probe_with(&settings_state(vec![]), url, token).await
}

/// The id-less form, against a caller-supplied roster.
///
/// The roster is only passed in so a test can prove it is *not* consulted on
/// this path; the URL probe must not depend on what is stored.
async fn probe_with(
    state: &SettingsState,
    url: &str,
    token: Option<&str>,
) -> ProbeRemoteServerResponse {
    let request = ProbeRemoteServerRequest {
        id: None,
        url: url.to_string(),
        token: token.map(str::to_string),
    };
    read_json(probe_remote_server(State(Arc::clone(state)), Json(request)).await).await
}

/// Regression guard for the id-less form, which the add/edit "Test connection"
/// button still uses: the stored roster must play no part in it.
#[tokio::test]
async fn probe_without_an_id_still_uses_the_supplied_url_and_token() {
    let target =
        spawn_dinotty_guarded(true, true, json!({"settings_version": 15}), Some("typed")).await;
    // A roster that names a *different* server, to prove the id-less path does
    // not fall back to the roster when its own url is present.
    let state = settings_state(vec![stored_server("lab", Some("stored"), true)]);

    let result = probe_with(&state, &target.origin, Some("typed")).await;

    assert!(result.reachable, "{:?}", result.error);
    assert_eq!(result.token_valid, Some(true));
    assert_eq!(result.settings_version, Some(15));
    assert_eq!(target.info_auth.lock().unwrap().as_slice(), ["Bearer typed"]);
}

/// The id-less form still validates its own url rather than trusting it.
#[tokio::test]
async fn probe_without_an_id_still_rejects_a_bad_url() {
    let state = settings_state(vec![]);

    let result = probe_with(&state, "ws://192.168.1.5:58901", Some("typed")).await;

    assert!(!result.reachable);
    assert!(
        result.error.unwrap_or_default().contains("scheme"),
        "the url validation must still run on the id-less path"
    );
}

/// A probe that must fail before any socket is opened. The URLs below are
/// either unparseable or point at TEST-NET-1, which never answers - so an
/// implementation that reached the network would time out, not return the
/// validation message.
#[tokio::test]
async fn probe_rejects_a_bad_url_without_touching_the_network() {
    for (url, expected) in [
        ("ws://192.168.1.5:58901", "scheme"),
        ("http://192.0.2.1:80/some/path", "path"),
        ("http://user:pass@192.0.2.1", "credentials"),
        ("http://192.0.2.1/?token=x", "query"),
        ("not a url", "invalid url"),
        ("", "empty"),
    ] {
        let result = probe(url, None).await;

        assert!(!result.reachable, "{url} must not be reported reachable");
        let error = result.error.unwrap_or_default();
        assert!(error.contains(expected), "{url} produced {error}");
    }
}

#[tokio::test]
async fn probe_skips_the_authenticated_step_when_no_token_is_supplied() {
    let upstream = spawn_dinotty(true, false, json!({"version": "0.26.0"})).await;

    let result = probe(&upstream.origin, Some("")).await;

    assert!(result.reachable, "reachability is decided by the public step");
    assert!(result.token_configured);
    assert_eq!(result.server_mode.as_deref(), Some("embedded"));
    assert!(result.error.is_none(), "a reachable server has no error: {:?}", result.error);
    assert_eq!(result.settings_version, None);
    assert_eq!(
        upstream.info_hits.load(Ordering::SeqCst),
        0,
        "/api/info cannot succeed without a credential, so it must not be attempted"
    );
}

#[tokio::test]
async fn probe_authenticates_the_version_step_with_the_candidate_token() {
    let upstream = spawn_dinotty(
        true,
        true,
        json!({"lan_ip": "127.0.0.1", "port": 8999, "version": "0.26.0", "settings_version": 15}),
    )
    .await;

    let result = probe(&upstream.origin, Some("candidate")).await;

    assert!(result.reachable);
    assert!(result.token_configured);
    assert_eq!(result.server_mode.as_deref(), Some("server"));
    assert_eq!(result.settings_version, Some(15));
    assert_eq!(upstream.info_hits.load(Ordering::SeqCst), 1);
    assert_eq!(upstream.info_auth.lock().unwrap().as_slice(), ["Bearer candidate"]);
}

/// `token_configured: false` is the security-relevant answer: an upstream with
/// no token lets anyone who can reach it in as admin, so the probe has to
/// report it rather than let "reachable" imply "set up".
#[tokio::test]
async fn probe_reports_an_upstream_that_demands_no_token() {
    let upstream = spawn_dinotty(false, true, json!({"version": "0.26.0"})).await;

    let result = probe(&upstream.origin, Some("candidate")).await;

    assert!(result.reachable);
    assert!(!result.token_configured, "an unprotected upstream must be reported as such");
}

/// An upstream that accepts the token but does not carry `settings_version`
/// answers `Some(true)` for the credential and `None` for the version - it is
/// simply too old to say, which is a successful probe, not a failure.
#[tokio::test]
async fn probe_reports_no_settings_version_when_the_upstream_does_not_expose_one() {
    let upstream = spawn_dinotty(
        true,
        true,
        json!({"lan_ip": "127.0.0.1", "port": 8999, "version": "0.26.0", "repo_url": "x"}),
    )
    .await;

    let result = probe(&upstream.origin, Some("candidate")).await;

    assert!(result.reachable);
    assert!(result.token_configured);
    assert_eq!(result.settings_version, None);
    assert_eq!(
        result.token_valid,
        Some(true),
        "an old upstream that accepted the token must not be blamed for the missing field"
    );
    assert!(result.error.is_none(), "an old upstream is not an error");
}

/// The counterpart to the test above, and the reason `token_valid` exists: a
/// *rejected* credential and an *old* upstream both leave `settings_version`
/// as `None` while `reachable` stays true, so without this flag the user would
/// be told to check versions when the real fix is to re-paste a token.
#[tokio::test]
async fn probe_reports_a_rejected_token_apart_from_a_missing_version_field() {
    let upstream =
        spawn_dinotty_guarded(false, true, json!({"version": "0.26.0"}), Some("right")).await;

    let result = probe(&upstream.origin, Some("wrong")).await;

    assert!(result.reachable, "a 401 from /api/info does not make the server unreachable");
    assert_eq!(result.token_valid, Some(false), "a 401 must be reported as a bad token");
    assert_eq!(result.settings_version, None);
}

/// The third of the three ways to get no version: nothing was tested, so
/// nothing is claimed. `None` must not be read as a rejection.
#[tokio::test]
async fn probe_leaves_token_valid_unset_when_it_had_no_credential_to_test() {
    let upstream = spawn_dinotty(true, true, json!({"version": "0.26.0"})).await;

    let result = probe(&upstream.origin, Some("")).await;

    assert!(result.reachable);
    assert_eq!(result.token_valid, None, "an untested credential is not a rejected one");
}

#[tokio::test]
async fn probe_reports_a_connection_refused_target_without_a_traceback() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    drop(listener);

    let result = probe(&origin, None).await;

    assert!(!result.reachable);
    let error = result.error.unwrap_or_default();
    assert!(error.contains("refused"), "expected a refused-connection message, got {error}");
}

#[tokio::test]
async fn probe_refuses_to_call_a_stranger_a_dinotty_server() {
    // Port 0 gives a live listener that answers 404 for every dinotty path.
    // Reporting that as "reachable, no token configured" would tell the user
    // their unauthenticated server is fine when it is not a server at all.
    let upstream = serve(Router::new()).await;

    let result = probe(&upstream.origin, None).await;

    assert!(!result.reachable);
    let error = result.error.unwrap_or_default();
    assert!(error.contains("not a dinotty server"), "got {error}");
    assert_eq!(upstream.info_hits.load(Ordering::SeqCst), 0);
}