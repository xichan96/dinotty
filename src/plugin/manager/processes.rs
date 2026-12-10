use crate::plugin::types::{ProcessControl, ProcessLifecycleScope, ProcessState};

use super::PluginManager;

impl PluginManager {
    /// # Errors
    /// Returns an error if any managed process does not stop before its bounded deadline.
    pub async fn kill_plugin_processes(&self, plugin_id: &str) -> Result<(), String> {
        self.kill_plugin_processes_with_scope(plugin_id, None).await
    }

    /// # Errors
    /// Returns an error if a matching managed process does not stop before its bounded deadline.
    pub async fn kill_plugin_processes_with_scope(
        &self,
        plugin_id: &str,
        scope: Option<ProcessLifecycleScope>,
    ) -> Result<(), String> {
        let Some(proc_map) = self.processes.get(plugin_id) else {
            return Ok(());
        };
        let processes: Vec<_> = proc_map
            .iter()
            .filter(|entry| scope.is_none_or(|scope| entry.scope == scope))
            .map(|entry| (entry.key().clone(), entry.control.clone(), entry.stop_timeout))
            .collect();
        drop(proc_map);

        let mut waiters = Vec::with_capacity(processes.len());
        let mut failed = Vec::new();
        for (process_id, control, stop_timeout) in processes {
            let (finished, wait) = tokio::sync::oneshot::channel();
            match control.try_send(ProcessControl::Stop { finished }) {
                Ok(()) => waiters.push((process_id, stop_timeout, wait)),
                Err(tokio::sync::mpsc::error::TrySendError::Closed(_)) => {
                    if let Some(proc_map) = self.processes.get(plugin_id) {
                        proc_map.remove(&process_id);
                    }
                }
                Err(tokio::sync::mpsc::error::TrySendError::Full(_)) => {
                    failed.push(process_id);
                }
            }
        }

        let results = futures_util::future::join_all(waiters.into_iter().map(
            |(process_id, stop_timeout, wait)| async move {
                (process_id, tokio::time::timeout(stop_timeout, wait).await)
            },
        ))
        .await;
        for (process_id, result) in results {
            let already_stopped = self.processes.get(plugin_id).is_none_or(|proc_map| {
                proc_map
                    .get(&process_id)
                    .is_none_or(|entry| matches!(&entry.info.state, ProcessState::Exited))
            });
            if matches!(result, Ok(Ok(()))) || already_stopped {
                if let Some(proc_map) = self.processes.get(plugin_id) {
                    proc_map.remove(&process_id);
                }
            } else {
                tracing::error!(
                    plugin_id,
                    process_id,
                    "failed to stop managed plugin process before its deadline"
                );
                failed.push(process_id);
            }
        }
        if failed.is_empty() {
            Ok(())
        } else {
            Err(format!("failed to stop plugin processes: {}", failed.join(", ")))
        }
    }

    pub async fn shutdown_all(&self) {
        let plugin_ids: Vec<String> =
            self.processes.iter().map(|entry| entry.key().clone()).collect();
        let results = futures_util::future::join_all(
            plugin_ids.iter().map(|plugin_id| self.kill_plugin_processes(plugin_id)),
        )
        .await;
        for (plugin_id, result) in plugin_ids.iter().zip(results) {
            if let Err(error) = result {
                tracing::error!(plugin_id, error, "failed to stop plugin during host shutdown");
            }
        }
    }

    pub fn request_shutdown_all(&self) {
        for plugin in &self.processes {
            for process in plugin.value() {
                let (finished, _wait) = tokio::sync::oneshot::channel();
                let _ = process.control.try_send(ProcessControl::Stop { finished });
            }
        }
    }
}
