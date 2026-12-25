//! Global event bus, `BusEvent` → `SyncMsg` bridging, HTTP emit handlers, and webhooks.

mod bridge;
mod bus;
mod handlers;
mod router;
pub mod webhook;

pub use router::router;

pub use bridge::map_bus_event_to_sync_event;
pub use bus::{recv_event, BusEvent, BusRecv, EventBus};
pub use handlers::{emit_event, EmitEventRequest};
pub use webhook::{WebhookConfig, WebhookDispatcher, WebhookState};
