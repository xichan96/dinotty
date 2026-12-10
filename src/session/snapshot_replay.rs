//! Snapshot capture, replay enqueue, and the fit-then-snapshot handshake.

use super::{Session, SessionClientEvent, SNAPSHOT_WATCHDOG_MS};
use std::sync::{atomic::Ordering, Arc};
use tokio::sync::mpsc;

impl Session {
    /// Fit-then-snapshot handshake (proposal 3): resize PTY + size + screen to
    /// the client's requested (cols, rows), then in one critical section take
    /// the scrollback + snapshot and enqueue `ReplayBegin` + chunks + `ReplayEnd`
    /// directly to the target client's mpsc channel, then clear its
    /// `snapshot_pending` flag so future `broadcast()` Output is delivered
    /// normally (and lands after `ReplayEnd` due to mpsc FIFO).
    ///
    /// Wire order per client: [`ReplayBegin`] -> [scrollback chunks] -> [snapshot]
    /// -> [`ReplayEnd`] -> [post-snapshot live Output]. Frontend diverts the
    /// chunks into its transaction buffer and writes them to xterm as a single
    /// batch on `ReplayEnd`, eliminating the settle-ladder / `ResizeObserver`
    /// mid-write interrupts that caused refresh-misalign (P2).
    ///
    /// Holding the clients lock blocks concurrent `broadcast()` from enqueuing
    /// to this client during the snapshot sequence; holding the screen lock
    /// blocks PTY reader from feeding new bytes during `snapshot()`. Bytes that
    /// were already in `output_rx` when this method started MAY be processed by
    /// broadcast after we release - their effect is in the snapshot, so the
    /// client could double-paint them briefly. Full dedup requires the seq
    /// system (proposal 2); MV accepts the rare glitch.
    ///
    /// # Errors
    /// Returns an error if PTY resize fails or the client has disconnected.
    pub async fn atomic_resize_and_snapshot_for_client(
        &self,
        client_id: u64,
        cols: u16,
        rows: u16,
        claim: bool,
    ) -> Result<(), String> {
        if self.is_exited() {
            let _ = self.recover_snapshot_if_pending(client_id);
            return Ok(());
        }

        // Hold the resize gate through snapshot encoding and replay enqueue so
        // no claim/resize can move the PTY between resize and snapshot.
        let _resize_gate = self.resize_gate.lock().await;
        let previous_owner =
            *self.size_owner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        // Allowed to resize when the client explicitly claims, when it already
        // owns the PTY, or when nobody owns it yet (first client on a pane).
        let should_resize = claim || previous_owner.is_none() || previous_owner == Some(client_id);
        let ownership_changed = should_resize && previous_owner != Some(client_id);
        let current = *self.size.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        // An identical size needs no PTY work and no peer broadcast; only the
        // ownership transfer matters.
        let needs_resize = should_resize && current != (cols, rows);
        tracing::debug!(
            "snapshot request: client={client_id} requested={cols}x{rows} claim={claim} current={current:?} should_resize={should_resize} needs_resize={needs_resize}"
        );
        let (snap_cols, snap_rows) = if needs_resize {
            {
                let mut owner =
                    self.size_owner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                *owner = Some(client_id);
            }
            if self.is_sync_active() {
                self.set_sync_mode(false);
            }
            if let Err(e) = self.resize_async(cols, rows).await {
                tracing::warn!(
                    "atomic resize+snapshot: resize {cols}x{rows} failed, client={client_id}: {e}"
                );
                let mut owner =
                    self.size_owner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                if *owner == Some(client_id) {
                    *owner = previous_owner;
                }
                // Liveness over geometry: never leave this client pending forever.
                // Fall back to a replay at the current size.
                let _ = self.recover_snapshot_if_pending(client_id);
                return Err(e);
            }
            (cols, rows)
        } else if should_resize {
            // Same size, but the claim transfers ownership.
            *self.size_owner.lock().unwrap_or_else(std::sync::PoisonError::into_inner) =
                Some(client_id);
            (cols, rows)
        } else {
            // Non-owner: replay at the current owner size without touching the PTY.
            current
        };

        let mut clients = self.clients.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        clients.retain(|c| !c.tx.is_closed());
        let Some(client) = clients.iter().find(|c| c.id == client_id) else {
            return Err("snapshot target client not found or disconnected".into());
        };
        let tx = client.tx.clone();
        let (scrollback_chunks, snapshot) = self.take_snapshot();

        // Enqueue replay sequence directly to the client's mpsc::Sender.
        // Bypasses send_chunk_to_clients' snapshot_pending check - control
        // events and snapshot chunks must reach the client even while pending.
        let complete =
            Self::enqueue_snapshot_replay(&tx, snap_cols, snap_rows, scrollback_chunks, snapshot);

        // Clear snapshot_pending AFTER ReplayEnd is enqueued. broadcast() that
        // runs after we release the clients lock will see snapshot_pending=false
        // and enqueue post-snapshot Output normally - it lands after ReplayEnd
        // in the mpsc FIFO, preserving wire order.
        if let Some(client) = clients.iter().find(|c| c.id == client_id) {
            client.snapshot_pending.store(false, Ordering::Relaxed);
        }
        if !complete {
            tracing::warn!(
                "atomic resize+snapshot: replay enqueue incomplete for client={client_id} ({snap_cols}x{snap_rows}); pending cleared, live output resumes"
            );
        }
        drop(clients);
        if needs_resize || ownership_changed {
            self.broadcast_resize_to_peers(client_id, snap_cols, snap_rows);
        }

        Ok(())
    }

    /// Snapshot the virtual screen. The caller must hold the clients lock when
    /// this is part of a replay sequence, to prevent a concurrent broadcast from
    /// interleaving with `ReplayBegin`/`ReplayEnd`.
    fn take_snapshot(&self) -> (Vec<String>, String) {
        let screen = self.screen.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        (screen.snapshot_scrollback_chunks(200), screen.snapshot_for_replay())
    }

    /// Enqueue a complete replay transaction. Returns false if any event could
    /// not be queued (channel full/closed); the caller still clears the pending
    /// flag so live output can resume instead of dropping it forever.
    fn enqueue_snapshot_replay(
        tx: &mpsc::Sender<SessionClientEvent>,
        cols: u16,
        rows: u16,
        scrollback_chunks: Vec<String>,
        snapshot: String,
    ) -> bool {
        let mut complete = tx.try_send(SessionClientEvent::ReplayBegin { cols, rows }).is_ok();
        for chunk in scrollback_chunks {
            complete &= tx.try_send(SessionClientEvent::Output(chunk)).is_ok();
        }
        complete &= tx.try_send(SessionClientEvent::Output(snapshot)).is_ok();
        complete &= tx.try_send(SessionClientEvent::ReplayEnd).is_ok();
        complete
    }

    /// Recover a client that is still `snapshot_pending` (its `SnapshotRequest`
    /// never arrived, or failed server-side). Replays at the session's current
    /// size without resizing the PTY, then clears the flag so `broadcast()`
    /// stops dropping live output. Returns true when a recovery was emitted.
    pub fn recover_snapshot_if_pending(&self, client_id: u64) -> bool {
        // Cheap pre-check before touching synchronized output: the watchdog
        // calls this for every attached client, and ending an active DEC 2026
        // block on a client that already completed its handshake cuts a frame
        // mid-draw for no reason. `set_sync_mode(false)` also takes the sync
        // lock, so it must not run while the clients lock is held (broadcast
        // order is sync -> clients); check pending first, then release.
        let pending =
            self.clients.lock().unwrap_or_else(std::sync::PoisonError::into_inner).iter().any(
                |client| client.id == client_id && client.snapshot_pending.load(Ordering::Relaxed),
            );
        if !pending {
            return false;
        }
        if self.is_sync_active() {
            self.set_sync_mode(false);
        }
        let mut clients = self.clients.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        clients.retain(|client| !client.tx.is_closed());
        let Some(client) = clients.iter().find(|client| client.id == client_id) else {
            return false;
        };
        if !client.snapshot_pending.load(Ordering::Relaxed) {
            return false;
        }
        let tx = client.tx.clone();
        let (cols, rows) = *self.size.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (scrollback_chunks, snapshot) = self.take_snapshot();
        let complete = Self::enqueue_snapshot_replay(&tx, cols, rows, scrollback_chunks, snapshot);
        if let Some(client) = clients.iter().find(|client| client.id == client_id) {
            client.snapshot_pending.store(false, Ordering::Relaxed);
        }
        if !complete {
            tracing::warn!(
                "snapshot recovery: replay enqueue incomplete for client={client_id} ({cols}x{rows}); pending cleared"
            );
        }
        true
    }

    /// Arm a one-shot watchdog for a freshly attached client. If the client has
    /// not completed the fit-then-snapshot handshake within
    /// [`SNAPSHOT_WATCHDOG_MS`], send a recovery snapshot at the current size
    /// and clear `snapshot_pending` instead of dropping live output forever.
    pub fn spawn_snapshot_watchdog(session: Arc<Self>, client_id: u64, pane_id: String) {
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(SNAPSHOT_WATCHDOG_MS)).await;
            if session.recover_snapshot_if_pending(client_id) {
                tracing::warn!(
                    pane = %pane_id,
                    client_id,
                    timeout_ms = SNAPSHOT_WATCHDOG_MS,
                    "snapshot watchdog: client still pending; sent recovery snapshot"
                );
            }
        });
    }
}
