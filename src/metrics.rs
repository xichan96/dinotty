//! Prometheus-style metrics, exposed at `/metrics` when the `metrics` feature
//! is on (default).
//!
//! The counters are plain atomics updated at the places where the event is
//! already known (request finished, event published, snapshot written), so the
//! scrape handler only aggregates: it reads the atomics and walks the session
//! and sync-client tables for gauges. No background sampler is needed.
//!
//! The endpoint sits behind the normal auth layer: connection and session
//! counts are operational data, not public information.

use std::fmt::Write as _;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use axum::extract::State;
use axum::http::header;
use axum::response::{IntoResponse, Response};
use std::sync::Arc;

use crate::session::{SessionManager, SyncClientRole};

static HTTP_5XX_TOTAL: AtomicU64 = AtomicU64::new(0);
static EVENT_BUS_DROPPED_TOTAL: AtomicU64 = AtomicU64::new(0);
static SNAPSHOT_WRITES_TOTAL: AtomicU64 = AtomicU64::new(0);
static SNAPSHOT_WRITE_MICROS_TOTAL: AtomicU64 = AtomicU64::new(0);
static SNAPSHOT_FAILURES_TOTAL: AtomicU64 = AtomicU64::new(0);

pub fn record_http_5xx() {
    HTTP_5XX_TOTAL.fetch_add(1, Ordering::Relaxed);
}

pub fn record_event_bus_dropped() {
    EVENT_BUS_DROPPED_TOTAL.fetch_add(1, Ordering::Relaxed);
}

pub fn record_snapshot_write(duration: Duration, ok: bool) {
    SNAPSHOT_WRITES_TOTAL.fetch_add(1, Ordering::Relaxed);
    SNAPSHOT_WRITE_MICROS_TOTAL
        .fetch_add(u64::try_from(duration.as_micros()).unwrap_or(u64::MAX), Ordering::Relaxed);
    if !ok {
        SNAPSHOT_FAILURES_TOTAL.fetch_add(1, Ordering::Relaxed);
    }
}

fn snapshot_write_seconds() -> String {
    let micros = SNAPSHOT_WRITE_MICROS_TOTAL.load(Ordering::Relaxed);
    format!("{}.{:06}", micros / 1_000_000, micros % 1_000_000)
}

#[must_use]
pub fn render(manager: &SessionManager) -> String {
    let mut out = String::with_capacity(1024);

    let sessions = manager.session_count();
    let members = manager.sessions_snapshot();
    let ssh = members.iter().filter(|session| session.ssh_params.is_some()).count();
    let terminal_clients: usize = members
        .iter()
        .map(|session| session.clients.lock().map_or(0, |clients| clients.len()))
        .sum();

    let (sync_main, sync_detached) = manager.sync.clients.lock().map_or((0, 0), |clients| {
        let main = clients.iter().filter(|c| c.role == SyncClientRole::Main).count();
        (main, clients.len() - main)
    });

    metric(&mut out, "dinotty_sessions", "Live terminal sessions.", sessions);
    metric(&mut out, "dinotty_sessions_ssh", "Live sessions backed by SSH.", ssh);
    metric(&mut out, "dinotty_ws_connections", "Open websocket clients by role.", terminal_clients);
    metric(&mut out, "dinotty_ws_connections_sync_main", "Sync sockets in main role.", sync_main);
    metric(
        &mut out,
        "dinotty_ws_connections_sync_detached",
        "Sync sockets in detached role.",
        sync_detached,
    );
    counter(
        &mut out,
        "dinotty_http_5xx_total",
        "HTTP responses with a 5xx status.",
        HTTP_5XX_TOTAL.load(Ordering::Relaxed),
    );
    counter(
        &mut out,
        "dinotty_event_bus_dropped_total",
        "Bus events published with no subscriber left to receive them.",
        EVENT_BUS_DROPPED_TOTAL.load(Ordering::Relaxed),
    );
    counter(
        &mut out,
        "dinotty_snapshot_writes_total",
        "Session snapshot writes.",
        SNAPSHOT_WRITES_TOTAL.load(Ordering::Relaxed),
    );
    counter(
        &mut out,
        "dinotty_snapshot_failures_total",
        "Session snapshot writes that failed.",
        SNAPSHOT_FAILURES_TOTAL.load(Ordering::Relaxed),
    );
    let _ = writeln!(
        out,
        "# HELP dinotty_snapshot_write_seconds_total Time spent writing session snapshots."
    );
    let _ = writeln!(out, "# TYPE dinotty_snapshot_write_seconds_total counter");
    let _ = writeln!(out, "dinotty_snapshot_write_seconds_total {}", snapshot_write_seconds());

    out
}

fn metric(out: &mut String, name: &str, help: &str, value: usize) {
    let _ = writeln!(out, "# HELP {name} {help}");
    let _ = writeln!(out, "# TYPE {name} gauge");
    let _ = writeln!(out, "{name} {value}");
}

fn counter(out: &mut String, name: &str, help: &str, value: u64) {
    let _ = writeln!(out, "# HELP {name} {help}");
    let _ = writeln!(out, "# TYPE {name} counter");
    let _ = writeln!(out, "{name} {value}");
}

pub(crate) async fn metrics_endpoint(State(manager): State<Arc<SessionManager>>) -> Response {
    ([(header::CONTENT_TYPE, "text/plain; version=0.0.4; charset=utf-8")], render(&manager))
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    fn manager() -> SessionManager {
        SessionManager::new()
    }

    #[test]
    fn renders_the_gauges_and_counters_with_prometheus_types() {
        let text = render(&manager());
        assert!(text.contains("# TYPE dinotty_sessions gauge"));
        assert!(text.contains("dinotty_sessions 0"));
        assert!(text.contains("# TYPE dinotty_http_5xx_total counter"));
        assert!(text.contains("dinotty_snapshot_write_seconds_total"));
    }

    #[test]
    fn counters_move_when_recorded() {
        let before = HTTP_5XX_TOTAL.load(Ordering::Relaxed);
        record_http_5xx();
        assert_eq!(HTTP_5XX_TOTAL.load(Ordering::Relaxed), before + 1);

        let before = EVENT_BUS_DROPPED_TOTAL.load(Ordering::Relaxed);
        record_event_bus_dropped();
        assert_eq!(EVENT_BUS_DROPPED_TOTAL.load(Ordering::Relaxed), before + 1);

        let before = SNAPSHOT_WRITES_TOTAL.load(Ordering::Relaxed);
        record_snapshot_write(Duration::from_micros(250), true);
        record_snapshot_write(Duration::from_micros(250), false);
        assert_eq!(SNAPSHOT_WRITES_TOTAL.load(Ordering::Relaxed), before + 2);
        assert_ne!(snapshot_write_seconds(), "0.000000");
    }
}
