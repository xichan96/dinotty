//! Fan-out of [`SyncMsg`] to the connected sync sockets.
//!
//! Extracted from [`SessionManager`](super::SessionManager) as part of the C1
//! split: it owns the client list and mirrors a few variants onto the event
//! bus. Serialization and sends happen here, never under the session lifecycle
//! lock.

use std::sync::{Arc, Mutex};

use tokio::sync::mpsc;

use super::types::{SyncClient, SyncClientRole, SyncMsg};
use crate::events::{BusEvent, EventBus};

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
