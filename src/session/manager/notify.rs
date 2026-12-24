//! Notification hooks, the event bridge and the unowned-session reaper of
//! [`SessionManager`].

use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tracing::info;

#[cfg(test)]
use super::super::types::SessionStatus;
use super::SessionManager;
use crate::session::Session;

const SESSION_REAP_TICK: Duration = Duration::from_secs(30);
const SESSION_UNOWNED_GRACE: Duration = Duration::from_mins(1);

#[derive(Default)]
struct ReapTickStats {
    total: usize,
    referenced: usize,
    unowned_grace: usize,
}

fn reconcile_unowned_since(
    session_ids: &[String],
    referenced_pane_ids: &HashSet<String>,
    unowned_since: &mut HashMap<String, Instant>,
    now: Instant,
) -> (ReapTickStats, Vec<(String, Instant)>) {
    let current_sessions: HashSet<&str> = session_ids.iter().map(String::as_str).collect();
    unowned_since.retain(|pane_id, _| current_sessions.contains(pane_id.as_str()));

    let mut stats = ReapTickStats { total: session_ids.len(), ..ReapTickStats::default() };
    let mut unowned = Vec::new();
    for pane_id in session_ids {
        if referenced_pane_ids.contains(pane_id) {
            stats.referenced += 1;
            unowned_since.remove(pane_id);
            continue;
        }

        let since = *unowned_since.entry(pane_id.clone()).or_insert(now);
        if now.saturating_duration_since(since) < SESSION_UNOWNED_GRACE {
            stats.unowned_grace += 1;
        }
        unowned.push((pane_id.clone(), since));
    }
    (stats, unowned)
}

#[cfg(test)]
fn session_is_reap_eligible(since: Instant, now: Instant, status: &SessionStatus) -> bool {
    now.saturating_duration_since(since) >= SESSION_UNOWNED_GRACE
        && !matches!(status, SessionStatus::Connected)
}

impl SessionManager {
    /// Notifies the attention ledger that `pane_id` was authoritatively removed, if a notifier
    /// has been registered (via `register_notifier`). No-op otherwise (e.g. in unit tests that
    /// construct a bare `SessionManager`).
    pub(crate) fn pane_closed_notify(&self, pane_id: &str) {
        self.forget_pane_watch(pane_id);
        if let Some(notifier) = self.notifier.get() {
            notifier.pane_closed(pane_id);
        }
    }

    #[must_use]
    pub fn notify_port(&self) -> u16 {
        self.notify_port.load(Ordering::Relaxed)
    }

    pub fn set_notify_port(&self, port: u16) {
        self.notify_port.store(port, Ordering::Relaxed);
    }

    /// Registers the notifier once, so `kill_and_remove` and natural PTY/SSH exit paths can
    /// notify the attention ledger directly via `pane_closed_notify` without threading a
    /// notifier handle through every call site. Safe to call before `start_cleanup_task` (the
    /// two are independent - a bind failure or startup ordering issue must never suppress the
    /// unowned-session reaper).
    pub fn register_notifier(&self, notifier: Arc<crate::notification::NotificationBroadcast>) {
        let _ = self.notifier.set(notifier);
    }

    /// Current notifier, if one has been registered. Readers use this to hand
    /// detected OSC actions to the notification pipeline.
    #[must_use]
    pub fn notifier(&self) -> Option<Arc<crate::notification::NotificationBroadcast>> {
        self.notifier.get().cloned()
    }

    /// Dispatch OSC 9/777/BEL actions detected by a PTY/SSH reader to the
    /// notification pipeline and the worker-signal path. Shared entry point so
    /// local and SSH panes behave identically. Must be called with no screen
    /// lock held.
    ///
    /// Reserved `dinotty:worker` payloads become [`BusEvent::WorkerSignal`]
    /// even when no notifier is registered or notifications are disabled; only
    /// ordinary notifications depend on the notifier.
    pub fn dispatch_osc_actions(
        self: &Arc<Self>,
        pane_id: &str,
        actions: Vec<crate::vt_screen::OscAction>,
    ) {
        for action in actions {
            match action {
                crate::vt_screen::OscAction::Bell => {
                    if let Some(notifier) = self.notifier() {
                        notifier.send_detected_bell(pane_id);
                    }
                }
                crate::vt_screen::OscAction::Notify { title, body } => {
                    match crate::workflow::parse_osc_signal(title.as_deref(), &body) {
                        crate::workflow::ReservedSignal::Valid { kind, text } => {
                            self.emit_worker_signal(pane_id, kind, text.to_string());
                        }
                        crate::workflow::ReservedSignal::Invalid => {
                            tracing::debug!(
                                pane = %pane_id,
                                body = %body,
                                "ignoring reserved worker signal with an invalid kind"
                            );
                        }
                        crate::workflow::ReservedSignal::NotReserved => {
                            if let Some(notifier) = self.notifier() {
                                notifier.send_notify(pane_id, title.as_deref(), &body, "info");
                            }
                        }
                    }
                }
            }
        }
    }

    /// Spawn the async worker-signal path so the reader thread never locks the
    /// workflow store or performs file IO.
    pub(crate) fn emit_worker_signal(
        self: &Arc<Self>,
        pane_id: &str,
        kind: crate::workflow::SignalKind,
        text: String,
    ) {
        let manager = Arc::clone(self);
        let pane = pane_id.to_string();
        tokio::spawn(async move {
            let _ = crate::workflow::dispatch_worker_signal(&manager, &pane, kind, text).await;
        });
    }

    pub fn start_event_bridge(self: &Arc<Self>) {
        let manager = Arc::clone(self);
        let mut rx = self.event_bus.subscribe();
        tokio::spawn(async move {
            loop {
                let event = match crate::events::recv_event(&mut rx).await {
                    crate::events::BusRecv::Event(event) => event,
                    crate::events::BusRecv::Lagged(_) => continue,
                    crate::events::BusRecv::Closed => break,
                };
                if let Some(sync_msg) = crate::events::map_bus_event_to_sync_event(&event) {
                    manager.broadcast_sync(&sync_msg);
                }
            }
        });
    }

    pub fn start_cleanup_task(self: &Arc<Self>) {
        let manager = Arc::clone(self);
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(SESSION_REAP_TICK);
            loop {
                interval.tick().await;
                let now = Instant::now();
                let (stats, unowned) = manager.scan_unowned_sessions(now);
                let candidates = unowned
                    .into_iter()
                    .filter_map(|(pane_id, session, since)| {
                        (now.saturating_duration_since(since) >= SESSION_UNOWNED_GRACE
                            && !session.is_connected())
                        .then_some((pane_id, session))
                    })
                    .collect::<Vec<_>>();

                let mut reaped = 0;
                for (pane_id, session) in candidates {
                    if manager.try_reap_session(&pane_id, &session, Instant::now()) {
                        reaped += 1;
                    }
                }

                if stats.referenced != stats.total || reaped > 0 {
                    info!(
                        total = stats.total,
                        referenced = stats.referenced,
                        unowned_grace = stats.unowned_grace,
                        reaped,
                        "Session cleanup sweep"
                    );
                }
            }
        });
    }

    fn scan_unowned_sessions(
        &self,
        now: Instant,
    ) -> (ReapTickStats, Vec<(String, Arc<Session>, Instant)>) {
        let _lifecycle = self.lifecycle.lock();
        let referenced_pane_ids = self.referenced_pane_ids_locked();
        let session_ids = self.sessions.ids();
        let (stats, unowned) = reconcile_unowned_since(
            &session_ids,
            &referenced_pane_ids,
            &mut self.unowned_since.lock().unwrap_or_else(std::sync::PoisonError::into_inner),
            now,
        );
        let unowned = unowned
            .into_iter()
            .filter_map(|(pane_id, since)| {
                self.sessions.get(&pane_id).map(|session| (pane_id, session, since))
            })
            .collect();
        (stats, unowned)
    }

    fn try_reap_session(&self, pane_id: &str, session: &Arc<Session>, now: Instant) -> bool {
        let plan = {
            let _lifecycle = self.lifecycle.lock();
            if self.pane_is_referenced_locked(pane_id) {
                self.unowned_since
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .remove(pane_id);
                return false;
            }
            let since = *self
                .unowned_since
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .entry(pane_id.to_string())
                .or_insert(now);
            if now.saturating_duration_since(since) < SESSION_UNOWNED_GRACE
                || session.is_connected()
            {
                return false;
            }

            // Connection publication sets the atomic mirror before waiting for
            // lifecycle revalidation. Therefore this mirror check, terminal-leaf
            // check, identity check, and membership removal form one reap claim.
            self.remove_session_locked(pane_id, Some(session))
        };
        let Some(plan) = plan else {
            return false;
        };
        self.execute_close_plan(
            pane_id,
            crate::session::types::CloseReason::Reaped,
            true,
            None,
            plan,
        )
    }

    #[cfg(test)]
    pub(crate) fn age_unowned_for_test(&self, pane_id: &str, since: Instant) {
        self.unowned_since
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(pane_id.to_string(), since);
    }

    #[cfg(test)]
    pub(crate) fn try_reap_session_for_test(
        &self,
        pane_id: &str,
        session: &Arc<Session>,
        now: Instant,
    ) -> bool {
        self.try_reap_session(pane_id, session, now)
    }
}

#[cfg(test)]
mod reap_tests {
    use super::*;

    #[test]
    fn referenced_session_is_never_reap_eligible() {
        let started = Instant::now();
        let later = started + SESSION_UNOWNED_GRACE + Duration::from_secs(1);
        let session_ids = vec!["pane-1".to_string()];
        let referenced = HashSet::from(["pane-1".to_string()]);
        let mut unowned_since = HashMap::from([("pane-1".to_string(), started)]);

        let (stats, unowned) =
            reconcile_unowned_since(&session_ids, &referenced, &mut unowned_since, later);

        assert_eq!(stats.referenced, 1);
        assert_eq!(unowned, [] as [(String, std::time::Instant); 0]);
        assert!(unowned_since.is_empty());
    }

    #[test]
    fn unowned_session_remains_in_grace_before_sixty_seconds() {
        let started = Instant::now();
        let session_ids = vec!["pane-1".to_string()];
        let mut unowned_since_map = HashMap::new();
        let (stats, unowned) =
            reconcile_unowned_since(&session_ids, &HashSet::new(), &mut unowned_since_map, started);
        let unowned_since_instant = unowned[0].1;
        let session_status = SessionStatus::Detached { since: started };

        assert_eq!(stats.unowned_grace, 1);
        assert!(!session_is_reap_eligible(
            unowned_since_instant,
            started + Duration::from_secs(59),
            &session_status,
        ));
    }

    #[test]
    fn unowned_detached_session_is_eligible_at_sixty_seconds() {
        let started = Instant::now();

        assert!(session_is_reap_eligible(
            started,
            started + SESSION_UNOWNED_GRACE,
            &SessionStatus::Detached { since: started }
        ));
    }

    #[test]
    fn connected_session_is_exempt_after_unowned_grace() {
        let started = Instant::now();
        let after_grace = started + SESSION_UNOWNED_GRACE;

        assert!(!session_is_reap_eligible(started, after_grace, &SessionStatus::Connected));
        assert!(session_is_reap_eligible(
            started,
            after_grace,
            &SessionStatus::Detached { since: after_grace }
        ));
    }
}
