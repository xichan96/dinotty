//! Snapshot scheduling and persistence for [`SessionManager`].
//!
//! Layout changes signal [`SnapshotDebouncer`]; the background task writes
//! `session.json` after one second of quiet. Building a snapshot needs the
//! sessions and the layout registry, which is why it stays here.

use std::sync::Arc;
use std::time::Duration;

use tracing::{info, warn};

use super::SessionManager;

impl SessionManager {
    /// Signal the snapshot debounce task that a layout change occurred.
    /// Non-blocking; safe to call from within `lifecycle` lock holds.
    pub(super) fn schedule_snapshot(&self) {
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
                    let store = super::super::snapshot::SessionSnapshotStore::new();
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
        let store = super::super::snapshot::SessionSnapshotStore::new();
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
}
