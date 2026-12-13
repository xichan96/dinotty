//! The snapshot debounce signal.
//!
//! Layout-changing methods call [`SnapshotDebouncer::schedule`]; the receiver
//! is handed to the background task once (`take_receiver`) so a second
//! `start_snapshot_task` is a no-op. Persisting itself stays with
//! [`SessionManager`](super::SessionManager) because building a snapshot needs
//! the sessions and the layout registry.

use std::sync::Mutex;

use tokio::sync::mpsc;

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

    pub(crate) fn take_receiver(&self) -> Option<mpsc::UnboundedReceiver<()>> {
        self.rx.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_debouncer_hands_out_its_receiver_once() {
        let debouncer = SnapshotDebouncer::new();
        debouncer.schedule(); // must not panic with no task running yet
        assert!(debouncer.take_receiver().is_some());
        assert!(debouncer.take_receiver().is_none(), "a second start must be a no-op");
    }
}
