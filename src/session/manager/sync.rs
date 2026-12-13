//! Sync broadcasts of [`SessionManager`], plus the layout-change fan-out.
//!
//! Serialization and socket sends live in [`SyncFanout`]; these methods are the
//! manager-level entry points that other modules call.

use tokio::sync::mpsc;

use super::tabs::LayoutChanges;
use super::SessionManager;
use crate::session::pane_layout::WireLayout;
use crate::session::types::{SyncClientRole, SyncMsg};

impl SessionManager {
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

    pub(super) fn broadcast_layout_changes(&self, changes: LayoutChanges) {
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
}
