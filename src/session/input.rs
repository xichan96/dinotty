//! Input writes to the PTY/SSH backend and the input channel hand-off.

use super::{debug_assert_lifecycle_free, Session, SessionBackend, SshCmd};
use std::io::Write;
use tokio::sync::mpsc;

impl Session {
    /// 同步写入输入数据（仅支持 Local backend）
    /// 用于现有的同步调用点，SSH backend 应使用 `write_input_async`
    ///
    /// # Errors
    /// Returns an error if the backend lock is held or the write fails.
    pub fn write_input_sync(&self, data: &[u8]) -> Result<(), String> {
        debug_assert_lifecycle_free("write_input_sync");
        let Ok(mut backend) = self.backend.try_lock() else {
            return Err("backend lock held".into());
        };
        Self::write_input_locked(&mut backend, data)
    }

    /// Write input while waiting for the backend lock from a blocking thread.
    ///
    /// Callers MUST be inside `tokio::task::spawn_blocking` (or otherwise off-runtime), because
    /// `blocking_lock` panics when called on a Tokio worker thread. Waiting is intentional: a
    /// superseded connection's writer may wait and write its already-dequeued batch slightly late
    /// instead of failing fast.
    ///
    /// # Errors
    /// Returns an error if the backend is not local or the write fails.
    pub fn write_input_blocking(&self, data: &[u8]) -> Result<(), String> {
        let mut backend = self.backend.blocking_lock();
        Self::write_input_locked(&mut backend, data)
    }

    fn write_input_locked(backend: &mut SessionBackend, data: &[u8]) -> Result<(), String> {
        match &mut *backend {
            SessionBackend::Local { writer, .. } => {
                writer.write_all(data).map_err(|e| e.to_string())?;
                writer.flush().map_err(|e| e.to_string())?;
                Ok(())
            }
            SessionBackend::Ssh => Err("use write_input_async for SSH sessions".into()),
            SessionBackend::Exited => Err("session exited".into()),
        }
    }

    /// 异步写入输入数据到后端
    ///
    /// # Errors
    /// Returns an error if the write operation fails.
    pub async fn write_input_async(&self, data: &[u8]) -> Result<(), String> {
        // SSH: send input to reader task (owns the channel)
        if self.is_ssh() {
            if let Some(tx) =
                self.ssh_cmd_tx.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_ref()
            {
                tx.send(SshCmd::Input(data.to_vec()))
                    .map_err(|_| "SSH cmd channel closed".to_string())?;
                return Ok(());
            }
            return Err("SSH session not initialized".into());
        }
        let mut backend = self.backend.lock().await;
        match &mut *backend {
            SessionBackend::Local { writer, .. } => {
                writer.write_all(data).map_err(|e| e.to_string())?;
                writer.flush().map_err(|e| e.to_string())?;
            }
            SessionBackend::Ssh => {}
            SessionBackend::Exited => return Err("session exited".into()),
        }
        Ok(())
    }

    /// Replace the input channel, closing the old one (if any) so the previous
    /// PTY write task exits. Returns the new receiver for the caller to spawn
    /// a write task on.
    pub fn replace_input_channel(&self) -> mpsc::UnboundedReceiver<String> {
        let (tx, rx) = mpsc::unbounded_channel();
        let old =
            self.input_tx.lock().unwrap_or_else(std::sync::PoisonError::into_inner).replace(tx);
        drop(old); // close old sender -> old write task's recv() returns None
        rx
    }
}
