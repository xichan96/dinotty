use dashmap::DashMap;
use semver::Version;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};

use super::types::{HostTarget, ManagedProcess, PluginInfo};

mod install;
mod processes;
mod scan;

#[cfg(test)]
pub(super) use scan::collect_affected_plugin_ids;

// ─── PluginManager ──────────────────────────────────────────────────────────

pub const HOST_VERSION: &str = env!("CARGO_PKG_VERSION");

fn now_unix_seconds() -> Option<u64> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|duration| duration.as_secs())
}

/// Whether an installed plugin version should block a seed update.
/// Unknown installed versions (unparseable) conservatively win: never clobber.
fn installed_version_not_older(installed: &str, seed: &str) -> bool {
    match (Version::parse(installed), Version::parse(seed)) {
        (Ok(installed), Ok(seed)) => installed >= seed,
        _ => true,
    }
}

/// Plugin ids owned by the app itself (bundled seed). The generic user-initiated
/// channels — upload, folder, git — must not be able to create or replace them,
/// or a third-party archive could impersonate the trusted bundled keyboard
/// (keyboard-plugin-design.md 风险表). The seed mechanism (compiled into the
/// binary) is the only sanctioned writer; a future signed marketplace source
/// becomes the sanctioned update channel.
pub(crate) const RESERVED_PLUGIN_IDS: &[&str] = &["builtin-keyboard", "agent-workflow-sequence"];

fn reject_reserved_plugin_id(id: &str) -> Result<(), String> {
    if RESERVED_PLUGIN_IDS.contains(&id) {
        return Err(format!(
            "plugin id '{id}' is managed by the app and cannot be installed or updated through this channel"
        ));
    }
    Ok(())
}

pub struct PluginManager {
    pub plugin_dir: PathBuf,
    pub data_dir: PathBuf,
    pub registry: DashMap<String, PluginInfo>,
    pub processes: DashMap<String, DashMap<String, ManagedProcess>>,
    pub operation_locks: DashMap<String, Weak<tokio::sync::RwLock<()>>>,
    pub host_target: Option<HostTarget>,
    pub host_origin: String,
    pub host_version: String,
    pub host_mode: String,
}

pub type PluginManagerState = Arc<PluginManager>;

fn instance_root(home: &Path, suffix: &str) -> PathBuf {
    home.join(format!(".dinotty{suffix}"))
}

impl PluginManager {
    #[must_use]
    pub fn new(host_origin: String, host_mode: String) -> Self {
        let home = dirs::home_dir().unwrap_or_default();
        let root = instance_root(&home, &crate::settings::instance_suffix());
        let plugin_dir = root.join("plugins");
        let data_dir = root.join("plugin-data");
        tracing::info!(plugin_dir = %plugin_dir.display(), "Resolved plugin directory");
        Self {
            plugin_dir,
            data_dir,
            registry: DashMap::new(),
            processes: DashMap::new(),
            operation_locks: DashMap::new(),
            host_target: HostTarget::current(),
            host_origin,
            host_version: HOST_VERSION.into(),
            host_mode,
        }
    }

    #[must_use]
    pub fn operation_lock(&self, plugin_id: &str) -> Arc<tokio::sync::RwLock<()>> {
        self.operation_locks.retain(|_, lock| lock.strong_count() > 0);
        let mut entry = self.operation_locks.entry(plugin_id.to_string()).or_default();
        if let Some(lock) = entry.upgrade() {
            return lock;
        }
        let lock = Arc::new(tokio::sync::RwLock::new(()));
        *entry = Arc::downgrade(&lock);
        lock
    }
}

#[cfg(test)]
#[path = "manager_tests.rs"]
mod tests;
