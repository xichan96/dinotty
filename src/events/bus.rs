use serde::Serialize;
use tokio::sync::broadcast;

/// Events published on the global event bus.
/// Clone is required for `broadcast::Sender`.
#[derive(Clone, Serialize, Debug)]
#[serde(tag = "event", content = "data", rename_all = "snake_case")]
pub enum BusEvent {
    CommandFinished {
        pane_id: String,
        command: String,
        exit_code: i32,
        duration_ms: u64,
        stdout: String,
        method: String,
    },
    SessionCreated {
        pane_id: String,
        shell_type: String,
    },
    SessionClosed {
        pane_id: String,
        exit_code: Option<i32>,
    },
    TabCreated {
        tab_id: String,
        pane_id: String,
    },
    TabClosed {
        tab_id: String,
    },
    FileChanged {
        path: String,
        change_type: String,
    },
    Custom {
        plugin_id: String,
        event_name: String,
        data: serde_json::Value,
    },
    AuthLoginFailed {
        ip: String,
        reason: String,
        attempt_count: u32,
        #[serde(skip_serializing_if = "Option::is_none")]
        locked_until: Option<u64>,
    },
    VerificationCode {
        request_id: String,
        code: String,
        occurred_at: u64,
    },
    VerificationCodeConsumed {
        request_id: String,
        ip: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        user_agent: Option<String>,
        occurred_at: u64,
    },
    Notify {
        pane_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        body: String,
        notification_type: String,
        severity: String,
        occurred_at: u64,
    },
    /// A pane's visible screen entered a state that needs attention (approval
    /// prompt or queued-message editor). Emitted on the `Clear → NeedsAttention`
    /// edge only; it re-arms after the screen returns to `Clear`.
    PaneAttention {
        pane_id: String,
        kind: String,
        marker: String,
        occurred_at: u64,
    },
    /// A pane's visible screen content changed (throttled by the attention
    /// sampler; used for `wait --until change|idle`).
    PaneChanged {
        pane_id: String,
        occurred_at: u64,
    },
    /// A worker reported done/blocked/failed/question/working via the reserved
    /// OSC sequence, `POST /api/signal`, or `dinotty signal`. Not gated by
    /// notification settings.
    WorkerSignal {
        pane_id: String,
        kind: String,
        #[serde(default)]
        text: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        run_id: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        worker_id: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        seq: Option<u64>,
        occurred_at: u64,
    },
    ProcessExited {
        plugin_id: String,
        pid: u32,
        exit_code: Option<i32>,
    },
    PluginChanged {
        plugin_id: String,
        change: String,
    },
}

/// Global event bus backed by `tokio::broadcast` channel.
/// Subscribers receive all events; they should filter by variant as needed.
#[derive(Clone)]
pub struct EventBus {
    sender: broadcast::Sender<BusEvent>,
}

impl EventBus {
    #[must_use]
    pub fn new() -> Self {
        let (sender, _) = broadcast::channel(1024);
        Self { sender }
    }

    /// Subscribe to all events. Returns a receiver that will get all future events.
    #[must_use]
    pub fn subscribe(&self) -> broadcast::Receiver<BusEvent> {
        self.sender.subscribe()
    }

    /// Publish an event to all subscribers. Silently drops if no receivers.
    pub fn publish(&self, event: BusEvent) {
        if self.sender.send(event).is_err() {
            // No receiver left: the event went nowhere. Surfaced as a metric
            // so a monitor or webhook that died is visible.
            crate::metrics::record_event_bus_dropped();
        }
    }
}

impl Default for EventBus {
    fn default() -> Self {
        Self::new()
    }
}

/// Result of reading the next event from a bus receiver.
///
/// `Lagged` is a normal, recoverable condition: the receiver missed `skipped`
/// events because it fell behind. Callers must keep reading instead of
/// treating it as a closed channel.
#[derive(Debug)]
pub enum BusRecv {
    Event(BusEvent),
    Lagged(u64),
    Closed,
}

/// Receive the next bus event without letting a slow consumer tear down the
/// forwarding loop. Logs the lag once and keeps the channel alive.
pub async fn recv_event(rx: &mut broadcast::Receiver<BusEvent>) -> BusRecv {
    match rx.recv().await {
        Ok(event) => BusRecv::Event(event),
        Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => {
            tracing::warn!("event bus subscriber lagged; skipped {skipped} events");
            BusRecv::Lagged(skipped)
        }
        Err(tokio::sync::broadcast::error::RecvError::Closed) => BusRecv::Closed,
    }
}

#[cfg(test)]
#[path = "bus_tests.rs"]
mod tests;
