//! `dinotty wait`: poll pane screens until a condition matches.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::api::HttpClient;
use crate::args::WaitUntil;
use crate::commands::{screen, screen_output};
use crate::error::CliError;

/// Why `dinotty wait` stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitReason {
    Approval,
    Change,
    Idle,
    Timeout,
}

impl WaitReason {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Approval => "approval",
            Self::Change => "change",
            Self::Idle => "idle",
            Self::Timeout => "timeout",
        }
    }
}

/// A pane event observed by `dinotty wait`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaitEvent {
    pub pane_id: String,
    pub reason: WaitReason,
    pub content: String,
}

/// The terminal state of `dinotty wait`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WaitOutcome {
    Event(WaitEvent),
    Timeout { waited: Duration },
}

const APPROVAL_MARKERS: &[&str] =
    &["to proceed?", "do you want to", "would you like to", "allow this"];

/// Only the bottom of the screen is considered, so an approval prompt that has
/// scrolled into history does not wake the supervisor again.
const APPROVAL_TAIL_LINES: usize = 20;

/// Heuristic approval-prompt detection over the last [`APPROVAL_TAIL_LINES`]
/// lines of a pane's screen.
#[must_use]
pub fn looks_like_approval(content: &str) -> bool {
    let start = content.lines().count().saturating_sub(APPROVAL_TAIL_LINES);
    let tail = content.lines().skip(start).collect::<Vec<_>>().join("\n");
    let lower = tail.to_ascii_lowercase();
    APPROVAL_MARKERS.iter().any(|marker| lower.contains(marker))
}

/// Tracks per-pane screen snapshots and reports the first condition that
/// matches. Kept separate from the polling loop so it can be unit-tested
/// without an HTTP server.
#[derive(Clone, Debug)]
pub struct WaitTracker {
    until: Vec<WaitUntil>,
    idle_for: Duration,
    last: HashMap<String, String>,
    unchanged_since: HashMap<String, Instant>,
}

impl WaitTracker {
    #[must_use]
    pub fn new(until: Vec<WaitUntil>, idle_for: Duration) -> Self {
        Self { until, idle_for, last: HashMap::new(), unchanged_since: HashMap::new() }
    }

    /// Feed one screen sample; returns an event when a condition is met.
    ///
    /// Approval matches immediately. Change needs a previous sample to
    /// compare against. Idle requires the content to stay identical for
    /// `idle_for`.
    pub fn observe(&mut self, pane_id: &str, content: &str, now: Instant) -> Option<WaitEvent> {
        let previous = self.last.get(pane_id);
        let changed = previous.is_none_or(|previous| previous != content);
        if changed {
            self.unchanged_since.insert(pane_id.to_string(), now);
        }

        let reason = if self.until.contains(&WaitUntil::Approval) && looks_like_approval(content) {
            Some(WaitReason::Approval)
        } else if self.until.contains(&WaitUntil::Change)
            && previous.is_some_and(|previous| previous != content)
        {
            Some(WaitReason::Change)
        } else if self.until.contains(&WaitUntil::Idle)
            && self
                .unchanged_since
                .get(pane_id)
                .is_some_and(|since| now.saturating_duration_since(*since) >= self.idle_for)
        {
            Some(WaitReason::Idle)
        } else {
            None
        };

        self.last.insert(pane_id.to_string(), content.to_string());
        reason.map(|reason| WaitEvent {
            pane_id: pane_id.to_string(),
            reason,
            content: content.to_string(),
        })
    }
}

/// Poll `GET /api/sessions/:pane/screen` until a condition matches or the
/// timeout elapses. A zero timeout means "wait forever".
///
/// # Errors
/// Returns API/connection errors from the screen endpoint, annotated with the
/// pane being polled.
pub fn wait_for_event(
    http: &HttpClient,
    pane_ids: &[String],
    until: &[WaitUntil],
    timeout: Duration,
    interval: Duration,
    idle_for: Duration,
) -> Result<WaitOutcome, CliError> {
    let start = Instant::now();
    let mut tracker = WaitTracker::new(until.to_vec(), idle_for);

    loop {
        for pane_id in pane_ids {
            let response =
                screen(http, pane_id, false).map_err(|error| annotate_pane(error, pane_id))?;
            let content = screen_output(&response);
            if let Some(event) = tracker.observe(pane_id, &content, Instant::now()) {
                return Ok(WaitOutcome::Event(event));
            }
        }

        let elapsed = start.elapsed();
        if !timeout.is_zero() && elapsed >= timeout {
            return Ok(WaitOutcome::Timeout { waited: elapsed });
        }
        let sleep_for = if timeout.is_zero() {
            interval
        } else {
            interval.min(timeout.saturating_sub(elapsed))
        };
        if !sleep_for.is_zero() {
            std::thread::sleep(sleep_for);
        }
    }
}

fn annotate_pane(mut error: CliError, pane_id: &str) -> CliError {
    let context = format!("while waiting on pane {pane_id}");
    error.hint = Some(match error.hint {
        Some(hint) => format!("{hint}\n{context}"),
        None => context,
    });
    error
}

#[must_use]
pub fn wait_event_summary(event: &WaitEvent) -> String {
    format!("{} pane {}", event.reason.as_str(), event.pane_id)
}

#[must_use]
pub fn wait_timeout_summary(waited: Duration) -> String {
    format!("timeout after {}s", waited.as_secs())
}

#[must_use]
pub fn wait_event_json(event: &WaitEvent) -> Value {
    serde_json::json!({
        "reason": event.reason.as_str(),
        "pane_id": event.pane_id,
        "content": event.content,
    })
}

#[must_use]
pub fn wait_timeout_json(waited: Duration) -> Value {
    serde_json::json!({
        "reason": WaitReason::Timeout.as_str(),
        "waited_seconds": waited.as_secs(),
    })
}

#[cfg(test)]
#[path = "wait_tests.rs"]
mod tests;
