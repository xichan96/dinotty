//! The session manager: membership, tab layouts, sync fan-out and snapshots.
//!
//! This file holds [`SessionManager`] and its construction. The behaviour
//! lives in the child modules:
//!
//! - [`tabs`]: tab, workspace and layout operations
//! - [`sessions`]: membership, reservations and the close chokepoint
//! - [`sync`]: sync broadcasts from the manager
//! - [`snapshot`]: snapshot scheduling and persistence
//! - [`notify`]: notifier hooks, the event bridge and the reaper
//! - [`lock_order`]: the observable lifecycle lock and its ordering rule
//!
//! Extracted from this file as the C1/C5 split so no single module owns both
//! the coordination lock and every composite mutation.

mod attention;
mod lock_order;
mod notify;
mod sessions;
mod snapshot;
mod sync;
mod tabs;

use dashmap::DashMap;
use std::collections::{HashMap, HashSet};
use std::sync::{atomic::AtomicU16, Arc, Mutex};

use crate::events::EventBus;

use super::layout_registry::LayoutRegistry;
use super::snapshot_debouncer::SnapshotDebouncer;
use super::sync_fanout::SyncFanout;
use super::SessionRegistry;

pub use attention::AttentionPaneSnapshot;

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
    unowned_since: Mutex<HashMap<String, std::time::Instant>>,
    notify_port: AtomicU16,
    /// Set once (via `register_notifier`) so any authoritative pane-removal site - including
    /// natural PTY/SSH exit, which never goes through `kill_and_remove` - can notify the
    /// attention ledger without threading a notifier handle through every call site.
    notifier: std::sync::OnceLock<Arc<crate::notification::NotificationBroadcast>>,
    /// Snapshot debounce plumbing (signal channel + the receiver handed to the
    /// background task). Layout-changing methods schedule through this.
    snapshot: SnapshotDebouncer,
    /// Per-pane throttled screen sampling for `PaneAttention` / `PaneChanged`.
    attention: attention::AttentionWatch,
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
            sessions: SessionRegistry::new(),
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
            attention: attention::AttentionWatch::default(),
        }
    }
}
