//! PTY size ownership, explicit claims, and debounced resizes.

use super::{
    debug_assert_lifecycle_free, ResizeOutcome, Session, SessionBackend, SessionClientEvent, SshCmd,
};

impl Session {
    /// Resize the PTY and virtual screen from a blocking thread.
    ///
    /// Unlike the old `try_lock` version, this waits for the backend lock
    /// instead of silently skipping the PTY resize while still updating `size`
    /// and the virtual screen. A skipped PTY resize would leave the PTY, the
    /// server screen, and every client's grid disagreeing indefinitely.
    ///
    /// Callers MUST be inside `tokio::task::spawn_blocking` (or otherwise off
    /// the async runtime), because `blocking_lock` panics on a Tokio worker.
    ///
    /// # Errors
    /// Returns an error if the PTY/SSH resize fails. On error, `size` and the
    /// virtual screen are left untouched.
    pub(crate) fn resize_blocking(&self, cols: u16, rows: u16) -> Result<ResizeOutcome, String> {
        debug_assert_lifecycle_free("resize_blocking");
        if self.is_exited() {
            return Ok(ResizeOutcome::Skipped);
        }
        if self.is_ssh() {
            let tx = self.ssh_cmd_tx.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(tx) = tx.as_ref() else {
                return Err("SSH cmd channel closed".into());
            };
            tx.send(SshCmd::Resize(cols, rows))
                .map_err(|_| "SSH cmd channel closed".to_string())?;
        } else {
            let mut backend = self.backend.blocking_lock();
            if let SessionBackend::Local { master, .. } = &mut *backend {
                use portable_pty::PtySize;
                master
                    .resize(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 })
                    .map_err(|e| e.to_string())?;
            }
        }
        // Only publish derived state once the backend accepted the resize.
        *self.size.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = (cols, rows);
        self.screen
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .resize(cols as usize, rows as usize);
        Ok(ResizeOutcome::Applied)
    }

    /// Current PTY-size owner, if any.
    #[must_use]
    pub fn size_owner_id(&self) -> Option<u64> {
        *self.size_owner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Tell every client except `origin_id` that the PTY size is now (cols, rows).
    pub(super) fn broadcast_resize_to_peers(&self, origin_id: u64, cols: u16, rows: u16) {
        let mut clients = self.clients.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        clients.retain(|client| !client.tx.is_closed());
        for client in clients.iter().filter(|client| client.id != origin_id) {
            if client.tx.try_send(SessionClientEvent::Resize { cols, rows }).is_err() {
                tracing::debug!("broadcast: client channel full, dropping resize {cols}x{rows}");
            }
        }
    }

    /// Explicit ownership claim from user input/focus/tap. The claim always
    /// wins (that is the product rule: the device being used gets its native
    /// size), then the PTY is resized and the old owner is told to follow.
    ///
    /// # Errors
    /// Returns an error if the PTY/SSH resize fails. Ownership is reverted to
    /// the previous client in that case.
    pub async fn claim_and_resize(
        &self,
        client_id: u64,
        cols: u16,
        rows: u16,
    ) -> Result<(), String> {
        if self.is_exited() {
            return Ok(());
        }
        if cols < 2 || rows < 2 {
            return Err("invalid resize dimensions".into());
        }
        // Serialize with debounced resizes and snapshot handshakes so a stale
        // resize cannot overwrite this claim after it was accepted.
        let _resize_gate = self.resize_gate.lock().await;
        let current = *self.size.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        tracing::debug!("claim: client={client_id} requested={cols}x{rows} current={current:?}");
        if current == (cols, rows) {
            // The PTY already has this size. Do not resize. If ownership moved,
            // still tell the peers: a stale owner must drop `_isOwner` and claim
            // again on its next gesture. Repeated claims by the same owner stay
            // silent, so this cannot become a claim/reclaim loop.
            let previous = {
                let mut owner =
                    self.size_owner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                owner.replace(client_id)
            };
            if previous != Some(client_id) {
                self.broadcast_resize_to_peers(client_id, cols, rows);
                tracing::debug!(
                    "claim same-size ownership transfer: client={client_id} {cols}x{rows} previous={previous:?}"
                );
            }
            return Ok(());
        }
        let previous = {
            let mut owner =
                self.size_owner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            owner.replace(client_id)
        };
        if self.is_sync_active() {
            self.set_sync_mode(false);
        }
        if let Err(e) = self.resize_async(cols, rows).await {
            let mut owner =
                self.size_owner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if *owner == Some(client_id) {
                *owner = previous;
            }
            return Err(e);
        }
        self.broadcast_resize_to_peers(client_id, cols, rows);
        tracing::debug!("claim applied: client={client_id} {cols}x{rows}");
        Ok(())
    }

    /// 异步 resize，支持 SSH channel
    ///
    /// # Errors
    /// Returns an error if the resize operation fails.
    pub async fn resize_async(&self, cols: u16, rows: u16) -> Result<(), String> {
        if self.is_exited() {
            return Ok(());
        }
        // SSH: send resize command to reader task (owns the channel)
        if self.is_ssh() {
            if let Some(tx) =
                self.ssh_cmd_tx.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_ref()
            {
                tracing::info!("resize_async: queued SSH resize {cols}x{rows}");
                let _ = tx.send(SshCmd::Resize(cols, rows));
            } else {
                tracing::info!("resize_async: SSH cmd channel is gone, {cols}x{rows} not sent");
            }
        } else {
            let mut backend = self.backend.lock().await;
            match &mut *backend {
                SessionBackend::Local { master, .. } => {
                    use portable_pty::PtySize;
                    master
                        .resize(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 })
                        .map_err(|e| e.to_string())?;
                }
                SessionBackend::Ssh | SessionBackend::Exited => {}
            }
        }
        *self.size.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = (cols, rows);
        self.screen
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .resize(cols as usize, rows as usize);
        Ok(())
    }

    /// Debounced resize: coalesces rapid calls (e.g. window drag) and applies
    /// the latest size after a 25ms quiet period. Ensures the final resize is
    /// always applied even if no further calls arrive.
    pub fn resize_debounced(&self, origin_id: u64, cols: u16, rows: u16) {
        tracing::debug!("resize_debounced: {cols}x{rows}");
        let _ = self.resize_tx.send(Some((origin_id, cols, rows)));
    }

    pub fn apply_and_broadcast_resize(&self, origin_id: u64, cols: u16, rows: u16) {
        debug_assert_lifecycle_free("apply_and_broadcast_resize");
        // Called from the PTY/SSH debounce task's blocking thread. Serialize
        // with explicit claims and snapshot handshakes so a stale debounced
        // resize cannot overwrite a claim that landed in the meantime.
        let _resize_gate = self.resize_gate.blocking_lock();
        {
            let mut clients =
                self.clients.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            clients.retain(|client| !client.tx.is_closed());
            if !clients.iter().any(|client| client.id == origin_id) {
                return;
            }
        }
        // A non-owner may not change the PTY size. Tell it the owner's size so
        // it can follow instead of drifting.
        let owner = *self.size_owner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(owner_id) = owner {
            if owner_id != origin_id {
                let (current_cols, current_rows) =
                    *self.size.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                let mut clients =
                    self.clients.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                clients.retain(|client| !client.tx.is_closed());
                if let Some(client) = clients.iter().find(|client| client.id == origin_id) {
                    let _ = client.tx.try_send(SessionClientEvent::Resize {
                        cols: current_cols,
                        rows: current_rows,
                    });
                }
                tracing::debug!(
                    "apply_and_broadcast_resize: rejected non-owner resize {cols}x{rows}, origin={origin_id}, owner={owner_id}"
                );
                return;
            }
        }
        // Identical size: no PTY work and no broadcast. Re-broadcasting the
        // same size makes a peer follow and can trigger a claim/reclaim loop.
        let current = *self.size.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if current == (cols, rows) {
            if owner.is_none() {
                *self.size_owner.lock().unwrap_or_else(std::sync::PoisonError::into_inner) =
                    Some(origin_id);
            }
            tracing::debug!("apply_and_broadcast_resize: no-op {cols}x{rows}, origin={origin_id}");
            return;
        }
        // ghostty pattern (src/terminal/c/terminal.zig:483-485): resize breaks
        // synchronized output mode. The DEC 2026 spec explicitly allows the
        // terminal to end sync mode on resize, and doing so prevents the
        // buffer-stuck bug where a PTY that goes silent mid-sync (e.g. Claude
        // Code waiting on an API response during a window resize) leaves
        // synchronized output active forever and the client sees a frozen screen.
        //
        // We flush BEFORE resizing so clients receive the pre-resize buffered
        // output at the old dimensions, then the resize event, then
        // post-resize output at the new dimensions - coherent ordering.
        if self.is_sync_active() {
            tracing::debug!("apply_and_broadcast_resize: breaking sync mode for resize, pane=?");
            self.set_sync_mode(false);
        }
        match self.resize_blocking(cols, rows) {
            Ok(ResizeOutcome::Applied) => {}
            Ok(ResizeOutcome::Skipped) => {
                tracing::debug!(
                    "apply_and_broadcast_resize: skipped {cols}x{rows} (session exited), origin={origin_id}"
                );
                return;
            }
            Err(e) => {
                tracing::warn!(
                    "apply_and_broadcast_resize: PTY resize {cols}x{rows} failed, origin={origin_id}: {e}"
                );
                return;
            }
        }
        // The first client to resize a fresh pane becomes its size owner.
        if owner.is_none() {
            *self.size_owner.lock().unwrap_or_else(std::sync::PoisonError::into_inner) =
                Some(origin_id);
        }
        tracing::debug!("resize applied: origin={origin_id} {cols}x{rows}");
        self.broadcast_resize_to_peers(origin_id, cols, rows);
    }
}
