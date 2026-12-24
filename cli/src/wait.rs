//! `dinotty wait`: subscribe to `/ws/events` until a condition matches.
//!
//! Event conditions (`approval`, `change`, `worker_done`, `pane_closed`) and
//! the local idle timer are driven by the server event stream; no screen
//! polling happens here. Startup and reconnect reconcile once with
//! `GET /api/attention` (approval) and `GET /api/workflows/runs/:id`
//! (`--run` / `--after-seq`) so an edge that fired before the WebSocket
//! subscribed is still caught.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tungstenite::client::IntoClientRequest;
use tungstenite::http::HeaderValue;
use tungstenite::{connect, Message, WebSocket};

use crate::api::HttpClient;
use crate::args::WaitUntil;
use crate::commands;
use crate::error::CliError;

type EventSocket = WebSocket<tungstenite::stream::MaybeTlsStream<std::net::TcpStream>>;

const WORKER_SIGNAL_KINDS: &[&str] = &["done", "blocked", "failed", "question"];
const RECONNECT_MIN: Duration = Duration::from_secs(1);
const RECONNECT_MAX: Duration = Duration::from_secs(5);

/// Why `dinotty wait` stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitReason {
    Approval,
    Change,
    Idle,
    WorkerDone,
    PaneClosed,
    Timeout,
}

impl WaitReason {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Approval => "approval",
            Self::Change => "change",
            Self::Idle => "idle",
            Self::WorkerDone => "worker_done",
            Self::PaneClosed => "pane_closed",
            Self::Timeout => "timeout",
        }
    }
}

/// Condition-specific details carried by a [`WaitEvent`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WaitDetail {
    Approval {
        kind: String,
        marker: String,
        occurred_at: u64,
    },
    Change {
        occurred_at: u64,
    },
    Idle {
        idle_seconds: u64,
    },
    WorkerDone {
        kind: String,
        text: String,
        run_id: Option<String>,
        worker_id: Option<String>,
        seq: Option<u64>,
        occurred_at: u64,
    },
    PaneClosed {
        exit_code: Option<i64>,
    },
}

/// A pane event observed by `dinotty wait`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaitEvent {
    pub pane_id: String,
    pub reason: WaitReason,
    pub detail: WaitDetail,
}

/// The terminal state of `dinotty wait`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WaitOutcome {
    Event(WaitEvent),
    Timeout { waited: Duration },
}

/// Parsed options for one wait invocation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaitOptions {
    pub pane_ids: Vec<String>,
    pub until: Vec<WaitUntil>,
    pub run_id: Option<String>,
    pub after_seq: Option<u64>,
    pub timeout: Duration,
    pub idle_for: Duration,
}

/// Pure condition matcher: feed server events in, get the first matching
/// [`WaitEvent`] out, plus local idle deadlines.
#[derive(Clone, Debug)]
pub struct WaitMachine {
    until: Vec<WaitUntil>,
    pane_ids: Vec<String>,
    run_id: Option<String>,
    idle_for: Duration,
    last_change: HashMap<String, Instant>,
}

impl WaitMachine {
    #[must_use]
    pub fn new(options: &WaitOptions, start: Instant) -> Self {
        let last_change =
            options.pane_ids.iter().map(|pane| (pane.clone(), start)).collect::<HashMap<_, _>>();
        Self {
            until: options.until.clone(),
            pane_ids: options.pane_ids.clone(),
            run_id: options.run_id.clone(),
            idle_for: options.idle_for,
            last_change,
        }
    }

    fn wants(&self, condition: WaitUntil) -> bool {
        self.until.contains(&condition)
    }

    fn watches_pane(&self, pane_id: &str) -> bool {
        self.pane_ids.iter().any(|watched| watched == pane_id)
    }

    fn pane_allowed(&self, pane_id: &str) -> bool {
        self.pane_ids.is_empty() || self.watches_pane(pane_id)
    }

    /// Consume one server event (`{"event": "...", "data": {...}}`). Updates
    /// the run baseline for observed worker signals and returns a wait event
    /// when a condition matches. Priority: approval over change.
    pub fn on_event(
        &mut self,
        event: &Value,
        now: Instant,
        run_baseline: &mut Option<u64>,
    ) -> Option<WaitEvent> {
        let name = event.get("event").and_then(Value::as_str)?;
        let data = event.get("data")?;
        let pane_id = string_field(data, "pane_id");
        match name {
            "pane_attention" => {
                if self.wants(WaitUntil::Approval) && self.watches_pane(&pane_id) {
                    return Some(WaitEvent {
                        pane_id,
                        reason: WaitReason::Approval,
                        detail: WaitDetail::Approval {
                            kind: string_field(data, "kind"),
                            marker: string_field(data, "marker"),
                            occurred_at: u64_field(data, "occurred_at"),
                        },
                    });
                }
                None
            }
            "pane_changed" => {
                if !self.watches_pane(&pane_id) {
                    return None;
                }
                self.last_change.insert(pane_id.clone(), now);
                if self.wants(WaitUntil::Change) {
                    return Some(WaitEvent {
                        pane_id,
                        reason: WaitReason::Change,
                        detail: WaitDetail::Change {
                            occurred_at: u64_field(data, "occurred_at"),
                        },
                    });
                }
                None
            }
            "worker_signal" => {
                if !self.wants(WaitUntil::WorkerDone) {
                    return None;
                }
                let kind = string_field(data, "kind");
                if !WORKER_SIGNAL_KINDS.contains(&kind.as_str()) {
                    return None;
                }
                let signal_run = data.get("run_id").and_then(Value::as_str).map(str::to_string);
                if let Some(expected) = self.run_id.as_deref() {
                    if signal_run.as_deref() != Some(expected) {
                        return None;
                    }
                    if let Some(seq) = data.get("seq").and_then(Value::as_u64) {
                        *run_baseline =
                            Some(run_baseline.map_or(seq, |baseline| baseline.max(seq)));
                    }
                }
                if !self.pane_allowed(&pane_id) {
                    return None;
                }
                Some(WaitEvent {
                    pane_id,
                    reason: WaitReason::WorkerDone,
                    detail: WaitDetail::WorkerDone {
                        kind,
                        text: string_field(data, "text"),
                        run_id: signal_run,
                        worker_id: data
                            .get("worker_id")
                            .and_then(Value::as_str)
                            .map(str::to_string),
                        seq: data.get("seq").and_then(Value::as_u64),
                        occurred_at: u64_field(data, "occurred_at"),
                    },
                })
            }
            "session_closed" => {
                if self.watches_pane(&pane_id) {
                    return Some(WaitEvent {
                        pane_id,
                        reason: WaitReason::PaneClosed,
                        detail: WaitDetail::PaneClosed {
                            exit_code: data.get("exit_code").and_then(Value::as_i64),
                        },
                    });
                }
                None
            }
            _ => None,
        }
    }

    /// Return an `idle` event when any watched pane has been quiet for
    /// `idle_for`.
    #[must_use]
    pub fn due(&self, now: Instant) -> Option<WaitEvent> {
        if !self.wants(WaitUntil::Idle) {
            return None;
        }
        let (pane_id, since) = self
            .pane_ids
            .iter()
            .filter_map(|pane| {
                let since = *self.last_change.get(pane)?;
                (since + self.idle_for <= now).then(|| (pane.clone(), since))
            })
            .min_by_key(|(_, since)| *since)?;
        Some(WaitEvent {
            pane_id,
            reason: WaitReason::Idle,
            detail: WaitDetail::Idle {
                idle_seconds: now.saturating_duration_since(since).as_secs(),
            },
        })
    }

    /// Earliest instant at which `due` can fire.
    #[must_use]
    pub fn next_idle_deadline(&self) -> Option<Instant> {
        if !self.wants(WaitUntil::Idle) {
            return None;
        }
        self.pane_ids
            .iter()
            .filter_map(|pane| self.last_change.get(pane).map(|since| *since + self.idle_for))
            .min()
    }
}

fn string_field(value: &Value, key: &str) -> String {
    value.get(key).and_then(Value::as_str).unwrap_or_default().to_string()
}

fn u64_field(value: &Value, key: &str) -> u64 {
    value.get(key).and_then(Value::as_u64).unwrap_or_default()
}

// ─── WebSocket event stream ───

enum StreamMsg {
    Connected { initial: bool },
    Event(Value),
    Fatal(CliError),
}

struct StopOnDrop(Arc<AtomicBool>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

fn stream_closed_error() -> CliError {
    CliError::runtime("REQUEST_FAILED", "event stream closed unexpectedly")
        .with_hint("is Dinotty running? Set DINOTTY_URL or --url")
}

fn ws_url(base_url: &str) -> String {
    let trimmed = base_url.trim_end_matches('/');
    let socket = if let Some(rest) = trimmed.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = trimmed.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        trimmed.to_string()
    };
    format!("{socket}/ws/events")
}

fn connect_stream(url: &str, token: Option<&str>) -> Result<EventSocket, CliError> {
    let mut request = url.into_client_request().map_err(|error| {
        CliError::runtime("INVALID_URL", format!("invalid events WebSocket URL {url:?}: {error}"))
    })?;
    if let Some(token) = token {
        let header = HeaderValue::from_str(&format!("Bearer {token}")).map_err(|error| {
            CliError::runtime("INVALID_TOKEN", format!("cannot send token header: {error}"))
        })?;
        request.headers_mut().insert("Authorization", header);
    }
    connect(request).map(|(socket, _response)| socket).map_err(ws_connect_error)
}

fn ws_connect_error(error: tungstenite::Error) -> CliError {
    match error {
        tungstenite::Error::Http(response) => {
            let status = response.status();
            let code = match status.as_u16() {
                401 => "UNAUTHORIZED",
                403 => "FORBIDDEN",
                404 => "NOT_FOUND",
                _ => "HTTP_ERROR",
            };
            let mut error = CliError::runtime(
                code,
                format!("events WebSocket rejected with HTTP {}", status.as_u16()),
            );
            if status.as_u16() == 401 {
                error.hint =
                    Some("check the token (--token / DINOTTY_TOKEN) or connect on loopback".into());
            }
            error
        }
        other => CliError::runtime(
            "REQUEST_FAILED",
            format!("cannot connect to events WebSocket: {other}"),
        )
        .with_hint("is Dinotty running? Set DINOTTY_URL or --url"),
    }
}

fn parse_event_message(text: &str) -> Option<Value> {
    let value: Value = serde_json::from_str(text).ok()?;
    (value.get("type").and_then(Value::as_str) == Some("event"))
        .then(|| value.get("event").cloned())
        .flatten()
}

fn spawn_event_stream(http: &HttpClient, tx: mpsc::Sender<StreamMsg>, stop: Arc<AtomicBool>) {
    let url = ws_url(http.base_url());
    let token = http.token().map(str::to_string);
    std::thread::spawn(move || {
        let mut first = true;
        let mut backoff = RECONNECT_MIN;
        loop {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            match connect_stream(&url, token.as_deref()) {
                Ok(mut socket) => {
                    if tx.send(StreamMsg::Connected { initial: first }).is_err() {
                        return;
                    }
                    first = false;
                    backoff = RECONNECT_MIN;
                    read_socket(&mut socket, &tx, &stop);
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    interruptible_sleep(Duration::from_millis(200), &stop);
                }
                Err(error) => {
                    if first {
                        let _ = tx.send(StreamMsg::Fatal(error));
                        return;
                    }
                    interruptible_sleep(backoff, &stop);
                    backoff = (backoff * 2).min(RECONNECT_MAX);
                }
            }
        }
    });
}

fn interruptible_sleep(duration: Duration, stop: &AtomicBool) {
    let deadline = Instant::now() + duration;
    while !stop.load(Ordering::Relaxed) {
        let now = Instant::now();
        if now >= deadline {
            return;
        }
        std::thread::sleep((deadline - now).min(Duration::from_millis(50)));
    }
}

fn read_socket(socket: &mut EventSocket, tx: &mpsc::Sender<StreamMsg>, stop: &AtomicBool) {
    loop {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        match socket.read() {
            Ok(Message::Text(text)) => {
                if let Some(event) = parse_event_message(text.as_str()) {
                    if tx.send(StreamMsg::Event(event)).is_err() {
                        return;
                    }
                }
            }
            Ok(Message::Ping(payload)) => {
                if socket.send(Message::Pong(payload)).is_err() {
                    return;
                }
            }
            Ok(Message::Close(_)) | Err(_) => return,
            Ok(_) => {}
        }
    }
}

// ─── Startup / reconnect reconciliation ───

fn reconcile_attention(
    http: &HttpClient,
    options: &WaitOptions,
) -> Result<Option<WaitEvent>, CliError> {
    if !options.until.contains(&WaitUntil::Approval) {
        return Ok(None);
    }
    let value = commands::attention(http)?;
    let panes = value.get("panes").and_then(Value::as_array).cloned().unwrap_or_default();
    for pane in panes {
        let pane_id = string_field(&pane, "pane_id");
        if options.pane_ids.iter().any(|watched| watched == &pane_id) {
            return Ok(Some(WaitEvent {
                pane_id,
                reason: WaitReason::Approval,
                detail: WaitDetail::Approval {
                    kind: string_field(&pane, "kind"),
                    marker: string_field(&pane, "marker"),
                    occurred_at: 0,
                },
            }));
        }
    }
    Ok(None)
}

/// Query the run once and return `(reconciled event after after_seq, max seq)`.
fn reconcile_run(
    http: &HttpClient,
    options: &WaitOptions,
    after_seq: Option<u64>,
) -> Result<(Option<WaitEvent>, u64), CliError> {
    let Some(run_id) = options.run_id.as_deref() else {
        return Ok((None, 0));
    };
    let run = commands::workflow_run(http, run_id)?;
    let mut max_seq = 0_u64;
    let mut earliest: Option<(u64, Value)> = None;
    if let Some(sequence) = run.get("sequence").and_then(Value::as_array) {
        for item in sequence {
            let seq = item.get("seq").and_then(Value::as_u64).unwrap_or(0);
            max_seq = max_seq.max(seq);
            let Some(after) = after_seq else {
                continue;
            };
            if seq <= after {
                continue;
            }
            let kind = item.get("kind").and_then(Value::as_str).unwrap_or_default();
            let from = item.get("from").and_then(Value::as_str).unwrap_or_default();
            if !WORKER_SIGNAL_KINDS.contains(&kind) || matches!(from, "user" | "manager") {
                continue;
            }
            if earliest.as_ref().is_none_or(|(seen, _)| seq < *seen) {
                earliest = Some((seq, item.clone()));
            }
        }
    }
    let event = earliest.and_then(|(seq, item)| {
        let worker_id = item.get("from").and_then(Value::as_str).unwrap_or_default().to_string();
        let pane_id = run
            .get("workers")
            .and_then(Value::as_array)
            .and_then(|workers| {
                workers.iter().find(|worker| {
                    worker.get("id").and_then(Value::as_str) == Some(worker_id.as_str())
                })
            })
            .and_then(|worker| worker.get("pane_id"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if !options.pane_ids.is_empty() && !options.pane_ids.contains(&pane_id) {
            return None;
        }
        Some(WaitEvent {
            pane_id,
            reason: WaitReason::WorkerDone,
            detail: WaitDetail::WorkerDone {
                kind: item.get("kind").and_then(Value::as_str).unwrap_or_default().to_string(),
                text: item.get("text").and_then(Value::as_str).unwrap_or_default().to_string(),
                run_id: Some(
                    run.get("run_id").and_then(Value::as_str).unwrap_or(run_id).to_string(),
                ),
                worker_id: Some(worker_id),
                seq: Some(seq),
                occurred_at: 0,
            },
        })
    });
    Ok((event, max_seq))
}

fn wait_initial_connection(
    rx: &mpsc::Receiver<StreamMsg>,
    start: Instant,
    timeout: Duration,
) -> Result<bool, CliError> {
    loop {
        let message = if timeout.is_zero() {
            rx.recv().map_err(|_| stream_closed_error())?
        } else {
            let remaining = timeout.saturating_sub(start.elapsed());
            if remaining.is_zero() {
                return Ok(false);
            }
            match rx.recv_timeout(remaining) {
                Ok(message) => message,
                Err(RecvTimeoutError::Timeout) => return Ok(false),
                Err(RecvTimeoutError::Disconnected) => return Err(stream_closed_error()),
            }
        };
        match message {
            StreamMsg::Connected { .. } => return Ok(true),
            StreamMsg::Fatal(error) => return Err(error),
            StreamMsg::Event(_) => {}
        }
    }
}

fn handle_stream_msg(
    http: &HttpClient,
    options: &WaitOptions,
    machine: &mut WaitMachine,
    run_baseline: &mut Option<u64>,
    message: StreamMsg,
) -> Result<Option<WaitEvent>, CliError> {
    match message {
        StreamMsg::Fatal(error) => Err(error),
        StreamMsg::Connected { initial } => {
            if initial {
                return Ok(None);
            }
            // Reconnect: reconcile history since the last observed sequence.
            if let Some(event) = reconcile_attention(http, options)? {
                return Ok(Some(event));
            }
            if options.run_id.is_some() {
                let baseline = (*run_baseline).unwrap_or(options.after_seq.unwrap_or(0));
                let (event, max_seq) = reconcile_run(http, options, Some(baseline))?;
                *run_baseline = Some(max_seq.max(baseline));
                if let Some(event) = event {
                    return Ok(Some(event));
                }
            }
            Ok(None)
        }
        StreamMsg::Event(event) => Ok(machine.on_event(&event, Instant::now(), run_baseline)),
    }
}

/// Subscribe to the server event stream and wait until a condition matches or
/// the timeout elapses. A zero timeout means "wait forever".
///
/// # Errors
/// Returns API/connection errors, including `open_api_disabled` for
/// `--until approval` and `run_not_found` for an unknown `--run` id.
pub fn wait_for_event(http: &HttpClient, options: &WaitOptions) -> Result<WaitOutcome, CliError> {
    let start = Instant::now();
    let (tx, rx) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    spawn_event_stream(http, tx, Arc::clone(&stop));
    let _guard = StopOnDrop(stop);
    let mut machine = WaitMachine::new(options, start);
    let mut run_baseline: Option<u64> = None;

    if !wait_initial_connection(&rx, start, options.timeout)? {
        return Ok(WaitOutcome::Timeout { waited: start.elapsed() });
    }

    // Startup reconciliation: the server already subscribed us before the
    // upgrade completed, so anything emitted after this point is queued.
    if let Some(event) = reconcile_attention(http, options)? {
        return Ok(WaitOutcome::Event(event));
    }
    if options.run_id.is_some() {
        let (event, max_seq) = reconcile_run(http, options, options.after_seq)?;
        run_baseline = Some(max_seq.max(options.after_seq.unwrap_or(0)));
        if let Some(event) = event {
            return Ok(WaitOutcome::Event(event));
        }
    }

    loop {
        while let Ok(message) = rx.try_recv() {
            if let Some(event) =
                handle_stream_msg(http, options, &mut machine, &mut run_baseline, message)?
            {
                return Ok(WaitOutcome::Event(event));
            }
        }

        let now = Instant::now();
        if let Some(event) = machine.due(now) {
            return Ok(WaitOutcome::Event(event));
        }
        if !options.timeout.is_zero() && now.saturating_duration_since(start) >= options.timeout {
            return Ok(WaitOutcome::Timeout { waited: now.saturating_duration_since(start) });
        }

        let timeout_deadline = (!options.timeout.is_zero()).then(|| start + options.timeout);
        let next = [machine.next_idle_deadline(), timeout_deadline].into_iter().flatten().min();
        let received = match next {
            Some(deadline) => rx.recv_timeout(deadline.saturating_duration_since(now)),
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match received {
            Ok(message) => {
                if let Some(event) =
                    handle_stream_msg(http, options, &mut machine, &mut run_baseline, message)?
                {
                    return Ok(WaitOutcome::Event(event));
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Err(stream_closed_error()),
        }
    }
}

// ─── Output ───

#[must_use]
pub fn wait_event_summary(event: &WaitEvent) -> String {
    match &event.detail {
        WaitDetail::WorkerDone { kind, text, run_id, worker_id, .. } => {
            let actor = worker_id.as_deref().unwrap_or("worker");
            let run = run_id.as_deref().unwrap_or("<unknown>");
            if text.is_empty() {
                format!("worker_done {actor} {kind} (run {run}) pane {}", event.pane_id)
            } else {
                format!("worker_done {actor} {kind} (run {run}) pane {}: {text}", event.pane_id)
            }
        }
        _ => format!("{} pane {}", event.reason.as_str(), event.pane_id),
    }
}

#[must_use]
pub fn wait_timeout_summary(waited: Duration) -> String {
    format!("timeout after {}s", waited.as_secs())
}

#[must_use]
pub fn wait_event_json(event: &WaitEvent) -> Value {
    let reason = event.reason.as_str();
    let pane_id = &event.pane_id;
    match &event.detail {
        WaitDetail::Approval { kind, marker, occurred_at } => json!({
            "reason": reason,
            "pane_id": pane_id,
            "kind": kind,
            "marker": marker,
            "occurred_at": occurred_at,
        }),
        WaitDetail::Change { occurred_at } => json!({
            "reason": reason,
            "pane_id": pane_id,
            "occurred_at": occurred_at,
        }),
        WaitDetail::Idle { idle_seconds } => json!({
            "reason": reason,
            "pane_id": pane_id,
            "idle_seconds": idle_seconds,
        }),
        WaitDetail::WorkerDone { kind, text, run_id, worker_id, seq, occurred_at } => json!({
            "reason": reason,
            "pane_id": pane_id,
            "kind": kind,
            "text": text,
            "run_id": run_id,
            "worker_id": worker_id,
            "seq": seq,
            "occurred_at": occurred_at,
        }),
        WaitDetail::PaneClosed { exit_code } => json!({
            "reason": reason,
            "pane_id": pane_id,
            "exit_code": exit_code,
        }),
    }
}

#[must_use]
pub fn wait_timeout_json(waited: Duration) -> Value {
    json!({
        "reason": WaitReason::Timeout.as_str(),
        "waited_seconds": waited.as_secs(),
    })
}

#[cfg(test)]
#[path = "wait_tests.rs"]
mod tests;
