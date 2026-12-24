//! Worker signals: OSC reserved-prefix parsing, `POST /api/signal`, and the
//! workflow state/sequence linkage.
//!
//! A worker signals completion (or blocked/failed/question/working) either by
//! emitting an OSC notification with the reserved `dinotty:worker` title (or
//! the `dinotty:worker:` prefix in an OSC 9 body) or by calling
//! `dinotty signal`, which posts to `/api/signal`. Both paths converge on
//! [`dispatch_worker_signal`], which:
//!
//! 1. resolves the sending pane to a workflow worker (if any),
//! 2. updates `worker.state` and appends a `run.sequence` event (idempotent),
//! 3. saves and broadcasts `workflow.updated`,
//! 4. sends a gated UI notification for non-`working` signals, and
//! 5. publishes [`BusEvent::WorkerSignal`] after the save.

use std::sync::Arc;

use axum::{
    extract::State,
    response::IntoResponse,
    Json,
};
use serde::Deserialize;
use serde_json::json;

use crate::error::AppError;
use crate::events::BusEvent;
use crate::notification::now_ms;
use crate::session::SessionManager;

use super::handlers::{broadcast_run_updated, now, workflow_lock};
use super::store::WorkflowStore;
use super::types::SequenceEvent;

/// OSC 777 title that reserves the notification payload for worker signals.
pub const SIGNAL_OSC_TITLE: &str = "dinotty:worker";
/// OSC 9 body prefix that reserves the notification payload for worker signals.
pub const SIGNAL_OSC9_PREFIX: &str = "dinotty:worker:";

/// Worker signal kinds understood by the server, CLI, and skill.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignalKind {
    Done,
    Blocked,
    Failed,
    Question,
    Working,
}

impl SignalKind {
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "done" => Some(Self::Done),
            "blocked" => Some(Self::Blocked),
            "failed" => Some(Self::Failed),
            "question" => Some(Self::Question),
            "working" => Some(Self::Working),
            _ => None,
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::Blocked => "blocked",
            Self::Failed => "failed",
            Self::Question => "question",
            Self::Working => "working",
        }
    }

    /// `WorkerRef.state` value this signal maps to.
    #[must_use]
    pub const fn worker_state(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::Blocked | Self::Question => "blocked",
            Self::Failed => "failed",
            Self::Working => "working",
        }
    }

    /// `notification_type` used for the optional UI notification.
    #[must_use]
    pub const fn notification_type(self) -> &'static str {
        match self {
            Self::Done => "success",
            Self::Failed => "error",
            Self::Blocked | Self::Question => "warning",
            Self::Working => "info",
        }
    }
}

/// Result of checking whether an OSC notification is a reserved worker signal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReservedSignal<'a> {
    /// Ordinary OSC notification; handle it as before.
    NotReserved,
    /// Reserved payload with a valid kind and optional text.
    Valid { kind: SignalKind, text: &'a str },
    /// Reserved payload whose kind is invalid (ignored, never shown as a
    /// normal notification).
    Invalid,
}

/// Parse `title`/`body` from an OSC 9/777 notification action.
///
/// - OSC 777: `title == "dinotty:worker"`, body `<kind>[: <text>]`.
/// - OSC 9: `title == None`, body starts with `dinotty:worker:` followed by
///   `<kind>[: <text>]`.
#[must_use]
pub fn parse_osc_signal<'a>(title: Option<&str>, body: &'a str) -> ReservedSignal<'a> {
    let payload = if title == Some(SIGNAL_OSC_TITLE) {
        body
    } else if title.is_none() {
        match body.strip_prefix(SIGNAL_OSC9_PREFIX) {
            Some(rest) => rest,
            None => return ReservedSignal::NotReserved,
        }
    } else {
        return ReservedSignal::NotReserved;
    };

    let payload = payload.trim();
    let (kind_raw, text) = match payload.split_once(':') {
        Some((kind, text)) => (kind, text.trim()),
        None => (payload, ""),
    };
    match SignalKind::parse(kind_raw) {
        Some(kind) => ReservedSignal::Valid { kind, text },
        None => ReservedSignal::Invalid,
    }
}

/// Outcome of recording a signal and publishing its event.
#[derive(Clone, Debug)]
pub struct WorkerSignalRecord {
    pub pane_id: String,
    pub kind: SignalKind,
    pub text: String,
    pub run_id: Option<String>,
    pub worker_id: Option<String>,
    pub seq: Option<u64>,
    pub changed: bool,
    pub occurred_at: u64,
}

/// Record a worker signal, update the matching workflow worker when one exists,
/// notify the UI when notifications are enabled, and publish the event.
///
/// The caller must run this off the PTY/SSH reader threads (the OSC dispatch
/// spawns a task; the HTTP handler already runs on the async runtime).
#[allow(
    clippy::too_many_lines,
    reason = "records the workflow state, optional UI notification, and bus event in one ordered flow"
)]
pub async fn dispatch_worker_signal(
    manager: &Arc<SessionManager>,
    pane_id: &str,
    kind: SignalKind,
    text: String,
) -> WorkerSignalRecord {
    let store = WorkflowStore::new();
    let mut record = WorkerSignalRecord {
        pane_id: pane_id.to_string(),
        kind,
        text: text.clone(),
        run_id: None,
        worker_id: None,
        seq: None,
        changed: false,
        occurred_at: 0,
    };

    {
        let _guard = workflow_lock().lock().await;
        let mut runs = store.list();
        let matching: Vec<usize> = runs
            .iter()
            .enumerate()
            .filter(|(_, run)| run.workers.iter().any(|worker| worker.pane_id == pane_id))
            .map(|(index, _)| index)
            .collect();
        if !matching.is_empty() {
            let active: Vec<usize> = matching
                .iter()
                .copied()
                .filter(|&index| matches!(runs[index].status.as_str(), "discussing" | "running"))
                .collect();
            let candidates = if active.is_empty() { matching } else { active };
            if candidates.len() > 1 {
                tracing::warn!(
                    pane = %pane_id,
                    candidates = candidates.len(),
                    "worker signal matches multiple workflow runs; using the most recently updated"
                );
            }
            let selected = candidates
                .iter()
                .copied()
                .max_by(|&left, &right| runs[left].updated_at.cmp(&runs[right].updated_at))
                .unwrap_or(0);
            let run = &mut runs[selected];
            if let Some(worker) = run.workers.iter_mut().find(|worker| worker.pane_id == pane_id) {
                record.run_id = Some(run.run_id.clone());
                record.worker_id = Some(worker.id.clone());
                let next_state = kind.worker_state();
                if worker.state != next_state {
                    worker.state = next_state.to_string();
                    let seq = run.sequence.iter().map(|event| event.seq).max().unwrap_or(0) + 1;
                    let timestamp = now();
                    run.sequence.push(SequenceEvent {
                        seq,
                        from: worker.id.clone(),
                        to: "manager".into(),
                        kind: kind.as_str().into(),
                        text: text.clone(),
                        at: timestamp.clone(),
                    });
                    run.updated_at = timestamp;
                    match store.save(run) {
                        Ok(()) => {
                            record.seq = Some(seq);
                            record.changed = true;
                            broadcast_run_updated(manager, &run.run_id);
                        }
                        Err(error) => {
                            tracing::error!(
                                %error,
                                run_id = %run.run_id,
                                pane = %pane_id,
                                "failed to save worker signal; publishing without a sequence number"
                            );
                        }
                    }
                }
            }
        }
    }

    let occurred_at = now_ms();
    record.occurred_at = occurred_at;

    // UI notification is gated by notification settings inside send_notify;
    // the WorkerSignal event above is independent of those settings. `working`
    // signals stay off the UI to avoid noise.
    if kind != SignalKind::Working {
        if let Some(notifier) = manager.notifier() {
            let title = record
                .worker_id
                .as_ref()
                .map_or_else(|| "worker signal".to_string(), |id| format!("worker {id}"));
            let body = if record.text.is_empty() {
                kind.as_str().to_string()
            } else {
                record.text.clone()
            };
            notifier.send_notify(pane_id, Some(&title), &body, kind.notification_type());
        }
    }

    manager.event_bus.publish(BusEvent::WorkerSignal {
        pane_id: pane_id.to_string(),
        kind: kind.as_str().to_string(),
        text: record.text.clone(),
        run_id: record.run_id.clone(),
        worker_id: record.worker_id.clone(),
        seq: record.seq,
        occurred_at,
    });
    record
}

#[derive(Deserialize)]
pub struct SignalRequest {
    pub kind: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub pane_id: Option<String>,
}

/// `POST /api/signal` — HTTP fallback for workers without a writable tty.
pub async fn post_signal(
    State(manager): State<Arc<SessionManager>>,
    Json(req): Json<SignalRequest>,
) -> impl IntoResponse {
    let Some(kind) = SignalKind::parse(&req.kind) else {
        return AppError::bad_request(
            "invalid_signal_kind",
            format!(
                "unknown signal kind {:?}; use done, blocked, failed, question, or working",
                req.kind
            ),
        )
        .into_response();
    };
    let Some(pane_id) = req.pane_id.filter(|id| !id.trim().is_empty()) else {
        return AppError::bad_request("pane_required", "pane_id is required").into_response();
    };
    if !manager.session_exists(&pane_id) {
        return AppError::not_found("pane_not_found", "pane not found").into_response();
    }
    let record = dispatch_worker_signal(&manager, &pane_id, kind, req.note).await;
    Json(json!({
        "ok": true,
        "changed": record.changed,
        "signal": {
            "pane_id": record.pane_id,
            "kind": kind.as_str(),
            "text": record.text,
            "run_id": record.run_id,
            "worker_id": record.worker_id,
            "seq": record.seq,
            "occurred_at": record.occurred_at,
        }
    }))
    .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_osc_777_reserved_title() {
        assert_eq!(
            parse_osc_signal(Some("dinotty:worker"), "done: fixed the bug"),
            ReservedSignal::Valid { kind: SignalKind::Done, text: "fixed the bug" }
        );
        assert_eq!(
            parse_osc_signal(Some("dinotty:worker"), "question"),
            ReservedSignal::Valid { kind: SignalKind::Question, text: "" }
        );
        assert_eq!(
            parse_osc_signal(Some("dinotty:worker"), "blocked: pick A or B"),
            ReservedSignal::Valid { kind: SignalKind::Blocked, text: "pick A or B" }
        );
    }

    #[test]
    fn parses_osc_9_reserved_prefix() {
        assert_eq!(
            parse_osc_signal(None, "dinotty:worker:failed: tests are red"),
            ReservedSignal::Valid { kind: SignalKind::Failed, text: "tests are red" }
        );
        assert_eq!(parse_osc_signal(None, "Build finished"), ReservedSignal::NotReserved);
    }

    #[test]
    fn ordinary_and_malformed_payloads_are_distinguished() {
        assert_eq!(
            parse_osc_signal(Some("Build"), "done: x"),
            ReservedSignal::NotReserved
        );
        assert_eq!(
            parse_osc_signal(Some("dinotty:worker"), "bogus: x"),
            ReservedSignal::Invalid
        );
        // Body-less reserved title is malformed, not an ordinary notification.
        assert_eq!(parse_osc_signal(Some("dinotty:worker"), ""), ReservedSignal::Invalid);
    }

    use crate::events::BusRecv;
    use crate::session::test_support::stub_session;
    use crate::test_support::EnvGuard;
    use crate::workflow::types::{ManagerRef, WorkerRef, WorkflowRun};

    fn isolated_config() -> (EnvGuard, tempfile::TempDir) {
        let guard = EnvGuard::new(&["DINOTTY_CONFIG_DIR"]);
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("DINOTTY_CONFIG_DIR", dir.path());
        (guard, dir)
    }

    fn run_with_worker(run_id: &str, pane_id: &str) -> WorkflowRun {
        WorkflowRun {
            version: 1,
            run_id: run_id.to_string(),
            status: "running".into(),
            repo: Some("/tmp/repo".into()),
            created_at: "2026-12-24T00:00:00Z".into(),
            updated_at: "2026-12-24T00:00:00Z".into(),
            manager: ManagerRef {
                pane_id: "manager-pane".into(),
                tab_id: "tab-1".into(),
                agent: "claude".into(),
                tab_open: None,
            },
            workers: vec![WorkerRef {
                id: "w1".into(),
                title: "worker one".into(),
                pane_id: pane_id.into(),
                tab_id: "tab-2".into(),
                agent: "claude".into(),
                state: "working".into(),
                brief: None,
                background: false,
                tab_open: None,
            }],
            sequence: Vec::new(),
        }
    }

    #[tokio::test]
    async fn dispatch_updates_worker_sequence_and_publishes_event() {
        let (_guard, _dir) = isolated_config();
        let manager = Arc::new(SessionManager::new());
        manager.insert_session_for_test("pane-w1", stub_session());
        let store = WorkflowStore::new();
        store.save(&run_with_worker("run-1", "pane-w1")).unwrap();
        let mut rx = manager.event_bus.subscribe();

        let record = dispatch_worker_signal(
            &manager,
            "pane-w1",
            SignalKind::Done,
            "fixed the bug".into(),
        )
        .await;
        assert!(record.changed);
        assert_eq!(record.run_id.as_deref(), Some("run-1"));
        assert_eq!(record.worker_id.as_deref(), Some("w1"));
        assert_eq!(record.seq, Some(1));

        let saved = store.load("run-1").unwrap().unwrap();
        assert_eq!(saved.workers[0].state, "done");
        assert_eq!(saved.sequence.len(), 1);
        assert_eq!(saved.sequence[0].from, "w1");
        assert_eq!(saved.sequence[0].to, "manager");
        assert_eq!(saved.sequence[0].kind, "done");
        assert_eq!(saved.sequence[0].text, "fixed the bug");

        match crate::events::recv_event(&mut rx).await {
            BusRecv::Event(BusEvent::WorkerSignal {
                pane_id,
                kind,
                text,
                run_id,
                worker_id,
                seq,
                ..
            }) => {
                assert_eq!(pane_id, "pane-w1");
                assert_eq!(kind, "done");
                assert_eq!(text, "fixed the bug");
                assert_eq!(run_id.as_deref(), Some("run-1"));
                assert_eq!(worker_id.as_deref(), Some("w1"));
                assert_eq!(seq, Some(1));
            }
            other => panic!("expected WorkerSignal, got {other:?}"),
        }

        // Same state again: no duplicate sequence entry, event carries no seq.
        let duplicate =
            dispatch_worker_signal(&manager, "pane-w1", SignalKind::Done, "again".into()).await;
        assert!(!duplicate.changed);
        assert_eq!(duplicate.seq, None);
        let saved = store.load("run-1").unwrap().unwrap();
        assert_eq!(saved.sequence.len(), 1);
        assert!(matches!(
            crate::events::recv_event(&mut rx).await,
            BusRecv::Event(BusEvent::WorkerSignal { seq: None, .. })
        ));

        // blocked/question map to the blocked worker state.
        let question = dispatch_worker_signal(
            &manager,
            "pane-w1",
            SignalKind::Question,
            "choose A or B".into(),
        )
        .await;
        assert!(question.changed);
        assert_eq!(question.seq, Some(2));
        let saved = store.load("run-1").unwrap().unwrap();
        assert_eq!(saved.workers[0].state, "blocked");
        assert_eq!(saved.sequence[1].kind, "question");
    }

    #[tokio::test]
    async fn dispatch_without_a_workflow_worker_still_publishes() {
        let (_guard, _dir) = isolated_config();
        let manager = Arc::new(SessionManager::new());
        manager.insert_session_for_test("pane-solo", stub_session());
        let mut rx = manager.event_bus.subscribe();

        let record =
            dispatch_worker_signal(&manager, "pane-solo", SignalKind::Blocked, "need input".into())
                .await;
        assert_eq!(record.run_id, None);
        assert_eq!(record.worker_id, None);
        assert!(!record.changed);
        match crate::events::recv_event(&mut rx).await {
            BusRecv::Event(BusEvent::WorkerSignal { pane_id, kind, run_id, .. }) => {
                assert_eq!(pane_id, "pane-solo");
                assert_eq!(kind, "blocked");
                assert_eq!(run_id, None);
            }
            other => panic!("expected WorkerSignal, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn post_signal_validates_kind_pane_and_liveness() {
        let manager = Arc::new(SessionManager::new());
        manager.insert_session_for_test("pane-1", stub_session());

        let invalid = post_signal(
            State(Arc::clone(&manager)),
            Json(SignalRequest {
                kind: "bogus".into(),
                note: String::new(),
                pane_id: Some("pane-1".into()),
            }),
        )
        .await
        .into_response();
        assert_eq!(invalid.status(), axum::http::StatusCode::BAD_REQUEST);

        let missing = post_signal(
            State(Arc::clone(&manager)),
            Json(SignalRequest { kind: "done".into(), note: String::new(), pane_id: None }),
        )
        .await
        .into_response();
        assert_eq!(missing.status(), axum::http::StatusCode::BAD_REQUEST);

        let unknown = post_signal(
            State(Arc::clone(&manager)),
            Json(SignalRequest {
                kind: "done".into(),
                note: String::new(),
                pane_id: Some("missing-pane".into()),
            }),
        )
        .await
        .into_response();
        assert_eq!(unknown.status(), axum::http::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn osc_reserved_payload_emits_worker_signal_even_without_notifier() {
        let (_guard, _dir) = isolated_config();
        let manager = Arc::new(SessionManager::new());
        manager.insert_session_for_test("pane-w1", stub_session());
        let mut rx = manager.event_bus.subscribe();
        manager.dispatch_osc_actions(
            "pane-w1",
            vec![crate::vt_screen::OscAction::Notify {
                title: Some(SIGNAL_OSC_TITLE.into()),
                body: "done: finished".into(),
            }],
        );
        let signal = tokio::time::timeout(std::time::Duration::from_secs(2), rx.recv())
            .await
            .expect("signal must be published promptly")
            .unwrap();
        assert!(matches!(
            signal,
            BusEvent::WorkerSignal { pane_id, kind, text, .. }
                if pane_id == "pane-w1" && kind == "done" && text == "finished"
        ));
    }

    #[test]
    fn kinds_map_to_worker_state_and_notification_type() {
        assert_eq!(SignalKind::Done.worker_state(), "done");
        assert_eq!(SignalKind::Blocked.worker_state(), "blocked");
        assert_eq!(SignalKind::Question.worker_state(), "blocked");
        assert_eq!(SignalKind::Failed.worker_state(), "failed");
        assert_eq!(SignalKind::Working.worker_state(), "working");
        assert_eq!(SignalKind::Done.notification_type(), "success");
        assert_eq!(SignalKind::Failed.notification_type(), "error");
        assert_eq!(SignalKind::Question.notification_type(), "warning");
    }
}
