//! Session membership, reservations and the close chokepoint of
//! [`SessionManager`].
//!
//! Membership changes always happen under the lifecycle lock. Per-session
//! locks (`screen`, `status`, `backend`, `exited`) are never taken here while
//! that lock is held.

use std::sync::Arc;

use tracing::{info, warn};

use super::tabs::LayoutChanges;
use super::SessionManager;
use crate::events::BusEvent;
use crate::session::types::CloseReason;
use crate::session::Session;

pub(super) struct ClosePlan {
    session: Arc<Session>,
    closed_tabs: Vec<String>,
    layout_updates: Vec<super::tabs::LayoutUpdate>,
}

enum PaneClosePlan {
    Session(ClosePlan),
    Layout(LayoutChanges),
}

pub(crate) struct SessionReservation {
    manager: Arc<SessionManager>,
    pane_id: String,
    active: bool,
}

impl SessionReservation {
    pub(crate) fn publish(mut self, session: Arc<Session>) -> bool {
        let published = {
            let _lifecycle = self.manager.lifecycle.lock();
            if self.manager.sessions.insert_vacant(self.pane_id.clone(), session) {
                self.manager
                    .unowned_since
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .remove(&self.pane_id);
                self.manager
                    .session_reservations
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .remove(&self.pane_id);
                true
            } else {
                false
            }
        };
        if published {
            self.active = false;
        }
        published
    }
}

impl Drop for SessionReservation {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        let _lifecycle = self.manager.lifecycle.lock();
        self.manager
            .session_reservations
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&self.pane_id);
    }
}

impl SessionManager {
    /// Insert a session only when the pane generation is vacant.
    ///
    /// Returns false when another creator already published the pane.
    pub fn insert_session(&self, pane_id: &str, session: Arc<Session>) -> bool {
        let _lifecycle = self.lifecycle.lock();
        if self
            .session_reservations
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .contains(pane_id)
        {
            return false;
        }
        if !self.sessions.insert_vacant(pane_id.to_string(), session) {
            return false;
        }
        self.unowned_since
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(pane_id);
        true
    }

    /// Reserve a vacant pane generation before any backend or ledger side effects.
    pub(crate) fn reserve_session(
        self: &Arc<Self>,
        pane_id: &str,
    ) -> Result<SessionReservation, String> {
        let _lifecycle = self.lifecycle.lock();
        let mut reservations =
            self.session_reservations.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if self.sessions.contains_key(pane_id) || !reservations.insert(pane_id.to_string()) {
            return Err(format!("session already exists for pane {pane_id}"));
        }
        Ok(SessionReservation {
            manager: Arc::clone(self),
            pane_id: pane_id.to_string(),
            active: true,
        })
    }

    /// Clone a session only after synchronizing with lifecycle removal.
    pub fn session_for_attach(&self, pane_id: &str) -> Option<Arc<Session>> {
        let _lifecycle = self.lifecycle.lock();
        self.sessions.get(pane_id)
    }

    /// Lock-free probe for a session handle.
    ///
    /// Unlike [`Self::session_for_attach`], this does not take `lifecycle`, so
    /// the member can be removed right after the call. Use it for reads whose
    /// worst case is a dropped request, not for publishing membership.
    #[must_use]
    pub fn session(&self, pane_id: &str) -> Option<Arc<Session>> {
        self.sessions.get(pane_id)
    }

    #[must_use]
    pub fn session_exists(&self, pane_id: &str) -> bool {
        self.sessions.contains_key(pane_id)
    }

    #[must_use]
    pub fn session_count(&self) -> usize {
        self.sessions.len()
    }

    /// Snapshot of member ids, for callers that currently walk the map. No
    /// ordering is guaranteed.
    #[must_use]
    pub fn session_ids(&self) -> Vec<String> {
        self.sessions.ids()
    }

    #[must_use]
    pub fn sessions_snapshot(&self) -> Vec<Arc<Session>> {
        self.sessions.snapshot()
    }

    /// Snapshot of `(pane_id, session)` pairs.
    #[must_use]
    pub fn session_entries(&self) -> Vec<(String, Arc<Session>)> {
        self.sessions.entries()
    }

    /// Seed membership from tests that do not run the spawn path.
    #[cfg(test)]
    pub(crate) fn insert_session_for_test(&self, pane_id: &str, session: Arc<Session>) {
        self.sessions.insert_for_test(pane_id.to_string(), session);
    }

    /// Revalidate that a cloned session is still the current member.
    pub fn is_current_session(&self, pane_id: &str, session: &Arc<Session>) -> bool {
        let _lifecycle = self.lifecycle.lock();
        self.sessions.get(pane_id).is_some_and(|current| Arc::ptr_eq(&current, session))
    }

    /// Correct a just-published layout if its session exited during the broadcast race.
    pub fn recheck_publish_or_correct(&self, pane_id: &str, session: &Arc<Session>) {
        if self.is_current_session(pane_id, session) {
            return;
        }

        let changes = {
            let _lifecycle = self.lifecycle.lock();
            self.purge_pane_from_layouts_locked(pane_id, true)
        };
        self.broadcast_layout_changes(changes);
    }

    /// Compatibility shim for explicit close callers.
    pub fn kill_and_remove(&self, pane_id: &str) -> bool {
        self.close_session(pane_id, CloseReason::Explicit, true, None)
    }

    fn on_pty_exited_locked(&self, leaf_pane_id: &str) -> LayoutChanges {
        self.purge_pane_from_layouts_locked(leaf_pane_id, false)
    }

    fn collect_layout_close_locked(&self, pane_id: &str, fallback_tab: bool) -> LayoutChanges {
        let mut layout_changes = self.on_pty_exited_locked(pane_id);
        if fallback_tab
            && layout_changes.closed_tabs.is_empty()
            && layout_changes.updates.is_empty()
        {
            // Preserve the close protocol's fallback for legacy layoutless sessions
            // and creation races that close before singleton publication.
            layout_changes.closed_tabs.push(pane_id.to_string());
        }
        let mut active =
            self.active_pane_id.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if active.as_deref() == Some(pane_id) {
            *active = None;
        }
        layout_changes
    }

    pub(super) fn remove_session_locked(
        &self,
        pane_id: &str,
        expected: Option<&Arc<Session>>,
    ) -> Option<ClosePlan> {
        let session = self.sessions.remove_if(pane_id, expected)?;
        self.unowned_since
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(pane_id);
        let layout_changes = self.collect_layout_close_locked(pane_id, true);
        Some(ClosePlan {
            session,
            closed_tabs: layout_changes.closed_tabs,
            layout_updates: layout_changes.updates,
        })
    }

    fn claim_session_close(
        &self,
        pane_id: &str,
        expected: Option<&Arc<Session>>,
    ) -> Option<ClosePlan> {
        let _lifecycle = self.lifecycle.lock();
        self.remove_session_locked(pane_id, expected)
    }

    /// Legacy layout-only wrapper. Natural backend exits use `close_session`;
    /// this remains for callers that only need the guarded layout mutation.
    pub fn on_pty_exited(&self, leaf_pane_id: &str) -> Option<String> {
        let changes = {
            let _lifecycle = self.lifecycle.lock();
            self.on_pty_exited_locked(leaf_pane_id)
        };
        for update in changes.updates {
            self.broadcast_sync(&crate::session::types::SyncMsg::LayoutUpdated {
                pane_id: update.tab_id,
                layout: crate::session::pane_layout::WireLayout::from_value(update.layout),
                active_pane_id: update.active_pane_id,
            });
        }
        changes.closed_tabs.into_iter().next()
    }

    /// The single authoritative close chokepoint. Returns true only for the
    /// caller that removed the session membership under `lifecycle`.
    pub fn close_session(
        &self,
        pane_id: &str,
        reason: CloseReason,
        kill: bool,
        exit_code: Option<i32>,
    ) -> bool {
        let Some(plan) = self.claim_session_close(pane_id, None) else {
            return false;
        };
        self.execute_close_plan(pane_id, reason, kill, exit_code, plan)
    }

    /// Close only when `session` is still the current pane generation.
    pub(crate) fn close_session_for_session(
        &self,
        pane_id: &str,
        session: &Arc<Session>,
        reason: CloseReason,
        kill: bool,
        exit_code: Option<i32>,
    ) -> bool {
        let Some(plan) = self.claim_session_close(pane_id, Some(session)) else {
            return false;
        };
        self.execute_close_plan(pane_id, reason, kill, exit_code, plan)
    }

    /// Close a pane even when it is a non-terminal layout leaf with no session.
    pub fn close_pane(&self, pane_id: &str) -> bool {
        let plan = {
            let _lifecycle = self.lifecycle.lock();
            if let Some(plan) = self.remove_session_locked(pane_id, None) {
                PaneClosePlan::Session(plan)
            } else {
                let changes = self.collect_layout_close_locked(pane_id, false);
                if changes.closed_tabs.is_empty() && changes.updates.is_empty() {
                    return false;
                }
                PaneClosePlan::Layout(changes)
            }
        };

        match plan {
            PaneClosePlan::Session(plan) => {
                self.execute_close_plan(pane_id, CloseReason::Explicit, true, None, plan)
            }
            PaneClosePlan::Layout(changes) => {
                self.broadcast_layout_changes(changes);
                true
            }
        }
    }

    pub(super) fn execute_close_plan(
        &self,
        pane_id: &str,
        reason: CloseReason,
        kill: bool,
        exit_code: Option<i32>,
        plan: ClosePlan,
    ) -> bool {
        info!("Closing session: pane={pane_id}, reason={reason:?}, kill={kill}");
        let termination_confirmed = if kill {
            plan.session.kill_child_and_confirm()
        } else if matches!(reason, CloseReason::NaturalExit) {
            plan.session.natural_exit_confirmed(pane_id)
        } else {
            false
        };
        if termination_confirmed {
            if let Err(error) = crate::session::ledger::remove_entry(pane_id) {
                warn!(%error, "Failed to remove confirmed-terminated session from PID ledger: pane={pane_id}");
            }
        } else {
            warn!(
                "Session backend termination unconfirmed; retaining PID ledger entry: pane={pane_id}, reason={reason:?}"
            );
        }

        plan.session.input_tx.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
        let _ = plan.session.output_tx.send(Vec::new());
        let _ = plan.session.notify_exit_and_mark_exited(pane_id, exit_code);
        self.pane_closed_notify(pane_id);
        self.event_bus.publish(BusEvent::SessionClosed { pane_id: pane_id.to_string(), exit_code });
        self.broadcast_layout_changes(LayoutChanges {
            closed_tabs: plan.closed_tabs,
            updates: plan.layout_updates,
        });
        let callback = plan
            .session
            .tauri_on_exit
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some(callback) = callback {
            callback(pane_id.to_string(), exit_code);
        }
        true
    }
}
