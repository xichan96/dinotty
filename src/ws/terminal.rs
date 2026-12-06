use std::net::SocketAddr;
use std::sync::{
    atomic::{AtomicU32, Ordering},
    Arc,
};

use axum::{
    extract::{
        ws::{Message, WebSocket},
        ConnectInfo, Query, State, WebSocketUpgrade,
    },
    http::StatusCode,
    response::IntoResponse,
};
use futures_util::{stream::SplitStream, SinkExt, StreamExt};
use tokio::task::JoinHandle;
use tracing::{error, info, warn};

use crate::history::HistoryState;
use crate::platform::{shell::ShellPreference, shell_probe::ShellProbeService};
use crate::session::{Session, SessionClientEvent, SessionManager, SessionStatus};
use crate::settings::SettingsState;

use super::types::{ClientMsg, ServerMsg, WsQuery};

#[allow(clippy::unused_async, clippy::too_many_arguments)]
pub async fn ws_handler(
    ws: WebSocketUpgrade,
    Query(q): Query<WsQuery>,
    State(manager): State<Arc<SessionManager>>,
    State(history): State<HistoryState>,
    State(settings): State<SettingsState>,
    State(shell_probe): State<Arc<ShellProbeService>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: axum::http::HeaderMap,
) -> impl IntoResponse {
    // WebSocket connections only attach to panes already created through /api/tabs.
    // Reject argv explicitly so a reconnect can never silently turn into a spawn request.
    if q.argv.is_some() {
        return StatusCode::BAD_REQUEST.into_response();
    }
    // paneId must reference a tab created via /api/tabs (or the sync WS
    // CreateTab message); otherwise an authenticated client could spawn
    // unbounded orphan PTYs by connecting with random/empty paneIds. Cookie
    // session auth (auth_middleware) handles access control; this check
    // prevents resource exhaustion.
    let Some(pane_id) = q.pane_id else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !manager.is_pane_in_any_tab(&pane_id) {
        return StatusCode::FORBIDDEN.into_response();
    }

    // The same origin gate `/ws/sync` and `/ws/watch` apply. This socket takes
    // terminal input, so an origin that is not the app itself must not open it:
    // a page on another localhost port is same-host, which the loopback
    // whitelist already lets past authentication.
    let (allowed_origins, trusted_proxies) = {
        let s = settings.read().await;
        (s.auth.allowed_origins.clone(), s.auth.trusted_proxies.clone())
    };
    let real_ip = crate::auth::real_client_ip(&headers, addr.ip(), &trusted_proxies);
    if !crate::auth::check_ws_origin(&headers, &allowed_origins, real_ip, &trusted_proxies) {
        warn!(
            "ws: reject origin {:?} for pane {pane_id}",
            headers.get("origin").and_then(|value| value.to_str().ok())
        );
        return StatusCode::FORBIDDEN.into_response();
    }

    ws.on_upgrade(move |socket| {
        handle_socket(socket, pane_id, manager, history, settings, shell_probe)
    })
    .into_response()
}

/// What a session sends to one of its clients.
type EventStream = tokio::sync::mpsc::Receiver<SessionClientEvent>;

/// What one connection to a terminal owns: both halves of the socket, the
/// tasks that serve it, and the history that the commands of the user go to.
struct Connection {
    pane_id: String,
    /// What the frontend sends.
    ws_rx: SplitStream<WebSocket>,
    /// Where the tasks that serve the connection put what goes to the frontend.
    ws_out_tx: tokio::sync::mpsc::UnboundedSender<Message>,
    /// The pings that were not answered, shared with the task that sends them.
    missed_pongs: Arc<AtomicU32>,
    history: HistoryState,
    /// Writes to the socket what the other tasks queue.
    writer: JoinHandle<()>,
    /// Keeps the connection alive through NATs and proxies, and closes it when
    /// the frontend stops answering.
    pinger: JoinHandle<()>,
}

impl Connection {
    /// Splits the socket and starts the tasks that write to it and keep it alive.
    fn new(socket: WebSocket, pane_id: String, history: HistoryState) -> Self {
        let (mut ws_tx, ws_rx) = socket.split();

        // Channel for all outbound WS messages (PTY output, Ping, Pong)
        let (ws_out_tx, mut ws_out_rx) = tokio::sync::mpsc::unbounded_channel::<Message>();

        // Writer task: reads from channel, writes to WebSocket sink
        let writer = tokio::spawn(async move {
            while let Some(msg) = ws_out_rx.recv().await {
                if ws_tx.send(msg).await.is_err() {
                    break;
                }
            }
        });

        // Ping sender task: keep connection alive through NAT/proxy.
        // Tracks missed pongs: two consecutive pings that go unanswered (60s)
        // close the connection.
        let missed_pongs = Arc::new(AtomicU32::new(0));
        let ping_tx = ws_out_tx.clone();
        let pong_counter = Arc::clone(&missed_pongs);
        let pinger = tokio::spawn(async move {
            let mut interval = tokio::time::interval(std::time::Duration::from_secs(30));
            interval.tick().await; // skip first immediate tick
            loop {
                interval.tick().await;
                if ping_tx.send(Message::Ping(vec![])).is_err() {
                    break;
                }
                if pong_counter.fetch_add(1, Ordering::Relaxed) >= 2 {
                    let _ = ping_tx.send(Message::Close(None));
                    break;
                }
            }
        });

        Self { pane_id, ws_rx, ws_out_tx, missed_pongs, history, writer, pinger }
    }

    /// Queues a message for the frontend. `false` when the connection is gone.
    fn send(&self, message: &ServerMsg<'_>) -> bool {
        self.ws_out_tx.send(Message::Text(json_of(message))).is_ok()
    }

    /// Stops the pings, and waits for what was queued to be written.
    async fn close(self) {
        self.pinger.abort();
        drop(self.ws_out_tx);
        let _ = self.writer.await;
    }

    /// Starts the task that brings the frontend what the session sends to this
    /// client, until the session closes the channel.
    fn forward_events(&self, mut events: EventStream) -> JoinHandle<()> {
        let ws_out_tx = self.ws_out_tx.clone();
        let pane_id = self.pane_id.clone();
        tokio::spawn(async move {
            while let Some(event) = events.recv().await {
                let msg = json_of(&event_message(&event));
                if ws_out_tx.send(Message::Text(msg)).is_err() {
                    info!("WS forwarder: send failed, exiting pane={}", pane_id);
                    break;
                }
            }
            info!("WS forwarder: channel closed, exiting pane={}", pane_id);
        })
    }

    /// Applies what the frontend sends, until it closes the connection or the
    /// socket fails.
    async fn read_frontend(&mut self, session: &Session, client_id: u64) {
        // The line the user is typing, followed so that it can go to the
        // history when it is submitted.
        let mut typed = TypedLine::default();

        while let Some(Ok(msg)) = self.ws_rx.next().await {
            match msg {
                Message::Text(text) => match serde_json::from_str::<ClientMsg>(&text) {
                    Ok(ClientMsg::Input { data, claim }) => {
                        // Apply a size claim before writing the keystroke that
                        // triggered it, so the shell receives it at the native
                        // grid (resize-then-write ordering).
                        if let Some(claim) = claim {
                            if let Err(e) =
                                session.claim_and_resize(client_id, claim.cols, claim.rows).await
                            {
                                warn!("input claim failed: {e}, pane={}", self.pane_id);
                            }
                        }
                        typed.feed(&data, |command| {
                            let history = self.history.clone();
                            let command = command.to_string();
                            tokio::spawn(async move { history.push_realtime(&command).await });
                        });
                        let tx = session
                            .input_tx
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        if let Some(tx) = tx.as_ref() {
                            let _ = tx.send(data);
                        }
                    }
                    Ok(ClientMsg::Resize { cols, rows }) => {
                        session.resize_debounced(client_id, cols, rows);
                    }
                    Ok(ClientMsg::Claim { cols, rows }) => {
                        if let Err(e) = session.claim_and_resize(client_id, cols, rows).await {
                            warn!("claim failed: {e}, pane={}", self.pane_id);
                        }
                    }
                    Ok(ClientMsg::SnapshotRequest { cols, rows, claim }) => {
                        if let Err(e) = session
                            .atomic_resize_and_snapshot_for_client(client_id, cols, rows, claim)
                            .await
                        {
                            warn!("snapshot_request failed: {e}, pane={}", self.pane_id);
                        }
                    }
                    // A message the server cannot read comes from a frontend
                    // that speaks another version of the protocol, or is
                    // broken. That is not a failure of the server.
                    Err(e) => warn!("ws: unreadable message from pane {}: {e}", self.pane_id),
                },
                Message::Ping(data) => {
                    let _ = self.ws_out_tx.send(Message::Pong(data));
                }
                Message::Pong(_) => {
                    self.missed_pongs.store(0, Ordering::Relaxed);
                }
                Message::Close(_) => break,
                Message::Binary(_) => {}
            }
        }
    }

    /// Serves a frontend that has been attached to `session` as `client_id`,
    /// until the connection ends. What the session sends to the client
    /// arrives on `events`.
    async fn serve_client(&mut self, session: &Arc<Session>, client_id: u64, events: EventStream) {
        let forwarder = self.forward_events(events);
        start_input_writer(session, &self.pane_id);

        self.read_frontend(session, client_id).await;

        forwarder.abort();
        self.writer.abort();
        self.pinger.abort();
        session.remove_client(client_id);

        if !session.has_clients() {
            session.set_status(SessionStatus::Detached { since: std::time::Instant::now() });
            info!("Session detached (all clients gone): pane={}", self.pane_id);
        }
    }
}

/// A message as it goes to the frontend.
#[expect(clippy::expect_used, reason = "serializing server messages is infallible")]
fn json_of(message: &impl serde::Serialize) -> String {
    serde_json::to_string(message).expect("serialization is infallible")
}

/// The message that tells a client about an `event` of its session.
fn event_message(event: &SessionClientEvent) -> ServerMsg<'_> {
    match event {
        SessionClientEvent::Output(data) => ServerMsg::Output { data },
        SessionClientEvent::Resize { cols, rows } => ServerMsg::Resize { cols: *cols, rows: *rows },
        SessionClientEvent::SessionExit { .. } => ServerMsg::SessionExit,
        SessionClientEvent::SyncBegin => ServerMsg::SyncBegin,
        SessionClientEvent::SyncEnd => ServerMsg::SyncEnd,
        SessionClientEvent::ReplayBegin { cols, rows } => {
            ServerMsg::ReplayBegin { cols: *cols, rows: *rows }
        }
        SessionClientEvent::ReplayEnd => ServerMsg::ReplayEnd,
    }
}

/// Starts the task that writes to the terminal what the connection queued for
/// it. The channel it reads replaces the one before it, so a connection that
/// has been superseded can no longer write.
fn start_input_writer(session: &Arc<Session>, pane_id: &str) {
    let mut input_rx = session.replace_input_channel();
    let write_session = Arc::clone(session);
    let write_pane = pane_id.to_string();
    let is_ssh = write_session.is_ssh();
    tokio::spawn(async move {
        while let Some(first) = input_rx.recv().await {
            if write_session.is_exited() {
                break;
            }
            // Batch: drain all pending messages to minimize lock acquisitions
            let mut batch = first;
            while let Ok(data) = input_rx.try_recv() {
                batch.push_str(&data);
            }
            let batch_len = batch.len();
            let result = if is_ssh {
                write_session.write_input_async(batch.as_bytes()).await
            } else {
                let session = Arc::clone(&write_session);
                tokio::task::spawn_blocking(move || session.write_input_blocking(batch.as_bytes()))
                    .await
                    .unwrap_or_else(|e| Err(e.to_string()))
            };
            match result {
                Ok(()) => {}
                Err(e) => {
                    error!("PTY write error ({}B): {}, pane={}", batch_len, e, write_pane);
                    break;
                }
            }
        }
        info!("PTY write task exited, pane={}", write_pane);
    });
}

/// The line a user is typing, followed through the keystrokes that reach the
/// terminal, so that a command can go to the history when it is submitted.
#[derive(Default)]
struct TypedLine(String);

impl TypedLine {
    /// Takes the keystrokes of one message. Every line submitted along the way
    /// is handed to `submitted`, trimmed; a blank line is dropped.
    fn feed(&mut self, keystrokes: &str, mut submitted: impl FnMut(&str)) {
        for ch in keystrokes.chars() {
            match ch {
                '\r' | '\n' => {
                    let line = self.0.trim();
                    if !line.is_empty() {
                        submitted(line);
                    }
                    self.0.clear();
                }
                // Backspace and delete.
                '\x7f' | '\x08' => {
                    self.0.pop();
                }
                // Ctrl-C and Ctrl-U discard the line.
                '\x03' | '\x15' => self.0.clear(),
                _ if ch.is_control() => {}
                _ => self.0.push(ch),
            }
        }
    }
}

/// What came of a frontend joining the session of its pane.
enum Joined {
    /// The frontend is up to date, as client `u64`, and reads the events.
    UpToDate(u64, EventStream),
    /// There is nothing to serve it with: the session is gone, or the
    /// connection is. The frontend has been told what applies to it.
    Unserved,
}

/// Brings a frontend that joins `session`, on a reconnect or as a second
/// client, up to date.
fn attach_to_session(
    connection: &mut Connection,
    manager: &SessionManager,
    session: &Arc<Session>,
) -> Joined {
    info!("Joining existing session: pane={}", connection.pane_id);

    // Connected is mirrored before lifecycle membership revalidation. A
    // concurrent reap therefore vetoes removal before waiting on lifecycle.
    session.set_status(SessionStatus::Connected);
    if !manager.is_current_session(&connection.pane_id, session) {
        session.mark_failed_attach();
        info!("Session closed during reconnect: pane={}", connection.pane_id);
        let _ = connection.send(&ServerMsg::SessionExit);
        return Joined::Unserved;
    }

    let (cols, rows, client_id, events) = {
        let (cols, rows) = *session.size.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (client_id, events) = session.add_client();
        info!(
            "Reconnected (snapshot pending) pane={}: info_cols={}, info_rows={}",
            connection.pane_id, cols, rows
        );
        (cols, rows, client_id, events)
    };
    // Liveness net: if the client never completes the fit-then-snapshot
    // handshake (lost SnapshotRequest, zero-size layout), replay at the
    // current size instead of dropping all live Output forever.
    Session::spawn_snapshot_watchdog(Arc::clone(session), client_id, connection.pane_id.clone());

    // Fit-then-snapshot handshake (proposal 3): send Reconnected with the
    // current session.size as info only - do NOT push scrollback/snapshot
    // yet. The client converges its local layout, fits once, and replies
    // with SnapshotRequest{cols, rows}; the server then resizes PTY+screen
    // to the client's final size atomically with the snapshot, and replies
    // with ReplayBegin -> chunks -> ReplayEnd. add_client sets
    // snapshot_pending=true so broadcast() drops live Output for this
    // client until ReplayEnd is enqueued (effect captured by snapshot).
    let reconnected = ServerMsg::Reconnected { cols, rows };
    info!("Sending reconnected to pane={}: {}", connection.pane_id, json_of(&reconnected));
    if !connection.send(&reconnected) {
        error!("Failed to send reconnected msg to pane={}", connection.pane_id);
        return Joined::Unserved;
    }
    info!("Reconnected sent (snapshot pending SnapshotRequest), pane={}", connection.pane_id);

    Joined::UpToDate(client_id, events)
}

/// Starts a terminal for a frontend that found none. `None` when there is a
/// reason not to, in which case the frontend has been told, or when the
/// terminal cannot be started.
async fn start_session(
    connection: &mut Connection,
    manager: &Arc<SessionManager>,
    settings: &SettingsState,
    shell_probe: &Arc<ShellProbeService>,
) -> Option<(Arc<Session>, u64, EventStream)> {
    let pane_id = connection.pane_id.as_str();

    // If the pane belongs to a registered tab (e.g. SSH) but the session is gone,
    // the session must have exited. Don't silently create a local PTY.
    if manager.is_pane_in_any_tab(pane_id) {
        info!("Pane {pane_id} belongs to a tab but session is gone - sending session_exit");
        let _ = connection.send(&ServerMsg::SessionExit);
        // Keep the connection alive briefly so the client receives the message
        if let Some(Ok(_)) = connection.ws_rx.next().await {}
        return None;
    }

    info!("No existing session found for pane={pane_id}, creating new PTY session");
    let (cwd, shell_preference) = {
        let s = settings.read().await;
        let cwd = s.resolved_default_workspace_root();
        let preference =
            ShellPreference::new(s.shell.clone(), s.shell_path.clone(), s.wsl_distro.clone());
        (cwd, preference)
    };
    let shell_spec = match shell_probe.resolve(&shell_preference).await {
        Ok(spec) => spec,
        Err(error) => {
            error!(code = error.code, detail = %error.detail, "Failed to resolve shell");
            let _ = connection.send(&ServerMsg::SessionError { code: error.code });
            return None;
        }
    };
    let (session, shell_type) = match crate::pty::create_session(
        manager,
        pane_id,
        None,
        None,
        cwd.map(crate::pty::LaunchCwd::Host),
        None,
        Some(shell_spec),
    ) {
        Ok(started) => started,
        Err(e) => {
            error!("{}", e);
            return None;
        }
    };
    manager.register_singleton_tab(pane_id, &session, &shell_type);

    let (client_id, events) = session.add_client();
    // This path never sends Reconnected, so the client has no handshake to
    // trigger a SnapshotRequest. Arm the watchdog so it still receives a
    // replay instead of dropping every Output forever.
    Session::spawn_snapshot_watchdog(Arc::clone(&session), client_id, pane_id.to_string());

    let _ = connection.send(&ServerMsg::ShellInfo { shell_type: &shell_type });

    Some((session, client_id, events))
}

async fn handle_socket(
    socket: WebSocket,
    pane_id: String,
    manager: Arc<SessionManager>,
    history: HistoryState,
    settings: SettingsState,
    shell_probe: Arc<ShellProbeService>,
) {
    info!("WebSocket connected: pane={}", pane_id);
    let mut connection = Connection::new(socket, pane_id, history);

    // A frontend joins the session of its pane if there is one, and gets one
    // started otherwise.
    let (session, client_id, events) =
        if let Some(session) = manager.session_for_attach(&connection.pane_id) {
            match attach_to_session(&mut connection, &manager, &session) {
                Joined::UpToDate(client_id, events) => (session, client_id, events),
                // Nothing more will come of the connection. Closing it waits
                // for what was queued to be written.
                Joined::Unserved => {
                    connection.close().await;
                    return;
                }
            }
        } else {
            match start_session(&mut connection, &manager, &settings, &shell_probe).await {
                Some(started) => started,
                None => return,
            }
        };

    connection.serve_client(&session, client_id, events).await;
}

#[cfg(test)]
mod typed_line_tests {
    use super::TypedLine;

    /// A line goes to the history when it is submitted, a blank one does not,
    /// and what was typed is kept across messages.
    #[test]
    fn a_submitted_line_is_reported_once() {
        let mut typed = TypedLine::default();
        let mut lines = Vec::new();
        typed.feed("echo ", |line| lines.push(line.to_string()));
        typed.feed("hi\n", |line| lines.push(line.to_string()));
        typed.feed("\r", |line| lines.push(line.to_string()));
        typed.feed("  second  \r", |line| lines.push(line.to_string()));
        assert_eq!(lines, ["echo hi", "second"]);
    }

    /// Editing keystrokes edit the line, and discarding ones drop it.
    #[test]
    fn editing_is_followed() {
        let mut typed = TypedLine::default();
        let mut lines = Vec::new();
        typed.feed("abz\x7fc\x08\x15ls -la\r", |line| lines.push(line.to_string()));
        typed.feed("\x03", |line| lines.push(line.to_string()));
        assert_eq!(lines, ["ls -la"]);
    }
}

#[cfg(test)]
mod event_message_tests {
    use super::{event_message, SessionClientEvent};

    /// Every event a session can send to a client has a message of its own type.
    #[test]
    fn every_event_has_its_message() {
        let events = [
            SessionClientEvent::Output("text".into()),
            SessionClientEvent::Resize { cols: 80, rows: 24 },
            SessionClientEvent::SessionExit { pane_id: "pane".into(), exit_code: None },
            SessionClientEvent::SyncBegin,
            SessionClientEvent::SyncEnd,
            SessionClientEvent::ReplayBegin { cols: 80, rows: 24 },
            SessionClientEvent::ReplayEnd,
        ];
        let types: Vec<String> = events
            .iter()
            .map(|event| {
                let message = serde_json::to_value(event_message(event)).unwrap();
                message["type"].as_str().unwrap().to_string()
            })
            .collect();
        assert_eq!(
            types,
            [
                "output",
                "resize",
                "session_exit",
                "sync_begin",
                "sync_end",
                "replay_begin",
                "replay_end"
            ]
        );
    }
}
