//! Throttled screen sampling that turns pane output into attention events.
//!
//! The PTY and SSH readers call [`SessionManager::observe_pane_screen`] after
//! feeding output into the virtual screen (with no screen lock held). Sampling
//! is limited to one snapshot per [`SAMPLE_INTERVAL`] per pane, with a single
//! trailing sample scheduled when output arrives inside the interval. Each
//! sample feeds one plain snapshot into:
//!
//! - [`classify_snapshot`] for the `Clear → NeedsAttention` edge (`PaneAttention`)
//! - a snapshot comparison for `PaneChanged`
//!
//! The screen lock is taken only to copy the snapshot; state updates and event
//! publishing happen afterwards, so the lock order stays
//! screen → release → attention map → release → event bus.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::events::BusEvent;
use crate::notification::now_ms;
use crate::session::screen_classify::{classify_snapshot, ScreenState};

use super::SessionManager;

/// Minimum distance between two screen samples for one pane.
pub const SAMPLE_INTERVAL: Duration = Duration::from_millis(250);

/// What the reader should do after a chunk of output was fed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SampleDecision {
    /// Enough time passed: take a snapshot now.
    SampleNow,
    /// Inside the interval: schedule the single trailing sample.
    ScheduleTrailing,
    /// Inside the interval and a trailing sample is already pending.
    Ignore,
}

/// Decide whether output arriving at `now` should trigger an immediate sample,
/// schedule the trailing sample, or be ignored. Kept pure so it can be tested
/// without clocks or sessions.
pub(crate) fn decide_sample(
    now: Instant,
    last_sample: Option<Instant>,
    pending_trailing: bool,
    interval: Duration,
) -> SampleDecision {
    match last_sample {
        None => SampleDecision::SampleNow,
        Some(last) if now.saturating_duration_since(last) >= interval => SampleDecision::SampleNow,
        Some(_) if !pending_trailing => SampleDecision::ScheduleTrailing,
        Some(_) => SampleDecision::Ignore,
    }
}

struct PaneWatch {
    last_sample: Option<Instant>,
    pending_trailing: bool,
    last_state: ScreenState,
    last_snapshot: Option<String>,
}

impl PaneWatch {
    fn new() -> Self {
        Self {
            last_sample: None,
            pending_trailing: false,
            last_state: ScreenState::Clear,
            last_snapshot: None,
        }
    }
}

/// One pane currently waiting on attention, as returned by
/// `GET /api/attention`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AttentionPaneSnapshot {
    pub pane_id: String,
    pub kind: &'static str,
    pub marker: &'static str,
}

/// Per-pane sampling state shared by the PTY and SSH readers.
#[derive(Default)]
pub(crate) struct AttentionWatch {
    panes: Mutex<HashMap<String, PaneWatch>>,
}

impl AttentionWatch {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, PaneWatch>> {
        self.panes.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(crate) fn claim_from_output(&self, pane_id: &str, now: Instant) -> SampleDecision {
        let mut panes = self.lock();
        let entry = panes.entry(pane_id.to_string()).or_insert_with(PaneWatch::new);
        let decision =
            decide_sample(now, entry.last_sample, entry.pending_trailing, SAMPLE_INTERVAL);
        match decision {
            SampleDecision::SampleNow => {
                entry.last_sample = Some(now);
                entry.pending_trailing = false;
            }
            SampleDecision::ScheduleTrailing => entry.pending_trailing = true,
            SampleDecision::Ignore => {}
        }
        decision
    }

    /// How long a trailing sample still has to wait, or `None` when no trailing
    /// sample is pending for this pane (or the pane was forgotten).
    pub(crate) fn trailing_wait(&self, pane_id: &str, now: Instant) -> Option<Duration> {
        let panes = self.lock();
        let entry = panes.get(pane_id)?;
        if !entry.pending_trailing {
            return None;
        }
        let due = entry
            .last_sample
            .map_or(now, |last| last + SAMPLE_INTERVAL);
        Some(due.saturating_duration_since(now))
    }

    /// Claim the pending trailing sample. Returns `false` when the trailing
    /// flag was already cleared by a reader-triggered sample (which covered the
    /// output) or the pane was forgotten.
    pub(crate) fn complete_trailing(&self, pane_id: &str, now: Instant) -> bool {
        let mut panes = self.lock();
        let Some(entry) = panes.get_mut(pane_id) else {
            return false;
        };
        if !entry.pending_trailing {
            return false;
        }
        entry.pending_trailing = false;
        entry.last_sample = Some(now);
        true
    }

    /// Update state/snapshot and return the events to publish, ordered
    /// `PaneAttention` before `PaneChanged`.
    pub(crate) fn record(
        &self,
        pane_id: &str,
        snapshot: String,
        state: ScreenState,
        occurred_at: u64,
    ) -> Vec<BusEvent> {
        let mut panes = self.lock();
        let entry = panes.entry(pane_id.to_string()).or_insert_with(PaneWatch::new);
        let previous_state = entry.last_state;
        let previous_snapshot = entry.last_snapshot.replace(snapshot);
        entry.last_state = state;

        let mut events = Vec::new();
        if let ScreenState::NeedsAttention { kind, marker } = state {
            if state != previous_state {
                events.push(BusEvent::PaneAttention {
                    pane_id: pane_id.to_string(),
                    kind: kind.as_str().to_string(),
                    marker: marker.to_string(),
                    occurred_at,
                });
            }
        }
        let changed = previous_snapshot.is_some_and(|previous| {
            entry.last_snapshot.as_deref() != Some(previous.as_str())
        });
        if changed {
            events.push(BusEvent::PaneChanged {
                pane_id: pane_id.to_string(),
                occurred_at,
            });
        }
        events
    }

    pub(crate) fn forget(&self, pane_id: &str) {
        self.lock().remove(pane_id);
    }

    pub(crate) fn snapshot(
        &self,
        session_exists: impl Fn(&str) -> bool,
    ) -> Vec<AttentionPaneSnapshot> {
        let panes = self.lock();
        let mut result: Vec<AttentionPaneSnapshot> = panes
            .iter()
            .filter_map(|(pane_id, entry)| match entry.last_state {
                ScreenState::NeedsAttention { kind, marker }
                    if session_exists(pane_id.as_str()) =>
                {
                    Some(AttentionPaneSnapshot {
                        pane_id: pane_id.clone(),
                        kind: kind.as_str(),
                        marker,
                    })
                }
                _ => None,
            })
            .collect();
        result.sort_by(|left, right| left.pane_id.cmp(&right.pane_id));
        result
    }
}

impl SessionManager {
    /// Record that fresh output reached `pane_id`'s screen. Called by the PTY
    /// and SSH readers after releasing the screen lock.
    pub(crate) fn observe_pane_screen(self: &Arc<Self>, pane_id: &str) {
        let decision = self.attention.claim_from_output(pane_id, Instant::now());
        match decision {
            SampleDecision::SampleNow => self.sample_pane_attention(pane_id),
            SampleDecision::ScheduleTrailing => {
                let manager = Arc::clone(self);
                let pane = pane_id.to_string();
                tokio::spawn(async move {
                    while let Some(wait) =
                        manager.attention.trailing_wait(&pane, Instant::now())
                    {
                        if !wait.is_zero() {
                            tokio::time::sleep(wait).await;
                        }
                        let now = Instant::now();
                        if manager
                            .attention
                            .trailing_wait(&pane, now)
                            .is_some_and(|wait| wait.is_zero())
                        {
                            if manager.attention.complete_trailing(&pane, now) {
                                manager.sample_pane_attention(&pane);
                            }
                            break;
                        }
                    }
                });
            }
            SampleDecision::Ignore => {}
        }
    }

    /// Take one snapshot, classify it, update the watch state, and publish the
    /// resulting events. The screen lock is released before the state update.
    pub(crate) fn sample_pane_attention(&self, pane_id: &str) {
        let Some(session) = self.session(pane_id) else {
            self.attention.forget(pane_id);
            return;
        };
        let snapshot = {
            let screen = session.screen.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            screen.snapshot_plain()
        };
        let state = classify_snapshot(&snapshot);
        let occurred_at = now_ms();
        for event in self.attention.record(pane_id, snapshot, state, occurred_at) {
            self.event_bus.publish(event);
        }
    }

    pub(crate) fn forget_pane_watch(&self, pane_id: &str) {
        self.attention.forget(pane_id);
    }

    /// Panes whose last classification is `NeedsAttention` and that still have
    /// a live session. Used by `GET /api/attention` for waiter reconciliation.
    #[must_use]
    pub fn attention_snapshot(&self) -> Vec<AttentionPaneSnapshot> {
        self.attention.snapshot(|pane_id| self.session_exists(pane_id))
    }

    #[cfg(test)]
    pub(crate) fn attention_pending_trailing(&self, pane_id: &str) -> bool {
        self.attention
            .lock()
            .get(pane_id)
            .is_some_and(|entry| entry.pending_trailing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::BusEvent;
    use crate::session::screen_classify::AttentionKind;
    use crate::session::test_support::stub_session;

    fn manager_with_pane(pane_id: &str, screen_text: &str) -> Arc<SessionManager> {
        let manager = Arc::new(SessionManager::new());
        let session = stub_session();
        session.screen.lock().unwrap().feed(screen_text.as_bytes());
        manager.insert_session_for_test(pane_id, session);
        manager
    }

    #[test]
    fn decide_sample_respects_the_interval_and_trailing_flag() {
        let base = Instant::now();
        let interval = Duration::from_millis(250);
        assert_eq!(
            decide_sample(base, None, false, interval),
            SampleDecision::SampleNow
        );
        let last = base;
        assert_eq!(
            decide_sample(base + Duration::from_millis(100), Some(last), false, interval),
            SampleDecision::ScheduleTrailing
        );
        assert_eq!(
            decide_sample(base + Duration::from_millis(100), Some(last), true, interval),
            SampleDecision::Ignore
        );
        assert_eq!(
            decide_sample(base + Duration::from_millis(250), Some(last), true, interval),
            SampleDecision::SampleNow
        );
    }

    #[test]
    fn attention_is_edge_triggered_and_rearms_after_clear() {
        let manager = Arc::new(SessionManager::new());
        let session = stub_session();
        manager.insert_session_for_test("p1", Arc::clone(&session));
        let mut rx = manager.event_bus.subscribe();

        session.screen.lock().unwrap().feed(b"output\r\nDo you want to proceed?");
        manager.sample_pane_attention("p1");
        let events: Vec<BusEvent> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
        assert_eq!(events.len(), 1, "first sample yields attention only: {events:?}");
        assert!(matches!(
            &events[0],
            BusEvent::PaneAttention { pane_id, kind, marker, .. }
                if pane_id == "p1" && kind == "approval" && marker == "to proceed?"
        ));

        // Same screen again: no new attention, no change.
        manager.sample_pane_attention("p1");
        assert!(rx.try_recv().is_err());

        // Screen clears, then the same prompt returns: attention fires again.
        session.screen.lock().unwrap().feed(b"\r\n\x1b[2J\x1b[H");
        manager.sample_pane_attention("p1");
        let clear_events: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
        assert!(matches!(
            clear_events.as_slice(),
            [BusEvent::PaneChanged { .. }]
        ));
        session.screen.lock().unwrap().feed(b"Do you want to proceed?");
        manager.sample_pane_attention("p1");
        let events: Vec<BusEvent> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
        assert!(matches!(
            events.as_slice(),
            [BusEvent::PaneAttention { .. }, BusEvent::PaneChanged { .. }]
        ));
        assert!(matches!(
            &events[0],
            BusEvent::PaneAttention { kind, .. } if kind == AttentionKind::Approval.as_str()
        ));
    }

    #[test]
    fn snapshot_lists_only_live_attention_panes() {
        let manager = manager_with_pane("p1", "Press up to edit queued messages");
        manager.insert_session_for_test("p2", stub_session());
        manager.sample_pane_attention("p1");
        manager.sample_pane_attention("p2");
        let snapshot = manager.attention_snapshot();
        assert_eq!(
            snapshot,
            vec![AttentionPaneSnapshot {
                pane_id: "p1".into(),
                kind: "queue",
                marker: "press up to edit queued messages",
            }]
        );
        manager.forget_pane_watch("p1");
        assert_eq!(manager.attention_snapshot(), Vec::new());
    }

    #[test]
    fn missing_session_is_forgotten_during_sampling() {
        let manager = Arc::new(SessionManager::new());
        manager.insert_session_for_test("p1", stub_session());
        manager.sample_pane_attention("missing");
        assert_eq!(manager.attention_snapshot(), Vec::new());
    }

    #[tokio::test]
    async fn observe_throttles_and_runs_the_single_trailing_sample() {
        let manager = manager_with_pane("p1", "first");
        let mut rx = manager.event_bus.subscribe();
        manager.observe_pane_screen("p1");
        // First observe samples immediately.
        let first: Vec<BusEvent> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
        assert!(first.is_empty(), "first sample has no previous snapshot to change from");

        manager.session("p1").unwrap().screen.lock().unwrap().feed(b"\r\nsecond line");
        manager.observe_pane_screen("p1");
        assert!(manager.attention_pending_trailing("p1"), "second observe schedules trailing");
        // A third observe inside the window must not spawn another trailing.
        manager.observe_pane_screen("p1");
        assert!(manager.attention_pending_trailing("p1"));

        let event = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .expect("trailing sample must publish within the interval")
            .expect("bus alive");
        assert!(matches!(event, BusEvent::PaneChanged { pane_id, .. } if pane_id == "p1"));
        assert!(!manager.attention_pending_trailing("p1"));
    }
}