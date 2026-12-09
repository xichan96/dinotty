//! Client registration, broadcast, and DEC 2026 synchronized output.

use super::{
    debug_assert_lifecycle_free, ClientEndpoint, Session, SessionClientEvent, SyncState,
    FLUSH_CHUNK_SIZE, SYNC_BUFFER_LIMIT,
};
use std::sync::atomic::Ordering;
use tokio::sync::mpsc;

impl Session {
    pub fn clear_tauri_client_if(&self, id: u64) {
        let mut tauri_client_id =
            self.tauri_client_id.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if *tauri_client_id == Some(id) {
            *tauri_client_id = None;
        }
    }

    /// Release the Tauri IPC forwarder client, if one is registered, by
    /// dropping its event channel. The PTY and any other clients are left
    /// untouched. Returns true when no clients remain, so the caller can mark
    /// the session detached.
    pub fn release_tauri_client(&self) -> bool {
        let client_id =
            self.tauri_client_id.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
        if let Some(client_id) = client_id {
            self.remove_client(client_id);
        }
        !self.has_clients()
    }

    pub fn add_client(&self) -> (u64, mpsc::Receiver<SessionClientEvent>) {
        debug_assert_lifecycle_free("add_client");
        // Bounded channel with non-blocking try_send: messages are dropped when
        // full rather than blocking the PTY reader. Keeps the shell responsive.
        let (tx, rx) = mpsc::channel(10240);
        let id = self.next_client_id.fetch_add(1, Ordering::Relaxed);
        self.clients.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(
            ClientEndpoint { id, tx, snapshot_pending: std::sync::atomic::AtomicBool::new(true) },
        );
        (id, rx)
    }

    pub fn remove_client(&self, id: u64) {
        self.clients
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .retain(|client| client.id != id);
        // The device that owned the PTY size is gone; the next claim wins.
        let mut owner = self.size_owner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if *owner == Some(id) {
            *owner = None;
        }
    }

    /// Send a chunk to all clients via non-blocking `try_send`.
    /// Channel-full messages are dropped (not the client) to keep the PTY reader
    /// non-blocking. Closed channels are pruned. Clients with `snapshot_pending`
    /// = true are skipped - their Output is captured by the upcoming snapshot
    /// and sending it live would double-paint.
    fn send_chunk_to_clients(clients: &mut Vec<ClientEndpoint>, chunk: &str) {
        clients.retain(|client| !client.tx.is_closed());
        for client in clients.iter() {
            if client.snapshot_pending.load(Ordering::Relaxed) {
                continue;
            }
            if client.tx.try_send(SessionClientEvent::Output(chunk.to_string())).is_err() {
                tracing::debug!(
                    "broadcast: client channel full, dropping chunk ({}B)",
                    chunk.len()
                );
            }
        }
    }

    pub fn broadcast(&self, msg: &str) {
        if self.is_exited() {
            return;
        }
        let mut sync = self.sync.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if sync.active {
            let len = msg.len();
            sync.buffer.push(msg.to_string());
            sync.bytes += len;
            if sync.bytes < SYNC_BUFFER_LIMIT {
                return;
            }
            self.flush_sync_buffer_locked(&mut sync);
            return;
        }
        let mut clients = self.clients.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        Self::send_chunk_to_clients(&mut clients, msg);
    }

    pub fn is_sync_active(&self) -> bool {
        self.sync.lock().unwrap_or_else(std::sync::PoisonError::into_inner).active
    }

    /// Enable or disable synchronized output mode (DEC mode 2026).
    /// When enabling: mark the sync state active, then enqueue `SyncBegin` while
    /// holding the sync guard, so no subsequent Output can overtake it.
    /// When disabling: mark inactive, flush buffered Output, and enqueue
    /// `SyncEnd` while holding the same guard. A concurrent `broadcast()` then
    /// lands after `SyncEnd` in each client's mpsc channel.
    ///
    /// Both transitions are idempotent: DEC 2026 is a mode (set/reset), not a
    /// nesting counter, so a repeated set is a no-op. This matters because the
    /// client-side transaction depth is driven purely by the events we enqueue
    /// here - emitting `SyncBegin` twice for one logical sync (a program that
    /// nests `CSI ?2026h`, or a single `CSI ?2026;2026h` whose params both hit
    /// the performer's `for &p in &ps` loop) would leave the frontend one
    /// unmatched decrement short and wedge the pane against every later write.
    pub fn set_sync_mode(&self, active: bool) {
        let mut sync = self.sync.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if active {
            if sync.active {
                return;
            }
            sync.active = true;
            self.enqueue_control(&SessionClientEvent::SyncBegin);
        } else {
            if !sync.active {
                return;
            }
            sync.active = false;
            self.flush_sync_buffer_locked(&mut sync);
            #[cfg(test)]
            if let Some(hook) = self
                .sync_disable_hook
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take()
            {
                hook();
            }
            self.enqueue_control(&SessionClientEvent::SyncEnd);
        }
    }

    /// Enqueue a control event (SyncBegin/SyncEnd) to all connected clients.
    /// Channel-full events are dropped (not the client), matching
    /// `send_chunk_to_clients`' policy. Closed channels are pruned.
    fn enqueue_control(&self, event: &SessionClientEvent) {
        let mut clients = self.clients.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        clients.retain(|client| !client.tx.is_closed());
        for client in clients.iter() {
            if client.tx.try_send(event.clone()).is_err() {
                tracing::debug!("broadcast: client channel full, dropping control event");
            }
        }
    }

    /// Flush buffered output accumulated during synchronized output mode.
    /// Breaks large payloads into chunks at UTF-8 character boundaries to avoid
    /// freezing the frontend UI thread.
    pub fn flush_sync_buffer(&self) {
        let mut sync = self.sync.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        self.flush_sync_buffer_locked(&mut sync);
    }

    fn flush_sync_buffer_locked(&self, sync: &mut SyncState) {
        let data = std::mem::take(&mut sync.buffer);
        sync.bytes = 0;
        if data.is_empty() {
            return;
        }
        let combined = data.join("");
        let mut clients = self.clients.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut start = 0;
        while start < combined.len() {
            let mut end = (start + FLUSH_CHUNK_SIZE).min(combined.len());
            while end > start && !combined.is_char_boundary(end) {
                end -= 1;
            }
            Self::send_chunk_to_clients(&mut clients, &combined[start..end]);
            start = end;
        }
    }

    pub fn has_clients(&self) -> bool {
        let mut clients = self.clients.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        clients.retain(|client| !client.tx.is_closed());
        !clients.is_empty()
    }
}
