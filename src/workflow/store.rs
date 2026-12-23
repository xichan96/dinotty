//! File-backed workflow run storage.
//!
//! Each run lives at `<config>/workflows/<run_id>.json`; writes are atomic
//! (`NamedTempFile` + `persist`) so a crash cannot leave a partial manifest.
//! The caller (handlers) serializes mutations with the process-wide workflow
//! lock.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::types::WorkflowRun;

#[derive(Clone, Debug)]
pub struct WorkflowStore {
    base_dir: PathBuf,
}

impl Default for WorkflowStore {
    fn default() -> Self {
        Self::new()
    }
}

impl WorkflowStore {
    #[must_use]
    pub fn new() -> Self {
        Self { base_dir: crate::settings::config_dir().join("workflows") }
    }

    #[cfg(test)]
    #[must_use]
    pub fn new_with_base(base_dir: PathBuf) -> Self {
        Self { base_dir }
    }

    fn run_path(&self, run_id: &str) -> PathBuf {
        self.base_dir.join(format!("{run_id}.json"))
    }

    /// Validate a run id before joining it into a path.
    fn is_safe_run_id(run_id: &str) -> bool {
        !run_id.is_empty()
            && run_id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    }

    /// Atomically write `value` to `path` via a temp file in the same directory.
    fn atomic_write(path: &Path, value: &Value) -> Result<(), String> {
        let Some(dir) = path.parent() else {
            return Err("workflow path has no parent".into());
        };
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let bytes = serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
        tmp.write_all(&bytes).map_err(|e| e.to_string())?;
        tmp.flush().map_err(|e| e.to_string())?;
        tmp.persist(path).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// # Errors
    /// Returns an error for an unsafe id or filesystem/serialization failure.
    pub fn save(&self, run: &WorkflowRun) -> Result<(), String> {
        if !Self::is_safe_run_id(&run.run_id) {
            return Err(format!("invalid run id: {}", run.run_id));
        }
        let value = serde_json::to_value(run).map_err(|e| e.to_string())?;
        Self::atomic_write(&self.run_path(&run.run_id), &value)
    }

    /// Delete a run manifest. `Ok(false)` when it does not exist.
    ///
    /// # Errors
    /// Returns an error for an unsafe id or filesystem failure.
    pub fn delete(&self, run_id: &str) -> Result<bool, String> {
        if !Self::is_safe_run_id(run_id) {
            return Err(format!("invalid run id: {run_id}"));
        }
        match std::fs::remove_file(self.run_path(run_id)) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error.to_string()),
        }
    }

    /// Load a run. `Ok(None)` when the file does not exist.
    ///
    /// # Errors
    /// Returns an error for an unsafe id, I/O failure, or corrupt JSON.
    pub fn load(&self, run_id: &str) -> Result<Option<WorkflowRun>, String> {
        if !Self::is_safe_run_id(run_id) {
            return Err(format!("invalid run id: {run_id}"));
        }
        match std::fs::read(self.run_path(run_id)) {
            Ok(bytes) => {
                let run = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                Ok(Some(run))
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.to_string()),
        }
    }

    /// All readable runs in this store; corrupt files are skipped.
    #[must_use]
    pub fn list(&self) -> Vec<WorkflowRun> {
        let Ok(entries) = std::fs::read_dir(&self.base_dir) else {
            return Vec::new();
        };
        let mut runs = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let Ok(bytes) = std::fs::read(&path) else { continue };
            let Ok(run) = serde_json::from_slice::<WorkflowRun>(&bytes) else { continue };
            runs.push(run);
        }
        runs
    }

    /// Find the most recently updated run whose manager pane matches `pane_id`.
    #[must_use]
    pub fn find_by_manager_pane(&self, pane_id: &str) -> Option<WorkflowRun> {
        self.list()
            .into_iter()
            .filter(|run| run.manager.pane_id == pane_id)
            .max_by(|a, b| a.updated_at.cmp(&b.updated_at))
    }
}
