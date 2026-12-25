use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tungstenite::Message;

use super::*;

fn options(until: &[WaitUntil], panes: &[&str]) -> WaitOptions {
    WaitOptions {
        pane_ids: panes.iter().map(|pane| (*pane).to_string()).collect(),
        until: until.to_vec(),
        run_id: None,
        after_seq: None,
        timeout: Duration::from_secs(5),
        idle_for: Duration::from_mins(15),
    }
}

fn attention_event(pane_id: &str) -> Value {
    json!({
        "event": "pane_attention",
        "data": {"pane_id": pane_id, "kind": "approval", "marker": "to proceed?", "occurred_at": 11}
    })
}

fn changed_event(pane_id: &str) -> Value {
    json!({"event": "pane_changed", "data": {"pane_id": pane_id, "occurred_at": 12}})
}

fn worker_signal_event(pane_id: &str, kind: &str, run_id: &str, seq: u64) -> Value {
    json!({
        "event": "worker_signal",
        "data": {
            "pane_id": pane_id,
            "kind": kind,
            "text": "fixed",
            "run_id": run_id,
            "worker_id": "w1",
            "seq": seq,
            "occurred_at": 21
        }
    })
}

fn closed_event(pane_id: &str) -> Value {
    json!({"event": "session_closed", "data": {"pane_id": pane_id, "exit_code": 0}})
}

fn run_json(run_id: &str, sequence: &[Value]) -> Value {
    json!({
        "run_id": run_id,
        "sequence": sequence,
        "workers": [{"id": "w1", "pane_id": "p1", "state": "working"}]
    })
}

#[test]
fn wait_machine_matches_attention_change_and_idle() {
    let mut opts = options(&[WaitUntil::Approval, WaitUntil::Change, WaitUntil::Idle], &["p1"]);
    opts.idle_for = Duration::from_secs(30);
    let start = Instant::now();
    let mut machine = WaitMachine::new(&opts, start);
    let mut baseline = None;

    assert!(machine.on_event(&attention_event("p2"), start, &mut baseline).is_none());

    let changed_at = start + Duration::from_secs(10);
    let change = machine.on_event(&changed_event("p1"), changed_at, &mut baseline).unwrap();
    assert_eq!(change.reason, WaitReason::Change);
    assert_eq!(change.pane_id, "p1");

    // Approval matches its own event (the server emits it before PaneChanged).
    let approval = machine.on_event(&attention_event("p1"), changed_at, &mut baseline).unwrap();
    assert_eq!(approval.reason, WaitReason::Approval);
    let WaitDetail::Approval { kind, marker, occurred_at } = approval.detail else {
        panic!("expected approval detail");
    };
    assert_eq!(kind, "approval");
    assert_eq!(marker, "to proceed?");
    assert_eq!(occurred_at, 11);

    // Idle timer resets on PaneChanged: 30s after the change.
    assert!(machine.due(changed_at + Duration::from_secs(29)).is_none());
    let idle = machine.due(changed_at + Duration::from_secs(31)).unwrap();
    assert_eq!(idle.reason, WaitReason::Idle);
    assert_eq!(idle.pane_id, "p1");
    let WaitDetail::Idle { idle_seconds } = idle.detail else { panic!("idle detail") };
    assert_eq!(idle_seconds, 31);
    assert_eq!(machine.next_idle_deadline(), Some(changed_at + Duration::from_secs(30)));
}

#[test]
fn wait_machine_filters_worker_signals_and_updates_baseline() {
    let mut opts = options(&[WaitUntil::WorkerDone], &[]);
    opts.run_id = Some("run-1".into());
    let mut machine = WaitMachine::new(&opts, Instant::now());
    let mut baseline = None;
    let now = Instant::now();

    // working is not a completion wake; other runs are filtered out.
    assert!(machine
        .on_event(&worker_signal_event("p1", "working", "run-1", 1), now, &mut baseline)
        .is_none());
    assert!(machine
        .on_event(&worker_signal_event("p1", "done", "run-2", 2), now, &mut baseline)
        .is_none());
    assert_eq!(baseline, None);

    let event = machine
        .on_event(&worker_signal_event("p1", "done", "run-1", 7), now, &mut baseline)
        .unwrap();
    assert_eq!(baseline, Some(7));
    assert_eq!(event.reason, WaitReason::WorkerDone);
    let WaitDetail::WorkerDone { kind, text, run_id, worker_id, seq, .. } = event.detail else {
        panic!("expected worker detail");
    };
    assert_eq!(kind, "done");
    assert_eq!(text, "fixed");
    assert_eq!(run_id.as_deref(), Some("run-1"));
    assert_eq!(worker_id.as_deref(), Some("w1"));
    assert_eq!(seq, Some(7));
}

#[test]
fn wait_machine_reports_closed_watched_panes() {
    let mut machine = WaitMachine::new(&options(&[WaitUntil::Idle], &["p1"]), Instant::now());
    let mut baseline = None;
    assert!(machine.on_event(&closed_event("p2"), Instant::now(), &mut baseline).is_none());
    let event = machine.on_event(&closed_event("p1"), Instant::now(), &mut baseline).unwrap();
    assert_eq!(event.reason, WaitReason::PaneClosed);
    let WaitDetail::PaneClosed { exit_code } = event.detail else { panic!("closed detail") };
    assert_eq!(exit_code, Some(0));
}

#[test]
fn parses_event_envelopes_and_ignores_other_messages() {
    let wrapped =
        json!({"type": "event", "event": {"event": "pane_changed", "data": {}}}).to_string();
    let parsed = parse_event_message(&wrapped).unwrap();
    assert_eq!(parsed["event"], "pane_changed");
    assert!(parse_event_message(r#"{"type":"pong"}"#).is_none());
    assert!(parse_event_message("not json").is_none());
    assert_eq!(ws_url("http://127.0.0.1:8999/"), "ws://127.0.0.1:8999/ws/events");
    assert_eq!(ws_url("https://example.test/anchor"), "wss://example.test/anchor/ws/events");
}

#[test]
fn summaries_and_json_match_the_documented_shapes() {
    let approval = WaitEvent {
        pane_id: "p1".into(),
        reason: WaitReason::Approval,
        detail: WaitDetail::Approval {
            kind: "approval".into(),
            marker: "to proceed?".into(),
            occurred_at: 5,
        },
    };
    assert_eq!(wait_event_summary(&approval), "approval pane p1");
    let json = wait_event_json(&approval);
    assert_eq!(json["reason"], "approval");
    assert_eq!(json["kind"], "approval");
    assert_eq!(json["marker"], "to proceed?");
    assert_eq!(json["occurred_at"], 5);

    let worker = WaitEvent {
        pane_id: "p1".into(),
        reason: WaitReason::WorkerDone,
        detail: WaitDetail::WorkerDone {
            kind: "done".into(),
            text: "fixed".into(),
            run_id: Some("run-1".into()),
            worker_id: Some("w1".into()),
            seq: Some(3),
            occurred_at: 9,
        },
    };
    assert_eq!(wait_event_summary(&worker), "worker_done w1 done (run run-1) pane p1: fixed");
    let json = wait_event_json(&worker);
    assert_eq!(json["reason"], "worker_done");
    assert_eq!(json["worker_id"], "w1");
    assert_eq!(json["run_id"], "run-1");
    assert_eq!(json["seq"], 3);

    let closed = WaitEvent {
        pane_id: "p1".into(),
        reason: WaitReason::PaneClosed,
        detail: WaitDetail::PaneClosed { exit_code: Some(1) },
    };
    assert_eq!(wait_event_json(&closed)["reason"], "pane_closed");
    assert_eq!(wait_timeout_summary(Duration::from_secs(5)), "timeout after 5s");
    assert_eq!(wait_timeout_json(Duration::from_secs(5))["reason"], "timeout");
}

// ─── Mock server (WS + reconciliation HTTP) ───

struct MockServer {
    base_url: String,
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl MockServer {
    fn start(attention: Value, run: Option<Value>, ws_events: Vec<Value>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = Arc::clone(&stop);
        let handle = std::thread::spawn(move || {
            while !thread_stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let connection_stop = Arc::clone(&thread_stop);
                        let attention = attention.clone();
                        let run = run.clone();
                        let ws_events = ws_events.clone();
                        std::thread::spawn(move || {
                            handle_connection(
                                stream,
                                &connection_stop,
                                &attention,
                                run.as_ref(),
                                &ws_events,
                            );
                        });
                    }
                    Err(error) if error.kind() == ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });
        Self { base_url: format!("http://{address}"), stop, handle: Some(handle) }
    }

    fn stop(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn header_complete(buffer: &[u8]) -> bool {
    buffer.windows(4).any(|window| window == b"\r\n\r\n")
}

fn handle_connection(
    mut stream: TcpStream,
    stop: &AtomicBool,
    attention: &Value,
    run: Option<&Value>,
    ws_events: &[Value],
) {
    let mut chunk = [0_u8; 4096];
    loop {
        match stream.peek(&mut chunk) {
            Ok(0) => return,
            Ok(_) => {
                if header_complete(&chunk) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            Err(error) if error.kind() == ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(2));
            }
            Err(_) => return,
        }
    }
    let head = String::from_utf8_lossy(&chunk).to_ascii_lowercase();
    if head.contains("upgrade: websocket") {
        let Ok(mut socket) = tungstenite::accept(stream) else { return };
        for event in ws_events {
            let text = json!({"type": "event", "event": event}).to_string();
            if socket.send(Message::text(text)).is_err() {
                return;
            }
        }
        for _ in 0..40 {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        let _ = socket.close(None);
        return;
    }

    let mut request = [0_u8; 4096];
    let _ = stream.read(&mut request);
    let request = String::from_utf8_lossy(&request).to_ascii_lowercase();
    let (status, body) = if request.starts_with("get /api/attention") {
        ("200 OK", attention.to_string())
    } else if request.starts_with("get /api/workflows/runs/") {
        match run {
            Some(run) => ("200 OK", run.to_string()),
            None => (
                "404 Not Found",
                json!({"error": {"code": "run_not_found", "message": "workflow run not found"}})
                    .to_string(),
            ),
        }
    } else {
        (
            "404 Not Found",
            json!({"error": {"code": "not_found", "message": "not found"}}).to_string(),
        )
    };
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
}

fn client(base_url: String) -> HttpClient {
    HttpClient::connect(&crate::config::Config {
        base_url,
        pane_id: None,
        token: Some("test".into()),
    })
    .unwrap()
}

#[test]
fn wait_receives_approval_from_the_websocket_stream() {
    let server = MockServer::start(json!({"panes": []}), None, vec![attention_event("p1")]);
    let http = client(server.base_url.clone());
    let outcome = wait_for_event(&http, &options(&[WaitUntil::Approval], &["p1"]));
    server.stop();
    let WaitOutcome::Event(event) = outcome.unwrap() else { panic!("expected approval") };
    assert_eq!(event.reason, WaitReason::Approval);
    assert_eq!(event.pane_id, "p1");
}

#[test]
fn wait_receives_change_and_worker_signal_events() {
    let server = MockServer::start(
        json!({"panes": []}),
        Some(run_json("run-1", &[])),
        vec![changed_event("p1")],
    );
    let http = client(server.base_url.clone());
    let outcome = wait_for_event(&http, &options(&[WaitUntil::Change], &["p1"]));
    server.stop();
    let WaitOutcome::Event(event) = outcome.unwrap() else { panic!("expected change") };
    assert_eq!(event.reason, WaitReason::Change);

    let server = MockServer::start(
        json!({"panes": []}),
        Some(run_json("run-1", &[])),
        vec![worker_signal_event("p1", "done", "run-1", 3)],
    );
    let http = client(server.base_url.clone());
    let mut opts = options(&[WaitUntil::WorkerDone], &[]);
    opts.run_id = Some("run-1".into());
    let outcome = wait_for_event(&http, &opts);
    server.stop();
    let WaitOutcome::Event(event) = outcome.unwrap() else { panic!("expected worker_done") };
    assert_eq!(event.reason, WaitReason::WorkerDone);
    let WaitDetail::WorkerDone { seq, .. } = event.detail else { panic!("worker detail") };
    assert_eq!(seq, Some(3));
}

#[test]
fn startup_reconcile_catches_attention_before_subscription() {
    let server = MockServer::start(
        json!({"panes": [{"pane_id": "p1", "kind": "approval", "marker": "to proceed?"}]}),
        None,
        vec![],
    );
    let http = client(server.base_url.clone());
    let outcome = wait_for_event(&http, &options(&[WaitUntil::Approval], &["p1"]));
    server.stop();
    let WaitOutcome::Event(event) = outcome.unwrap() else {
        panic!("expected reconciled approval")
    };
    assert_eq!(event.reason, WaitReason::Approval);
    assert_eq!(event.pane_id, "p1");
}

#[test]
fn startup_reconcile_replays_worker_signals_after_the_given_sequence() {
    let run = run_json(
        "run-1",
        &[
            json!({"seq": 1, "from": "manager", "to": "w1", "kind": "done", "text": "old"}),
            json!({"seq": 2, "from": "w1", "to": "manager", "kind": "done", "text": "finished"}),
        ],
    );
    let server = MockServer::start(json!({"panes": []}), Some(run.clone()), vec![]);
    let http = client(server.base_url.clone());
    let mut opts = options(&[WaitUntil::WorkerDone], &[]);
    opts.run_id = Some("run-1".into());
    opts.after_seq = Some(1);
    let outcome = wait_for_event(&http, &opts);
    server.stop();
    let WaitOutcome::Event(event) = outcome.unwrap() else {
        panic!("expected reconciled worker_done")
    };
    let WaitDetail::WorkerDone { kind, text, worker_id, seq, .. } = event.detail else {
        panic!("worker detail");
    };
    assert_eq!(kind, "done");
    assert_eq!(text, "finished");
    assert_eq!(worker_id.as_deref(), Some("w1"));
    assert_eq!(seq, Some(2));
    assert_eq!(event.pane_id, "p1");

    // With --after-seq already at the head, the same run yields a timeout, and
    // an unknown run is reported as run_not_found.
    let server = MockServer::start(json!({"panes": []}), Some(run), vec![]);
    let http = client(server.base_url.clone());
    let mut opts = options(&[WaitUntil::WorkerDone], &[]);
    opts.run_id = Some("run-1".into());
    opts.after_seq = Some(2);
    opts.timeout = Duration::from_millis(250);
    let outcome = wait_for_event(&http, &opts);
    server.stop();
    assert!(matches!(outcome.unwrap(), WaitOutcome::Timeout { .. }));

    let server = MockServer::start(json!({"panes": []}), None, vec![]);
    let http = client(server.base_url.clone());
    let mut opts = options(&[WaitUntil::WorkerDone], &[]);
    opts.run_id = Some("missing".into());
    let error = wait_for_event(&http, &opts).unwrap_err();
    server.stop();
    assert_eq!(error.code, "run_not_found");
}

#[test]
fn reconnect_reconciles_worker_signals_since_the_baseline() {
    let run = run_json(
        "run-1",
        &[
            json!({"seq": 2, "from": "w1", "to": "manager", "kind": "blocked", "text": "need input"}),
        ],
    );
    let server = MockServer::start(json!({"panes": []}), Some(run), vec![]);
    let http = client(server.base_url.clone());
    let mut opts = options(&[WaitUntil::WorkerDone], &[]);
    opts.run_id = Some("run-1".into());
    let mut machine = WaitMachine::new(&opts, Instant::now());
    let mut baseline = Some(1_u64);
    let event = handle_stream_msg(
        &http,
        &opts,
        &mut machine,
        &mut baseline,
        StreamMsg::Connected { initial: false },
    )
    .unwrap()
    .unwrap();
    server.stop();
    assert_eq!(event.reason, WaitReason::WorkerDone);
    let WaitDetail::WorkerDone { kind, seq, .. } = event.detail else { panic!("worker detail") };
    assert_eq!(kind, "blocked");
    assert_eq!(seq, Some(2));
    assert_eq!(baseline, Some(2));
}

#[test]
fn idle_and_timeout_fire_from_the_local_timer() {
    let server = MockServer::start(json!({"panes": []}), None, vec![]);
    let http = client(server.base_url.clone());
    let mut opts = options(&[WaitUntil::Idle], &["p1"]);
    opts.idle_for = Duration::from_millis(150);
    opts.timeout = Duration::from_secs(3);
    let started = Instant::now();
    let outcome = wait_for_event(&http, &opts);
    server.stop();
    let WaitOutcome::Event(event) = outcome.unwrap() else { panic!("expected idle") };
    assert_eq!(event.reason, WaitReason::Idle);
    assert!(started.elapsed() >= Duration::from_millis(120));

    let server = MockServer::start(json!({"panes": []}), None, vec![]);
    let http = client(server.base_url.clone());
    let mut opts = options(&[WaitUntil::Approval], &["p1"]);
    opts.timeout = Duration::from_millis(250);
    let outcome = wait_for_event(&http, &opts);
    server.stop();
    let WaitOutcome::Timeout { waited } = outcome.unwrap() else { panic!("expected timeout") };
    assert!(waited >= Duration::from_millis(200));
}
