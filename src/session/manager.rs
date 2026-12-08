use super::layout::{collect_leaf_pane_ids, first_leaf_id};
use super::pane_layout::Removal;
use super::pane_layout::WireLayout;
use super::tab_entry::TabLayoutEntry;
#[cfg(test)]
use super::types::SessionStatus;
use super::types::{CloseReason, SyncClient, SyncClientRole, SyncMsg, TabInfo};
use super::Session;
use crate::events::{BusEvent, EventBus};
use dashmap::DashMap;
use std::collections::{HashMap, HashSet};
use std::sync::{
    atomic::{AtomicU16, Ordering},
    Arc, Mutex,
};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use tracing::{info, warn};

const SESSION_REAP_TICK: Duration = Duration::from_secs(30);
const SESSION_UNOWNED_GRACE: Duration = Duration::from_mins(1);

struct LayoutUpdate {
    tab_id: String,
    layout: serde_json::Value,
    active_pane_id: String,
}

#[derive(Default)]
struct LayoutChanges {
    closed_tabs: Vec<String>,
    updates: Vec<LayoutUpdate>,
}

struct ClosePlan {
    session: Arc<Session>,
    closed_tabs: Vec<String>,
    layout_updates: Vec<LayoutUpdate>,
}

enum PaneClosePlan {
    Session(ClosePlan),
    Layout(LayoutChanges),
}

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

/// The tab-level persistence: each tab's layout, its explicit workspace
/// assignment and the display order.
///
/// Extracted from [`SessionManager`] as the first C1 step so the layout data
/// can be tested and later moved without touching the session table.
#[derive(Default)]
pub struct LayoutRegistry {
    /// What each tab stores, keyed by tab id.
    pub(crate) layouts: DashMap<String, TabLayoutEntry>,
    /// Explicit tab→workspace assignments. A tab absent from this map has no
    /// explicit assignment and falls back to SSH params / cwd attribution.
    /// Kept out of `layouts` because layout JSON is rewritten wholesale by
    /// `update_layout` and its siblings, which would erase the assignment.
    pub(crate) workspaces: DashMap<String, Option<String>>,
    pub(crate) order: Mutex<Vec<String>>,
}

impl LayoutRegistry {
    /// The tab's stored entry, copied out so the caller holds no map guard.
    #[must_use]
    pub(crate) fn entry(&self, tab_id: &str) -> Option<TabLayoutEntry> {
        self.layouts.get(tab_id).map(|entry| entry.value().clone())
    }

    #[must_use]
    pub(crate) fn has(&self, tab_id: &str) -> bool {
        self.layouts.contains_key(tab_id)
    }

    #[must_use]
    pub(crate) fn count(&self) -> usize {
        self.layouts.len()
    }

    #[must_use]
    pub(crate) fn focus_pane(&self, tab_id: &str) -> Option<String> {
        self.entry(tab_id)?.focus_pane()
    }

    #[must_use]
    pub(crate) fn title(&self, tab_id: &str) -> Option<String> {
        self.entry(tab_id)?.title
    }

    #[must_use]
    pub(crate) fn tab_for_pane(&self, pane_id: &str) -> Option<String> {
        self.layouts
            .iter()
            .find(|entry| entry.value().has_pane(pane_id))
            .map(|entry| entry.key().clone())
    }

    #[must_use]
    pub(crate) fn tab_with_focus_pane(&self, pane_id: &str) -> Option<String> {
        self.layouts
            .iter()
            .find(|entry| {
                entry.key() == pane_id || entry.value().focus_pane().as_deref() == Some(pane_id)
            })
            .map(|entry| entry.key().clone())
    }

    #[must_use]
    pub(crate) fn any_tab_has_pane(&self, pane_id: &str) -> bool {
        self.layouts.iter().any(|entry| entry.value().has_pane(pane_id))
    }

    #[must_use]
    pub(crate) fn any_tab_has_terminal_leaf(&self, pane_id: &str) -> bool {
        self.layouts
            .iter()
            .any(|entry| entry.value().terminal_leaf_ids().iter().any(|id| id == pane_id))
    }

    /// Store a tab and (once) its order position. Callers decide whether the
    /// change is worth a snapshot: the registry never signals the debounce task.
    pub(crate) fn store(&self, tab_id: String, entry: TabLayoutEntry) {
        let mut order = self.order.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if !order.contains(&tab_id) {
            order.push(tab_id.clone());
        }
        drop(order);
        self.layouts.insert(tab_id, entry);
    }

    /// Drop the layout, the workspace assignment and the order entry.
    pub(crate) fn remove(&self, tab_id: &str) -> bool {
        let removed = self.layouts.remove(tab_id).is_some();
        self.workspaces.remove(tab_id);
        let mut order = self.order.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        order.retain(|id| id != tab_id);
        removed
    }

    pub(crate) fn rename(&self, tab_id: &str, title: &str) -> bool {
        let Some(mut entry) = self.layouts.get_mut(tab_id) else {
            return false;
        };
        entry.title = Some(title.to_owned());
        true
    }

    /// Apply a client-provided order. Unknown ids are dropped, tabs missing
    /// from the list keep their relative position after the listed ones, and
    /// `None` means "nothing changed".
    pub(crate) fn reorder(&self, tab_ids: &[String]) -> Option<Vec<String>> {
        let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
        let mut new_order: Vec<String> = Vec::new();
        for id in tab_ids {
            if seen.insert(id.as_str()) && self.layouts.contains_key(id.as_str()) {
                new_order.push(id.clone());
            }
        }
        if new_order.is_empty() {
            return None;
        }
        let mut order = self.order.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        for id in order.iter() {
            if !seen.contains(id.as_str()) {
                new_order.push(id.clone());
            }
        }
        if *order == new_order {
            return None;
        }
        order.clone_from(&new_order);
        Some(new_order)
    }

    /// Set or clear a tab's explicit workspace assignment. `false` when the
    /// tab does not exist.
    pub(crate) fn set_workspace(&self, tab_id: &str, workspace_id: Option<String>) -> bool {
        if !self.layouts.contains_key(tab_id) {
            return false;
        }
        match workspace_id {
            Some(id) => {
                self.workspaces.insert(tab_id.to_string(), Some(id));
            }
            None => {
                self.workspaces.remove(tab_id);
            }
        }
        true
    }

    /// Drop assignments pointing at `workspace_id`; sorted ids come back.
    pub(crate) fn clear_workspace_assignments(&self, workspace_id: &str) -> Vec<String> {
        let mut cleared = Vec::new();
        self.workspaces.retain(|tab_id, assigned| {
            if assigned.as_deref() == Some(workspace_id) {
                cleared.push(tab_id.clone());
                false
            } else {
                true
            }
        });
        cleared.sort();
        cleared
    }
}

/// Fan-out of [`SyncMsg`] to the connected sync sockets.
///
/// Extracted from [`SessionManager`] as part of the C1 split: it owns the
/// client list and mirrors a few variants onto the event bus. Serialization
/// and sends happen here, never under the session lifecycle lock.
pub struct SyncFanout {
    pub clients: Arc<Mutex<Vec<SyncClient>>>,
    bus: EventBus,
}

impl SyncFanout {
    #[must_use]
    pub fn new(bus: EventBus) -> Self {
        Self { clients: Arc::new(Mutex::new(Vec::new())), bus }
    }

    pub fn broadcast(&self, msg: &SyncMsg) {
        self.broadcast_counted_filter(msg, None);
    }

    pub fn broadcast_counted_role(&self, msg: &SyncMsg, role: SyncClientRole) -> usize {
        self.broadcast_counted_filter(msg, Some(role))
    }

    #[allow(clippy::expect_used)]
    fn broadcast_counted_filter(&self, msg: &SyncMsg, role: Option<SyncClientRole>) -> usize {
        let json = serde_json::to_string(msg).expect("serialization is infallible");
        let mut delivered = 0;
        {
            let mut clients =
                self.clients.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            clients.retain(|c| {
                if role.is_some_and(|role| c.role != role) {
                    return true;
                }
                if c.tx.send(json.clone()).is_ok() {
                    delivered += 1;
                    true
                } else {
                    false
                }
            });
        }
        self.publish_bus_event_for_sync_msg(msg);
        delivered
    }

    /// Mirror select `SyncMsg` variants onto the event bus so plugins (which
    /// subscribe via `ctx.events.subscribe`) can observe tab/process/plugin
    /// lifecycle events. Variants that already have a dedicated `BusEvent`
    /// publisher (e.g. `SessionCreated`/`SessionClosed`/`CommandFinished`/
    /// `AuthLoginFailed`) are intentionally not mirrored here - they would
    /// double-publish.
    fn publish_bus_event_for_sync_msg(&self, msg: &SyncMsg) {
        let event = match msg {
            SyncMsg::TabCreated { tab_id, pane_id, .. } => {
                Some(BusEvent::TabCreated { tab_id: tab_id.clone(), pane_id: pane_id.clone() })
            }
            SyncMsg::TabClosed { pane_id } => Some(BusEvent::TabClosed { tab_id: pane_id.clone() }),
            SyncMsg::PluginChanged { plugin_id, change } => Some(BusEvent::PluginChanged {
                plugin_id: plugin_id.clone(),
                change: change.clone(),
            }),
            SyncMsg::ProcessExited { plugin_id, pid, exit_code } => Some(BusEvent::ProcessExited {
                plugin_id: plugin_id.clone(),
                pid: *pid,
                exit_code: *exit_code,
            }),
            _ => None,
        };
        if let Some(event) = event {
            self.bus.publish(event);
        }
    }

    #[allow(clippy::expect_used)]
    pub fn broadcast_others(&self, msg: &SyncMsg, exclude_id: &str) {
        let json = serde_json::to_string(msg).expect("serialization is infallible");
        let mut clients = self.clients.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        clients.retain(|c| {
            if c.id == exclude_id {
                true // keep in list but don't send
            } else {
                c.tx.send(json.clone()).is_ok()
            }
        });
    }

    #[allow(clippy::expect_used)]
    pub fn broadcast_to(&self, target_id: &str, msg: &SyncMsg) {
        let json = serde_json::to_string(msg).expect("serialization is infallible");
        let clients = self.clients.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        for client in clients.iter() {
            if client.id == target_id {
                let _ = client.tx.send(json.clone());
                break;
            }
        }
    }

    pub fn add_client(&self) -> (String, mpsc::UnboundedReceiver<String>) {
        self.add_client_with_role(SyncClientRole::Main)
    }

    pub fn add_client_with_role(
        &self,
        role: SyncClientRole,
    ) -> (String, mpsc::UnboundedReceiver<String>) {
        let id = uuid::Uuid::new_v4().to_string();
        let (tx, rx) = mpsc::unbounded_channel();
        self.clients.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(SyncClient {
            id: id.clone(),
            tx,
            role,
        });
        (id, rx)
    }
}

/// The snapshot debounce signal.
///
/// Layout-changing methods call [`Self::schedule`]; the receiver is handed to
/// the background task once (`take_receiver`) so a second `start_snapshot_task`
/// is a no-op. Persisting itself stays with `SessionManager` because building a
/// snapshot needs the sessions and the layout registry.
pub struct SnapshotDebouncer {
    tx: mpsc::UnboundedSender<()>,
    rx: Mutex<Option<mpsc::UnboundedReceiver<()>>>,
}

impl SnapshotDebouncer {
    #[must_use]
    pub fn new() -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        Self { tx, rx: Mutex::new(Some(rx)) }
    }

    /// Non-blocking: safe to call while a lifecycle lock is held.
    pub fn schedule(&self) {
        let _ = self.tx.send(());
    }

    fn take_receiver(&self) -> Option<mpsc::UnboundedReceiver<()>> {
        self.rx.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take()
    }
}

/// The lifecycle lock, wrapped so its acquisition is observable.
///
/// The rule this exists to check: the lifecycle mutex and per-session locks
/// (`screen`, `status`, `backend`, `exited`) are never held together. A
/// thread-local counter is enough because a `std::sync::MutexGuard` cannot be
/// held across an await, so the guard stays on the acquiring thread.
mod lock_order {
    use std::cell::Cell;
    use std::sync::{Mutex, MutexGuard, PoisonError};

    thread_local! {
        static HELD: Cell<u32> = const { Cell::new(0) };
    }

    /// True while this thread holds a [`LifecycleGuard`].
    pub(crate) fn lifecycle_is_held() -> bool {
        HELD.with(|held| held.get() > 0)
    }

    pub(crate) struct LifecycleMutex(Mutex<()>);

    impl LifecycleMutex {
        pub(crate) fn new() -> Self {
            Self(Mutex::new(()))
        }

        pub(crate) fn lock(&self) -> LifecycleGuard<'_> {
            let guard = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            HELD.with(|held| held.set(held.get() + 1));
            LifecycleGuard(guard)
        }
    }

    pub(crate) struct LifecycleGuard<'a>(#[allow(dead_code)] MutexGuard<'a, ()>);

    impl Drop for LifecycleGuard<'_> {
        fn drop(&mut self) {
            HELD.with(|held| held.set(held.get().saturating_sub(1)));
        }
    }
}

pub(crate) use lock_order::lifecycle_is_held;
use lock_order::LifecycleMutex;

pub struct SessionManager {
    sessions: super::SessionRegistry,
    /// Fan-out to the sync sockets, plus the event-bus mirror of tab events.
    pub sync: SyncFanout,
    pub active_pane_id: Arc<Mutex<Option<String>>>,
    /// The tab layouts, their workspace assignments and their order.
    ///
    /// One value rather than three fields so the persistence split in C1 can
    /// move a self-contained unit; read it through [`Self::tab_layout_entry`]
    /// and the accessors beside it rather than by walking the maps, so no
    /// guard is held across a write.
    pub(crate) tabs: LayoutRegistry,
    pub pending_ssh_auth: DashMap<String, crate::session::backend::PendingSshAuth>,
    pub event_bus: EventBus,
    /// Guards membership and all composite mutations of `sessions`,
    /// `tab_layouts`, `tab_workspaces`, `tab_order`, `active_pane_id`, spawn
    /// reservations, and `unowned_since`.
    ///
    /// Lock order rule: this lock and per-session locks (`exited`, `status`,
    /// and `backend`) are never held together in either order. Signals,
    /// broadcasts, disk I/O, and async work must also happen after release.
    lifecycle: LifecycleMutex,
    session_reservations: Mutex<HashSet<String>>,
    unowned_since: Mutex<HashMap<String, Instant>>,
    notify_port: AtomicU16,
    /// Set once (via `register_notifier`) so any authoritative pane-removal site - including
    /// natural PTY/SSH exit, which never goes through `kill_and_remove` - can notify the
    /// attention ledger without threading a notifier handle through every call site.
    notifier: std::sync::OnceLock<Arc<crate::notification::NotificationBroadcast>>,
    /// Snapshot debounce plumbing (signal channel + the receiver handed to the
    /// background task). Layout-changing methods schedule through this.
    snapshot: SnapshotDebouncer,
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

impl Default for SessionManager {
    fn default() -> Self {
        Self::new()
    }
}

impl SessionManager {
    #[must_use]
    pub fn new() -> Self {
        Self {
            sessions: super::SessionRegistry::new(),
            sync: SyncFanout::new(EventBus::new()),
            active_pane_id: Arc::new(Mutex::new(None)),
            tabs: LayoutRegistry::default(),
            pending_ssh_auth: DashMap::new(),
            event_bus: EventBus::new(),
            lifecycle: LifecycleMutex::new(),
            session_reservations: Mutex::new(HashSet::new()),
            unowned_since: Mutex::new(HashMap::new()),
            notify_port: AtomicU16::new(0),
            notifier: std::sync::OnceLock::new(),
            snapshot: SnapshotDebouncer::new(),
        }
    }

    /// Signal the snapshot debounce task that a layout change occurred.
    /// Non-blocking; safe to call from within `lifecycle` lock holds.
    fn schedule_snapshot(&self) {
        self.snapshot.schedule();
    }

    /// Start the background debounce task that writes `session.json` to disk
    /// after 1s of layout-quiet. Idempotent: a second call is a no-op.
    /// Must be called from a tokio runtime context (main.rs does this after
    /// `SessionManager::new()`).
    pub fn start_snapshot_task(self: &Arc<Self>) {
        let Some(mut rx) = self.snapshot.take_receiver() else {
            return; // already started
        };

        let manager = Arc::clone(self);
        tokio::spawn(async move {
            loop {
                if rx.recv().await.is_none() {
                    break; // all senders dropped (manager shutting down)
                }
                // Debounce: extend the quiet window on every new signal.
                loop {
                    tokio::select! {
                        biased;
                        _ = rx.recv() => {},
                        () = tokio::time::sleep(Duration::from_secs(1)) => break,
                    }
                }
                let manager_clone = Arc::clone(&manager);
                let _ = tokio::task::spawn_blocking(move || {
                    let store = super::snapshot::SessionSnapshotStore::new();
                    let tab_count = manager_clone.tabs.layouts.len();
                    let session_count = manager_clone.sessions.len();
                    info!(tab_count, session_count, "debounce: writing session.json");
                    let started = std::time::Instant::now();
                    let result = store.build_and_save(&manager_clone);
                    crate::metrics::record_snapshot_write(started.elapsed(), result.is_ok());
                    if let Err(e) = result {
                        warn!("session snapshot save failed: {e}");
                    }
                })
                .await;
            }
        });
    }

    /// Sync-flush the snapshot to disk immediately. Called on shutdown so the
    /// most recent state is persisted without waiting for the debounce window.
    pub fn flush_snapshot_sync(&self) {
        let store = super::snapshot::SessionSnapshotStore::new();
        let tab_count = self.tab_count();
        let session_count = self.sessions.len();
        info!(tab_count, session_count, "flush_snapshot_sync: writing session.json");
        let started = std::time::Instant::now();
        let result = store.build_and_save(self);
        crate::metrics::record_snapshot_write(started.elapsed(), result.is_ok());
        if let Err(e) = result {
            warn!("session snapshot flush failed: {e}");
        }
    }

    /// Notifies the attention ledger that `pane_id` was authoritatively removed, if a notifier
    /// has been registered (via `register_notifier`). No-op otherwise (e.g. in unit tests that
    /// construct a bare `SessionManager`).
    pub(crate) fn pane_closed_notify(&self, pane_id: &str) {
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

    fn insert_tab_locked(&self, tab_id: String, value: serde_json::Value) {
        self.store_tab_locked(tab_id, TabLayoutEntry::from_value(value));
    }

    fn store_tab_locked(&self, tab_id: String, entry: TabLayoutEntry) {
        self.tabs.store(tab_id, entry);
        self.schedule_snapshot();
    }

    /// Insert a tab layout and record its order position.
    pub fn insert_tab(&self, tab_id: String, value: serde_json::Value) {
        let _lifecycle = self.lifecycle.lock();
        self.insert_tab_locked(tab_id, value);
    }

    /// Register the implicit singleton tab used by layoutless session creation paths.
    /// Returns `true` only when a missing terminal-leaf reference was inserted.
    pub fn register_singleton_tab(
        &self,
        pane_id: &str,
        session: &Arc<Session>,
        shell_type: &str,
    ) -> bool {
        if !self.is_current_session(pane_id, session)
            || self.is_pane_referenced_by_terminal_leaf(pane_id)
        {
            return false;
        }

        let layout = serde_json::json!({
            "type": "leaf",
            "paneId": pane_id,
            "title": "Terminal",
            "shell_type": shell_type,
            "ratio": 1,
            "zoomed": false,
        });

        // Implicit tabs conventionally reuse the pane ID as their tab ID.
        self.insert_tab(
            pane_id.to_string(),
            serde_json::json!({
                "layout": layout.clone(),
                "active_pane_id": pane_id,
            }),
        );

        if !self.is_current_session(pane_id, session) {
            self.remove_tab(pane_id);
            return false;
        }

        self.broadcast_sync(&SyncMsg::TabCreated {
            tab_id: pane_id.to_string(),
            pane_id: pane_id.to_string(),
            layout: Some(WireLayout::from_value(layout)),
            cwd: None,
            connection_id: None,
            workspace_id: None,
        });
        if self.is_current_session(pane_id, session) {
            true
        } else {
            // Match normal CreateTab's correction if close wins after publication.
            self.broadcast_sync(&SyncMsg::TabClosed { pane_id: pane_id.to_string() });
            false
        }
    }

    fn remove_tab_locked(&self, tab_id: &str) -> bool {
        let removed = self.tabs.remove(tab_id);
        if removed {
            self.schedule_snapshot();
        }
        removed
    }

    /// Remove a tab layout and its order entry.
    pub fn remove_tab(&self, tab_id: &str) -> bool {
        let _lifecycle = self.lifecycle.lock();
        self.remove_tab_locked(tab_id)
    }

    /// The explicit workspace assignment for a tab, if any. Callers that fall
    /// back to SSH params or cwd must treat `None` as "derive it".
    #[must_use]
    pub fn explicit_tab_workspace(&self, tab_id: &str) -> Option<String> {
        self.tabs.workspaces.get(tab_id).and_then(|entry| entry.value().clone())
    }

    /// Set (`Some`) or clear (`None`) a tab's explicit workspace assignment.
    ///
    /// Returns `false` when the tab does not exist. Clearing removes the map
    /// entry so the tab falls back to derived attribution again.
    pub fn set_tab_workspace(&self, tab_id: &str, workspace_id: Option<String>) -> bool {
        let _lifecycle = self.lifecycle.lock();
        let applied = self.tabs.set_workspace(tab_id, workspace_id);
        if applied {
            self.schedule_snapshot();
        }
        applied
    }

    /// Drop every explicit workspace assignment pointing at `workspace_id`,
    /// so tabs previously assigned to a deleted workspace fall back to derived
    /// attribution. Returns the cleared tab ids in sorted order so the caller
    /// can broadcast them after the lifecycle lock is released.
    pub fn clear_tab_workspace_assignments(&self, workspace_id: &str) -> Vec<String> {
        let cleared = {
            let _lifecycle = self.lifecycle.lock();
            self.tabs.clear_workspace_assignments(workspace_id)
        };
        if !cleared.is_empty() {
            self.schedule_snapshot();
        }
        cleared
    }

    fn update_layout_locked(
        &self,
        tab_id: String,
        value: serde_json::Value,
        active_pane_id: Option<String>,
    ) {
        self.insert_tab_locked(tab_id, value);
        if let Some(active_pane_id) = active_pane_id {
            *self.active_pane_id.lock().unwrap_or_else(std::sync::PoisonError::into_inner) =
                Some(active_pane_id);
        }
    }

    /// Atomically update a layout and, when supplied, the global active pane.
    pub fn update_layout(
        &self,
        tab_id: String,
        value: serde_json::Value,
        active_pane_id: Option<String>,
    ) {
        let _lifecycle = self.lifecycle.lock();
        self.update_layout_locked(tab_id, value, active_pane_id);
    }

    pub fn rename_tab(&self, tab_id: &str, title: &str) -> bool {
        let _lifecycle = self.lifecycle.lock();
        let renamed = self.tabs.rename(tab_id, title);
        if renamed {
            self.schedule_snapshot();
        }
        renamed
    }

    /// Apply a client-provided tab order. Unknown ids are dropped and tabs
    /// known to the server but absent from the list keep their relative order,
    /// appended after the listed ones. Returns the new full `tab_order` when
    /// the order changed, or `None` when it is a no-op (so the caller can skip
    /// the broadcast).
    pub fn reorder_tabs(&self, tab_ids: &[String]) -> Option<Vec<String>> {
        let _lifecycle = self.lifecycle.lock();
        let new_order = self.tabs.reorder(tab_ids);
        if new_order.is_some() {
            self.schedule_snapshot();
        }
        new_order
    }

    /// Publish a newly-created tab only if the exact session is still a member.
    pub fn insert_tab_for_session(
        &self,
        pane_id: &str,
        session: &Arc<Session>,
        tab_id: String,
        value: serde_json::Value,
        active_pane_id: String,
    ) -> bool {
        let _lifecycle = self.lifecycle.lock();
        let is_current =
            self.sessions.get(pane_id).is_some_and(|current| Arc::ptr_eq(&current, session));
        if is_current {
            self.update_layout_locked(tab_id, value, Some(active_pane_id));
        }
        is_current
    }

    pub fn set_active_pane_id(&self, pane_id: Option<String>) {
        let _lifecycle = self.lifecycle.lock();
        *self.active_pane_id.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = pane_id;
        self.schedule_snapshot();
    }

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

    /// Check if a `pane_id` belongs to any registered tab layout.
    /// Used to prevent creating fallback PTY sessions for SSH panes.
    pub fn is_pane_in_any_tab(&self, pane_id: &str) -> bool {
        let _lifecycle = self.lifecycle.lock();
        self.tabs.any_tab_has_pane(pane_id)
    }

    fn is_pane_referenced_by_terminal_leaf(&self, pane_id: &str) -> bool {
        let _lifecycle = self.lifecycle.lock();
        self.tabs.any_tab_has_terminal_leaf(pane_id)
    }

    /// The tab's stored entry, copied out so the caller holds no map guard.
    /// `None` when there is no such tab.
    ///
    /// The layout was parsed when the tab was stored, so a tree the parser
    /// cannot read is kept as it is instead of being lost.
    #[must_use]
    pub fn tab_layout_entry(&self, tab_id: &str) -> Option<TabLayoutEntry> {
        self.tabs.entry(tab_id)
    }

    /// Whether `tab_id` names a stored tab.
    #[must_use]
    pub fn has_tab(&self, tab_id: &str) -> bool {
        self.tabs.has(tab_id)
    }

    /// How many tabs are stored.
    #[must_use]
    pub fn tab_count(&self) -> usize {
        self.tabs.count()
    }

    /// The leaf `activate` should focus for `tab_id`: its active pane when it
    /// has one, else its first leaf. `None` when the tab does not exist or has
    /// no leaf to focus.
    #[must_use]
    pub fn tab_focus_pane(&self, tab_id: &str) -> Option<String> {
        self.tabs.focus_pane(tab_id)
    }

    /// The title a client gave `tab_id` with `rename_tab`.
    #[must_use]
    pub fn tab_title(&self, tab_id: &str) -> Option<String> {
        self.tabs.title(tab_id)
    }

    /// The tab whose layout holds `pane_id`, if there is one.
    #[must_use]
    pub fn tab_for_pane(&self, pane_id: &str) -> Option<String> {
        self.tabs.tab_for_pane(pane_id)
    }

    /// The tab that focuses `pane_id`, or that is `pane_id` itself.
    #[must_use]
    pub fn tab_with_focus_pane(&self, pane_id: &str) -> Option<String> {
        self.tabs.tab_with_focus_pane(pane_id)
    }

    /// # Panics
    /// Panics if `SyncMsg` serialization fails (should be infallible).
    #[allow(clippy::expect_used)]
    pub fn broadcast_sync(&self, msg: &SyncMsg) {
        self.sync.broadcast(msg);
    }

    /// Broadcast to clients with the given role only, returning how many
    /// received the message. Used to distinguish "a UI actually saw this"
    /// from "some client is connected" - detached terminal windows are sync
    /// clients but cannot present UI.
    ///
    /// # Panics
    /// Panics if `SyncMsg` serialization fails (should be infallible).
    #[allow(clippy::expect_used)]
    pub fn broadcast_sync_counted_role(&self, msg: &SyncMsg, role: SyncClientRole) -> usize {
        self.sync.broadcast_counted_role(msg, role)
    }

    /// Broadcast to all sync clients except the one with the given ID.
    ///
    /// # Panics
    /// Panics if `SyncMsg` serialization fails (should be infallible).
    #[allow(clippy::expect_used)]
    pub fn broadcast_sync_others(&self, msg: &SyncMsg, exclude_id: &str) {
        self.sync.broadcast_others(msg, exclude_id);
    }

    /// Send a message to a single sync client by ID. Returns `true` if the client was found
    /// (the send may still fail silently if the client's channel is closed, in which case the
    /// client is reaped on the next broadcast). Used by the notification subsystem to route
    /// `MarkReadResult` back to the origin client.
    ///
    /// # Panics
    /// Panics if `SyncMsg` serialization fails (should be infallible).
    #[allow(clippy::expect_used)]
    pub fn broadcast_sync_to(&self, target_id: &str, msg: &SyncMsg) {
        self.sync.broadcast_to(target_id, msg);
    }

    pub fn add_sync_client(&self) -> (String, mpsc::UnboundedReceiver<String>) {
        self.sync.add_client()
    }

    pub fn add_sync_client_with_role(
        &self,
        role: SyncClientRole,
    ) -> (String, mpsc::UnboundedReceiver<String>) {
        self.sync.add_client_with_role(role)
    }

    pub fn broadcast_plugin_changed(&self, plugin_id: String, change: String) {
        self.broadcast_sync(&SyncMsg::PluginChanged { plugin_id, change });
    }

    /// Compatibility shim for explicit close callers.
    pub fn kill_and_remove(&self, pane_id: &str) -> bool {
        self.close_session(pane_id, CloseReason::Explicit, true, None)
    }

    /// Remove a `pane_id` from all parent tab layouts. If removing it causes
    /// a split to have only one child, the split collapses into that child.
    /// Returns the list of tab IDs whose layouts became empty (i.e. the pane
    /// was the last leaf) so the caller can broadcast `TabClosed` for them.
    pub fn purge_pane_from_layouts(&self, pane_id: &str) -> Vec<String> {
        let _lifecycle = self.lifecycle.lock();
        self.purge_pane_from_layouts_locked(pane_id, true).closed_tabs
    }

    fn purge_pane_from_layouts_locked(
        &self,
        pane_id: &str,
        skip_matching_tab: bool,
    ) -> LayoutChanges {
        let mut updates: Vec<(String, TabLayoutEntry)> = Vec::new();
        let mut emptied_tabs: Vec<String> = Vec::new();

        for entry in &self.tabs.layouts {
            let tab_pane_id = entry.key();
            if skip_matching_tab && tab_pane_id == pane_id {
                continue;
            }
            let tab = entry.value();
            let Some(layout) = &tab.layout else { continue };
            // `without_pane` says whether the tab changed at all, so a layout
            // that never held the pane is left exactly as it was stored.
            match layout.without_pane(pane_id) {
                Removal::Untouched => {}
                Removal::Emptied => emptied_tabs.push(tab_pane_id.clone()),
                Removal::Replaced(next) => {
                    // Keep the active pane while it is still one of the leaves;
                    // otherwise fall back to the first one that is left.
                    let new_leaf_ids = next.read(
                        |tree| {
                            tree.leaves()
                                .into_iter()
                                .map(|leaf| leaf.pane_id.clone())
                                .collect::<Vec<_>>()
                        },
                        collect_leaf_pane_ids,
                    );
                    let active_pane_id = tab
                        .active_pane_id
                        .as_deref()
                        .filter(|id| new_leaf_ids.iter().any(|leaf| leaf == id))
                        .map(str::to_owned)
                        .or_else(|| new_leaf_ids.first().cloned());
                    updates.push((tab_pane_id.clone(), tab.with_layout(*next, active_pane_id)));
                }
            }
        }

        let mut layout_updates = Vec::new();
        for (tab_id, entry) in updates {
            let layout = entry.layout_json().unwrap_or(serde_json::Value::Null);
            let active_pane_id = entry.active_pane_id.clone().unwrap_or_default();
            self.store_tab_locked(tab_id.clone(), entry);
            layout_updates.push(LayoutUpdate { tab_id, layout, active_pane_id });
        }
        for tab_id in &emptied_tabs {
            self.remove_tab_locked(tab_id);
        }
        LayoutChanges { closed_tabs: emptied_tabs, updates: layout_updates }
    }

    pub fn tab_list(&self) -> (Vec<TabInfo>, Option<String>) {
        // Prune stale tab layouts whose terminal leaves no longer have PTY sessions.
        // Leaves with kind=plugin|files|web have no PTY and are exempt - a tab with
        // only non-terminal leaves is NOT stale.
        {
            let _lifecycle = self.lifecycle.lock();
            let stale = self
                .tabs
                .layouts
                .iter()
                .filter_map(|e| {
                    let tab = e.value();
                    tab.layout.as_ref()?;
                    if tab.leaf_ids().is_empty() {
                        return Some(e.key().clone());
                    }
                    // Only terminal leaves require a live PTY session.
                    if tab.terminal_leaf_ids().iter().any(|id| !self.sessions.contains_key(id)) {
                        return Some(e.key().clone());
                    }
                    None
                })
                .collect::<Vec<_>>();
            for key in &stale {
                self.remove_tab_locked(key);
            }
        }

        let order = self.tabs.order.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let order_index = |tab_id: &str| -> usize {
            order.iter().position(|id| id == tab_id).unwrap_or(usize::MAX)
        };

        let mut tabs: Vec<TabInfo> = self
            .tabs
            .layouts
            .iter()
            .map(|e| {
                let tab_id = e.key().clone();
                let tab = e.value();
                let layout = tab.layout_json();
                let pane_id =
                    layout.as_ref().and_then(first_leaf_id).unwrap_or_else(|| tab_id.clone());
                let active_pane_id = tab.active_pane_id.clone();
                let cwd = self.sessions.get(&pane_id).and_then(|session| {
                    session.cwd_for_workspace().map(|path| path.to_string_lossy().to_string())
                });
                let connection_id = self
                    .sessions
                    .get(&pane_id)
                    .and_then(|s| s.ssh_params.as_ref().and_then(|p| p.profile_id.clone()));
                // Explicit assignment wins over SSH params so a tab moved out
                // of its connection's workspace stays there.
                let workspace_id = self.explicit_tab_workspace(&tab_id).or_else(|| {
                    self.sessions
                        .get(&pane_id)
                        .and_then(|s| s.ssh_params.as_ref().and_then(|p| p.workspace_id.clone()))
                });
                let title = tab.title.clone();
                TabInfo {
                    tab_id,
                    pane_id,
                    layout: layout.map(WireLayout::from_value),
                    active_pane_id,
                    cwd,
                    connection_id,
                    workspace_id,
                    title,
                }
            })
            .collect();

        tabs.sort_by_key(|t| order_index(&t.tab_id));
        drop(order);

        let active =
            self.active_pane_id.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        (tabs, active)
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

    fn remove_session_locked(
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
            self.broadcast_sync(&SyncMsg::LayoutUpdated {
                pane_id: update.tab_id,
                layout: WireLayout::from_value(update.layout),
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

    fn execute_close_plan(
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
            if let Err(error) = super::ledger::remove_entry(pane_id) {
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

    fn broadcast_layout_changes(&self, changes: LayoutChanges) {
        for tab_id in changes.closed_tabs {
            self.broadcast_sync(&SyncMsg::TabClosed { pane_id: tab_id });
        }
        for update in changes.updates {
            self.broadcast_sync(&SyncMsg::LayoutUpdated {
                pane_id: update.tab_id,
                layout: WireLayout::from_value(update.layout),
                active_pane_id: update.active_pane_id,
            });
        }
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
    /// notification pipeline. Shared entry point so local and SSH panes
    /// behave identically. Must be called with no screen lock held.
    pub fn dispatch_osc_actions(&self, pane_id: &str, actions: Vec<crate::vt_screen::OscAction>) {
        let Some(notifier) = self.notifier() else { return };
        for action in actions {
            match action {
                crate::vt_screen::OscAction::Bell => notifier.send_detected_bell(pane_id),
                crate::vt_screen::OscAction::Notify { title, body } => {
                    notifier.send_notify(pane_id, title.as_deref(), &body, "info");
                }
            }
        }
    }

    pub fn start_event_bridge(self: &Arc<Self>) {
        let manager = Arc::clone(self);
        let mut rx = self.event_bus.subscribe();
        tokio::spawn(async move {
            while let Ok(event) = rx.recv().await {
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

    fn referenced_pane_ids_locked(&self) -> HashSet<String> {
        self.tabs.layouts.iter().flat_map(|entry| entry.value().terminal_leaf_ids()).collect()
    }

    fn pane_is_referenced_locked(&self, pane_id: &str) -> bool {
        self.tabs
            .layouts
            .iter()
            .any(|entry| entry.value().terminal_leaf_ids().iter().any(|id| id == pane_id))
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
        self.execute_close_plan(pane_id, CloseReason::Reaped, true, None, plan)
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

#[cfg(test)]
mod layout_registry_tests {
    use super::lifecycle_is_held;
    use super::*;

    fn entry(pane_id: &str) -> TabLayoutEntry {
        TabLayoutEntry::from_value(serde_json::json!({
            "layout": { "type": "leaf", "paneId": pane_id }
        }))
    }

    #[test]
    fn the_lifecycle_guard_marks_and_clears_the_thread() {
        let lock = LifecycleMutex::new();
        assert!(!lifecycle_is_held());
        {
            let _guard = lock.lock();
            assert!(lifecycle_is_held());
        }
        assert!(!lifecycle_is_held());
    }

    #[test]
    fn the_lifecycle_lock_is_mutually_exclusive() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        use std::sync::Arc;

        let lock = Arc::new(LifecycleMutex::new());
        let inside = Arc::new(AtomicUsize::new(0));
        let overlapped = Arc::new(AtomicBool::new(false));
        let handles: Vec<_> = (0..4)
            .map(|_| {
                let lock = Arc::clone(&lock);
                let inside = Arc::clone(&inside);
                let overlapped = Arc::clone(&overlapped);
                std::thread::spawn(move || {
                    for _ in 0..200 {
                        let _guard = lock.lock();
                        if inside.fetch_add(1, Ordering::SeqCst) != 0 {
                            overlapped.store(true, Ordering::SeqCst);
                        }
                        std::thread::yield_now();
                        inside.fetch_sub(1, Ordering::SeqCst);
                    }
                })
            })
            .collect();
        for handle in handles {
            handle.join().unwrap();
        }
        assert!(!overlapped.load(Ordering::SeqCst), "two threads held the lifecycle lock");
    }

    #[test]
    fn the_debouncer_hands_out_its_receiver_once() {
        let debouncer = SnapshotDebouncer::new();
        debouncer.schedule(); // must not panic with no task running yet
        assert!(debouncer.take_receiver().is_some());
        assert!(debouncer.take_receiver().is_none(), "a second start must be a no-op");
    }

    #[test]
    fn the_accessors_read_the_maps_the_registry_owns() {
        let registry = LayoutRegistry::default();
        registry.layouts.insert("t1".into(), entry("p1"));
        registry.layouts.insert("t2".into(), entry("p2"));

        assert_eq!(registry.count(), 2);
        assert!(registry.has("t1"));
        assert!(!registry.has("missing"));
        assert_eq!(registry.tab_for_pane("p2").as_deref(), Some("t2"));
        assert_eq!(registry.tab_with_focus_pane("p1").as_deref(), Some("t1"));
        assert!(registry.any_tab_has_pane("p1"));
        assert!(!registry.any_tab_has_pane("nope"));
        assert_eq!(registry.focus_pane("t2").as_deref(), Some("p2"));
    }
}
