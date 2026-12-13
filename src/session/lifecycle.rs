//! Session status, backend teardown, and exit notification.

use super::{
    debug_assert_lifecycle_free, ledger, Session, SessionBackend, SessionClientEvent,
    SessionStatus, SshCmd,
};
use std::sync::atomic::Ordering;
use tracing::info;

impl Session {
    /// Publish status without ever co-holding the manager lifecycle lock.
    /// Connected is mirrored before the status value becomes visible; Detached
    /// clears the mirror only after the status value is committed.
    pub fn set_status(&self, status: SessionStatus) {
        debug_assert_lifecycle_free("set_status");
        let mut current = self.status.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        match status {
            SessionStatus::Connected => {
                self.is_connected.store(true, Ordering::Release);
                *current = SessionStatus::Connected;
            }
            SessionStatus::Detached { since } => {
                *current = SessionStatus::Detached { since };
                self.is_connected.store(false, Ordering::Release);
            }
        }
    }

    #[must_use]
    pub fn is_connected(&self) -> bool {
        self.is_connected.load(Ordering::Acquire)
    }

    /// Revert a failed attach publication after lifecycle membership validation.
    pub fn mark_failed_attach(&self) {
        self.set_status(SessionStatus::Detached { since: std::time::Instant::now() });
        self.mark_exited();
    }

    /// Explicitly kill the child process. Safe to call multiple times (idempotent).
    /// After this, the PTY reader task's `reader.read()` will return Err/Ok(0),
    /// causing it to exit and drop its `Arc<Session>`, which triggers `Drop`.
    pub fn kill_child(&self) {
        self.kill_backend_sync();
    }

    /// Kill the backend and confirm that it terminated without waiting indefinitely.
    ///
    /// Returns `false` when the backend lock is held or termination cannot be
    /// confirmed within the bounded polling window.
    pub fn kill_child_and_confirm(&self) -> bool {
        let Ok(mut backend) = self.backend.try_lock() else {
            return false;
        };

        let confirmed = match &mut *backend {
            SessionBackend::Local { child, .. } => {
                #[cfg(unix)]
                if let Some(pid) = child.process_id() {
                    #[allow(clippy::cast_possible_wrap)]
                    let process_group = pid as i32;
                    unsafe {
                        libc::killpg(process_group, libc::SIGTERM);
                    }
                    std::thread::sleep(std::time::Duration::from_millis(50));
                    unsafe {
                        libc::killpg(process_group, libc::SIGKILL);
                    }
                }
                let _ = child.kill();

                let deadline = std::time::Instant::now() + std::time::Duration::from_millis(250);
                loop {
                    match child.try_wait() {
                        Ok(Some(_)) => break true,
                        Ok(None) if std::time::Instant::now() < deadline => {
                            std::thread::sleep(std::time::Duration::from_millis(10));
                        }
                        Ok(None) | Err(_) => break false,
                    }
                }
            }
            SessionBackend::Ssh => self
                .ssh_cmd_tx
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .as_ref()
                .is_some_and(|tx| tx.send(SshCmd::Close).is_ok()),
            SessionBackend::Exited => true,
        };

        if confirmed {
            *backend = SessionBackend::Exited;
        }
        confirmed
    }

    /// Confirm a naturally-ended backend before its crash-recovery entry is removed.
    /// Uncertainty is deliberately reported as false so boot recovery retains it.
    pub fn natural_exit_confirmed(&self, pane_id: &str) -> bool {
        let Ok(mut backend) = self.backend.try_lock() else {
            return false;
        };
        match &mut *backend {
            SessionBackend::Local { child, .. } => match child.try_wait() {
                Ok(Some(_)) => ledger::termination_confirmed(pane_id),
                Ok(None) | Err(_) => false,
            },
            SessionBackend::Ssh | SessionBackend::Exited => ledger::termination_confirmed(pane_id),
        }
    }

    /// 同步清理后端（用于 `kill_child` 和 Drop）
    pub(super) fn kill_backend_sync(&self) {
        let Ok(mut backend) = self.backend.try_lock() else {
            // 锁被持有（SSH async 操作中），跳过同步清理
            // SSH reader task 会在连接关闭时自行清理
            return;
        };
        // Move all backend resources out before waiting for the child. In particular,
        // dropping the PTY master wakes a ConPTY reader that can remain blocked after exit.
        let previous = std::mem::replace(&mut *backend, SessionBackend::Exited);
        match previous {
            SessionBackend::Local { writer, master, mut child } => {
                let pid = child.process_id();
                #[cfg(unix)]
                if let Some(pid) = pid {
                    #[allow(clippy::cast_possible_wrap)]
                    let process_group = pid as i32;
                    unsafe {
                        libc::killpg(process_group, libc::SIGTERM);
                    }
                    std::thread::sleep(std::time::Duration::from_millis(50));
                    unsafe {
                        libc::killpg(process_group, libc::SIGKILL);
                    }
                }
                let _ = child.kill();
                drop(writer);
                drop(master);
                let _ = child.wait();
                self.mark_exited();
                info!("Session child killed: pid={:?}", pid);
            }
            SessionBackend::Ssh => {
                // SSH channel is owned by the reader task; signal it to close
                if let Some(tx) = self
                    .ssh_cmd_tx
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .as_ref()
                {
                    let _ = tx.send(SshCmd::Close);
                }
                self.mark_exited();
                info!("SSH session marked as exited");
            }
            SessionBackend::Exited => {}
        }
    }

    /// 异步清理 SSH channel
    pub fn kill_backend_async(&self) {
        if let Some(tx) =
            self.ssh_cmd_tx.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_ref()
        {
            let _ = tx.send(SshCmd::Close);
            self.mark_exited();
            info!("SSH close command sent");
        }
    }

    /// 是否为 SSH 会话
    pub fn is_ssh(&self) -> bool {
        self.ssh_params.is_some()
    }

    /// Check if the child process has exited.
    pub fn is_exited(&self) -> bool {
        *self.exited.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Mark the session as exited.
    pub fn mark_exited(&self) {
        *self.exited.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = true;
    }

    /// Mark the session exited and notify all connected clients.
    ///
    /// The exited transition is notification/backend state only. It is not a
    /// cleanup winner claim; `SessionManager::close_session` owns that claim.
    pub fn notify_exit_and_mark_exited(&self, pane_id: &str, exit_code: Option<i32>) -> bool {
        let newly_exited = {
            let mut exited = self.exited.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let newly_exited = !*exited;
            *exited = true;
            newly_exited
        };
        let mut clients = self.clients.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        clients.retain(|client| !client.tx.is_closed());
        for client in clients.iter() {
            if client
                .tx
                .try_send(SessionClientEvent::SessionExit {
                    pane_id: pane_id.to_string(),
                    exit_code,
                })
                .is_err()
            {
                tracing::debug!("broadcast: client channel full, dropping session_exit");
            }
        }
        newly_exited
    }
}
