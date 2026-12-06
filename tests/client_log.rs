//! Where the errors of a frontend go: into the log of the server that served it.

mod support;

use serde_json::json;
use support::{test_error, Server, TestResult, TOKEN};

/// A page reports what it could not handle, and the report is in the log of
/// the server: on one line of its own, with the stack under it.
#[tokio::test]
async fn a_reported_error_lands_in_the_log_of_the_server() -> TestResult {
    let home = tempfile::Builder::new().prefix("dinotty-client-log-").tempdir()?;
    let server = Server::start(&home, None).await?;

    let status = server
        .http
        .post(server.url("/api/log/client"))
        .bearer_auth(TOKEN)
        .header("User-Agent", "Dinotty/1.0 (test)")
        .json(&json!({ "errors": [{
            "source": "vue",
            "message": "Cannot read properties of undefined (reading 'cols')\nFORGED LINE",
            "stack": "TypeError: Cannot read properties of undefined\n    at TerminalPane.vue:1:2",
            "where": "TerminalPane (render function)",
            "pane": "pane-1",
        }]}))
        .send()
        .await?
        .status();
    assert_eq!(status, reqwest::StatusCode::NO_CONTENT);

    // A body that is not a report is refused.
    let status = server
        .http
        .post(server.url("/api/log/client"))
        .bearer_auth(TOKEN)
        .json(&json!({ "errors": "none" }))
        .send()
        .await?
        .status();
    assert_eq!(status, reqwest::StatusCode::UNPROCESSABLE_ENTITY);

    let log = server.log.read();
    let line = log
        .lines()
        .find(|line| line.contains("frontend error: Cannot read properties of undefined"))
        .ok_or_else(|| test_error(format!("the report is not in the log:\n{log}")))?;
    // A report stays on the line it was given: it cannot forge a line of the log.
    assert!(line.contains("FORGED LINE"), "{line}");
    assert!(
        !log.lines().any(|line| line.starts_with("FORGED LINE")),
        "a report forged a line of the log"
    );
    for field in [
        "source=vue",
        "pane=pane-1",
        "at=TerminalPane (render function)",
        "browser=Dinotty/1.0 (test)",
    ] {
        assert!(line.contains(field), "the line has no {field:?}: {line}");
    }
    assert!(log.contains("at TerminalPane.vue:1:2"), "the stack is not in the log");
    Ok(())
}
