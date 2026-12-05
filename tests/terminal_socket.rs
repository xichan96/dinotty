#![cfg(unix)]

//! The terminal websocket of a local shell: what a frontend may count on when
//! it attaches to a terminal, shares one with another frontend, leaves and
//! comes back, and what it may send.

mod support;

use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use support::{create_dir, test_error, Server, TestResult, TOKEN};

/// A server whose terminals run `/bin/sh`, so that a test knows what it is
/// talking to.
struct Fixture {
    /// Dropped first, before the home it runs with is removed.
    server: Server,
    /// The directory the terminals start in.
    cwd: PathBuf,
    /// Outlives the server: it holds the home of the server.
    _home: tempfile::TempDir,
}

impl Fixture {
    async fn start() -> TestResult<Self> {
        let home = tempfile::Builder::new().prefix("dinotty-terminal-socket-").tempdir()?;
        let server = Server::start(&home, Some(Path::new("/bin/sh"))).await?;
        let cwd = home.path().join("work");
        create_dir(&cwd)?;
        Ok(Self { server, cwd, _home: home })
    }
}

/// Every message a frontend can send takes effect: a resize, a claim, and
/// input that carries a claim of its own.
#[tokio::test]
async fn every_message_a_frontend_sends_is_applied() -> TestResult {
    let fixture = Fixture::start().await?;
    let server = &fixture.server;
    let session = server.create_tab(&fixture.cwd).await?;
    let mut terminal = server.attach(&session.pane_id, 100, 30).await?;

    // The size asked for when attaching.
    terminal.type_until("stty size", "30 100").await?;

    terminal.resize(110, 33).await?;
    terminal.type_until("stty size", "33 110").await?;

    terminal.claim(90, 28).await?;
    terminal.type_until("stty size", "28 90").await?;

    // The claim is applied before the keystroke is written.
    terminal.type_claiming("stty size\r", 70, 20).await?;
    terminal.wait_until("20 70").await?;

    terminal.type_text("exit\r").await?;
    terminal.wait_for_exit().await?;
    server.wait_until_tab_removed(&session.tab_id).await
}

/// A second frontend on the same terminal is brought up to date and may take
/// the terminal over. The terminal outlives either frontend, and one that
/// comes back finds it as it was.
#[tokio::test]
async fn a_terminal_is_shared_and_outlives_its_frontends() -> TestResult {
    let fixture = Fixture::start().await?;
    let server = &fixture.server;
    let session = server.create_tab(&fixture.cwd).await?;

    let mut first = server.attach(&session.pane_id, 100, 30).await?;
    first.type_until(r#"echo FROM_"THE_FIRST""#, "FROM_THE_FIRST").await?;

    // A second frontend joins. It is told the size of the terminal, and sees
    // the screen only once it has asked for it.
    let mut second = server.connect(&session.pane_id).await?;
    let reconnected = second.wait_for_message("reconnected").await?;
    assert_eq!(reconnected["cols"].as_u64(), Some(100));
    assert_eq!(reconnected["rows"].as_u64(), Some(30));
    second.claim_snapshot(120, 40).await?;
    second.wait_for_message("replay_end").await?;
    second.wait_until("FROM_THE_FIRST").await?;
    second.type_until("stty size", "40 120").await?;

    // What either frontend types reaches the terminal, and both see it.
    second.type_until(r#"echo TYPED_BY_"SECOND""#, "TYPED_BY_SECOND").await?;
    first.wait_until("TYPED_BY_SECOND").await?;

    // The first frontend goes away: the terminal stays with the second.
    drop(first);
    second.type_until(r#"echo AFTER_"THE_FIRST_LEFT""#, "AFTER_THE_FIRST_LEFT").await?;

    // The last frontend goes away: the terminal is not ended, only left alone.
    drop(second);
    let listed = server.tabs().await?.iter().any(|tab| tab["tab_id"] == session.tab_id.as_str());
    assert!(listed, "the tab of a terminal that nobody is looking at is gone");

    // One that comes back finds the terminal as it was, with what it printed.
    let mut third = server.attach(&session.pane_id, 80, 24).await?;
    third.wait_for_message("replay_end").await?;
    third.wait_until("TYPED_BY_SECOND").await?;
    third.type_until(r#"echo BACK_"AGAIN""#, "BACK_AGAIN").await?;

    third.type_text("exit\r").await?;
    third.wait_for_exit().await?;
    server.wait_until_tab_removed(&session.tab_id).await
}

/// A pane that is not a terminal, such as a file browser, belongs to a tab but
/// has no session. A frontend that attaches to it is told that the session
/// ended, rather than being given a new terminal.
#[tokio::test]
async fn attaching_to_a_pane_without_a_terminal_reports_an_ended_session() -> TestResult {
    let fixture = Fixture::start().await?;
    let server = &fixture.server;
    let session = server.create_tab(&fixture.cwd).await?;

    // A file browser split off the terminal.
    let split: Value = server
        .checked(
            server
                .http
                .post(server.url(&format!("/api/tabs/{}/pane/files", session.tab_id)))
                .bearer_auth(TOKEN)
                .json(&json!({
                    "path": fixture.cwd,
                    "target_pane_id": session.pane_id,
                    "direction": "right",
                }))
                .send()
                .await?,
        )
        .await?
        .json()
        .await?;
    let files_pane = split["new_pane_id"]
        .as_str()
        .ok_or_else(|| test_error("the response has no new_pane_id"))?;

    let mut terminal = server.attach(files_pane, 80, 24).await?;
    terminal.wait_for_message("session_exit").await?;

    // The terminal of the tab is untouched: it still ends as usual. The tab
    // stays, as it holds the file browser.
    let mut terminal = server.attach(&session.pane_id, 80, 24).await?;
    terminal.type_text("exit\r").await?;
    terminal.wait_for_exit().await
}

/// The websocket only ever attaches to a terminal that exists. A pane that
/// does not exist, or a request that carries a command to run, is refused
/// before the connection is upgraded: a client that is allowed in must not be
/// able to spawn terminals at will.
#[tokio::test]
async fn a_socket_for_an_unknown_pane_or_with_a_command_is_refused() -> TestResult {
    let fixture = Fixture::start().await?;
    let server = &fixture.server;
    let session = server.create_tab(&fixture.cwd).await?;

    assert_eq!(
        server.refused_websocket("/ws?paneId=not-a-pane").await?,
        reqwest::StatusCode::FORBIDDEN
    );
    assert_eq!(server.refused_websocket("/ws").await?, reqwest::StatusCode::BAD_REQUEST);
    assert_eq!(
        server.refused_websocket(&format!("/ws?paneId={}&argv=rm%20-rf", session.pane_id)).await?,
        reqwest::StatusCode::BAD_REQUEST
    );

    server.close_session(&session).await
}
