use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use crate::platform::fs as platform_fs;
use crate::plugin::helpers::{
    resolve_binary, set_executable, validate_manifest, validate_min_app_version,
};
use crate::plugin::types::{PluginInfo, PluginManifest, PluginStateValue};
use crate::session::SessionManager;

use super::{installed_version_not_older, now_unix_seconds, PluginManager};

/// Seed plugin ids that were renamed or removed in a later release. Older
/// installs may still carry these under `~/.dinotty/plugins/<id>` (and its
/// data dir); startup cleanup removes them so the plugin list never shows the
/// stale identity next to the current seed plugin.
const RETIRED_SEED_PLUGIN_IDS: &[&str] = &["agent-workflow-sequence"];

#[cfg(test)]
use crate::plugin::helpers::copy_plugin_dir;

pub(in crate::plugin) fn collect_affected_plugin_ids(
    plugin_dir: &std::path::Path,
    staging_dir: &std::path::Path,
    event: &notify::Event,
    affected_ids: &mut HashSet<String>,
) -> bool {
    if event.paths.is_empty() {
        return true;
    }

    let mut needs_full_reload = false;
    for path in &event.paths {
        if path.starts_with(staging_dir) {
            continue;
        }
        let Ok(relative) = path.strip_prefix(plugin_dir) else {
            needs_full_reload = true;
            continue;
        };
        let Some(std::path::Component::Normal(first)) = relative.components().next() else {
            needs_full_reload = true;
            continue;
        };
        let Some(plugin_id) = first.to_str() else {
            needs_full_reload = true;
            continue;
        };
        if !plugin_id.starts_with('.') {
            affected_ids.insert(plugin_id.to_string());
        }
    }
    needs_full_reload
}

impl PluginManager {
    /// # Errors
    /// Returns an error when the host target or selected entry is unsupported or unsafe.
    pub fn resolve_plugin_binary(
        &self,
        plugin_id: &str,
        manifest: &PluginManifest,
    ) -> Result<PathBuf, String> {
        let target = self
            .host_target
            .ok_or_else(|| "native plugins are unsupported on this host target".to_string())?;
        let bin = manifest.bin.as_ref().ok_or_else(|| "plugin has no CLI bin".to_string())?;
        resolve_binary(&self.plugin_dir.join(plugin_id), bin, target)
    }

    pub(in crate::plugin) fn validate_for_host(
        &self,
        manifest: &PluginManifest,
    ) -> Result<(), String> {
        validate_manifest(manifest)?;
        validate_min_app_version(manifest, &self.host_version)
    }

    pub(in crate::plugin) fn prepare_binary(
        &self,
        plugin_root: &std::path::Path,
        manifest: &PluginManifest,
    ) -> Result<(), String> {
        if let Some(bin) = &manifest.bin {
            let target = self
                .host_target
                .ok_or_else(|| "native plugins are unsupported on this host target".to_string())?;
            let path = resolve_binary(plugin_root, bin, target)?;
            set_executable(&path)?;
        }
        Ok(())
    }

    pub fn scan(&self) {
        if !self.plugin_dir.exists() {
            return;
        }
        let Ok(entries) = std::fs::read_dir(&self.plugin_dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();

            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }

            // Skip broken symlinks
            if path.is_symlink() && !path.exists() {
                tracing::warn!("Removing broken symlink: {:?}", path);
                let _ = platform_fs::remove_symlink_or_file(&path);
                continue;
            }

            if !path.is_dir() {
                continue;
            }
            let manifest_path = path.join("plugin.json");
            if let Ok(content) = std::fs::read_to_string(&manifest_path) {
                if let Ok(manifest) = serde_json::from_str::<PluginManifest>(&content) {
                    if manifest.id != entry.file_name().to_string_lossy() {
                        continue;
                    }
                    let install_date = entry
                        .metadata()
                        .ok()
                        .and_then(|m| m.modified().ok())
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_secs());
                    let is_dev_link = entry.path().is_symlink();
                    let validation_error = self.validate_for_host(&manifest).err().or_else(|| {
                        manifest
                            .bin
                            .as_ref()
                            .and_then(|_| self.prepare_binary(&path, &manifest).err())
                    });
                    self.registry.insert(
                        manifest.id.clone(),
                        PluginInfo {
                            manifest,
                            install_date,
                            state: if validation_error.is_some() {
                                PluginStateValue::Error
                            } else {
                                PluginStateValue::Active
                            },
                            error: validation_error,
                            is_dev_link,
                        },
                    );
                }
            }
        }
    }

    /// Ensure every bundled seed plugin under `seed/<plugin-id>/` is installed
    /// and up to date. No-op when no seed directory is embedded (dev checkout
    /// without built seeds) or when the installed version is not older.
    ///
    /// # Errors
    /// Returns `Err` if a seed directory is invalid or cannot be installed.
    pub async fn ensure_seed(&self) -> Result<(), String> {
        std::fs::create_dir_all(&self.plugin_dir).map_err(|e| e.to_string())?;
        self.remove_retired_seed_plugins().await;

        let mut plugins: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for file in crate::seed::SeedAssets::iter() {
            let file = file.as_ref();
            let Some((plugin_id, rest)) = file.split_once('/') else {
                continue;
            };
            if plugin_id.starts_with('.') || rest.is_empty() {
                continue;
            }
            plugins.entry(plugin_id.to_string()).or_default().push(file.to_string());
        }

        for (plugin_id, files) in plugins {
            let tmp = self.staging_dir("seed-")?;
            let staged = tmp.path();
            for file in files {
                let rest = file.split_once('/').map_or("", |(_, rest)| rest);
                let path = staged.join(rest);
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                let content = crate::seed::SeedAssets::get(&file)
                    .ok_or_else(|| format!("failed to read embedded seed file: {file}"))?;
                std::fs::write(&path, content.data).map_err(|e| e.to_string())?;
            }
            if staged.join("plugin.json").is_file() {
                self.install_seed_staged(staged)
                    .await
                    .map_err(|error| format!("seed plugin {plugin_id}: {error}"))?;
            }
        }
        Ok(())
    }

    async fn remove_retired_seed_plugins(&self) {
        for id in RETIRED_SEED_PLUGIN_IDS {
            let plugin_path = self.plugin_dir.join(id);
            let data_path = self.data_dir.join(id);
            if !platform_fs::path_exists_or_symlink(&plugin_path)
                && !data_path.exists()
                && !self.registry.contains_key(*id)
            {
                continue;
            }
            if let Err(error) = self.delete(id, false).await {
                tracing::warn!(plugin_id = %id, %error, "failed to remove retired seed plugin");
            }
        }
    }

    /// Test helper: stage the contents of `src` and install it as the seed.
    #[cfg(test)]
    pub(in crate::plugin) async fn ensure_seed_dir(
        &self,
        src: &std::path::Path,
    ) -> Result<(), String> {
        std::fs::create_dir_all(&self.plugin_dir).map_err(|e| e.to_string())?;
        let tmp = self.staging_dir("seed-")?;
        copy_plugin_dir(src, tmp.path())?;
        self.install_seed_staged(tmp.path()).await
    }

    pub(super) async fn install_seed_staged(&self, staged: &std::path::Path) -> Result<(), String> {
        let manifest: PluginManifest = serde_json::from_str(
            &std::fs::read_to_string(staged.join("plugin.json"))
                .map_err(|_| "plugin.json not found in seed".to_string())?,
        )
        .map_err(|e| format!("invalid seed plugin.json: {e}"))?;
        self.validate_for_host(&manifest)?;

        let operation_lock = self.operation_lock(&manifest.id);
        let _operation = operation_lock.write_owned().await;

        let seed_version = manifest.version.clone();
        let installed = self.registry.get(&manifest.id).map(|info| info.manifest.version.clone());
        if let Some(installed) = installed {
            if installed_version_not_older(&installed, &seed_version) {
                return Ok(()); // already current; the update channel owns the plugin
            }
            // Older installed copy: replace in place with the seed contents.
            self.replace_with_staged(&manifest.id, staged)?;
        } else if platform_fs::path_exists_or_symlink(&self.plugin_dir.join(&manifest.id)) {
            // Directory present but unregistered (corrupt manifest / failed scan):
            // swap it so the next scan registers a healthy plugin.
            let dest = self.plugin_dir.join(&manifest.id);
            platform_fs::remove_plugin_path(&dest)?;
            std::fs::rename(staged, &dest).map_err(|e| e.to_string())?;
        } else {
            std::fs::rename(staged, self.plugin_dir.join(&manifest.id))
                .map_err(|e| e.to_string())?;
        }

        self.registry.insert(
            manifest.id.clone(),
            PluginInfo {
                manifest: manifest.clone(),
                install_date: now_unix_seconds(),
                state: PluginStateValue::Active,
                error: None,
                is_dev_link: false,
            },
        );
        Ok(())
    }

    #[must_use]
    pub fn list(&self) -> Vec<PluginInfo> {
        let mut items: Vec<PluginInfo> = self.registry.iter().map(|r| r.value().clone()).collect();
        items.sort_by_key(|a| a.manifest.name.to_lowercase());
        items
    }

    pub fn watch_changes(self: &Arc<Self>, manager: Arc<SessionManager>) {
        if !self.plugin_dir.exists() {
            return;
        }
        let plugin_dir = self.plugin_dir.clone();
        let staging_dir = plugin_dir.join(".staging");
        let this = Arc::clone(self);

        tokio::spawn(async move {
            use notify::{Config, EventKind, RecommendedWatcher, RecursiveMode, Watcher};

            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();

            let mut watcher = match RecommendedWatcher::new(
                move |res: Result<notify::Event, notify::Error>| {
                    if let Ok(event) = res {
                        let _ = tx.send(event);
                    }
                },
                Config::default().with_poll_interval(Duration::from_secs(1)),
            ) {
                Ok(w) => w,
                Err(e) => {
                    tracing::error!("Failed to create plugin watcher: {}", e);
                    return;
                }
            };

            if let Err(e) = watcher.watch(&plugin_dir, RecursiveMode::Recursive) {
                tracing::error!("Failed to watch plugin dir: {}", e);
                return;
            }

            tracing::info!("Plugin file watcher started on {:?}", plugin_dir);

            while let Some(event) = rx.recv().await {
                if matches!(event.kind, EventKind::Access(_)) {
                    continue;
                }

                let mut affected_ids = HashSet::new();
                let mut needs_full_reload = collect_affected_plugin_ids(
                    &plugin_dir,
                    &staging_dir,
                    &event,
                    &mut affected_ids,
                );

                let debounce = tokio::time::sleep(Duration::from_millis(500));
                tokio::pin!(debounce);
                loop {
                    tokio::select! {
                        () = &mut debounce => break,
                        next = rx.recv() => {
                            let Some(next) = next else { return; };
                            if !matches!(next.kind, EventKind::Access(_)) {
                                needs_full_reload |= collect_affected_plugin_ids(
                                    &plugin_dir,
                                    &staging_dir,
                                    &next,
                                    &mut affected_ids,
                                );
                            }
                        }
                    }
                }

                if affected_ids.is_empty() && !needs_full_reload {
                    continue;
                }

                let old_ids: HashSet<String> =
                    this.registry.iter().map(|e| e.key().clone()).collect();

                this.registry.clear();
                this.scan();

                let new_ids: HashSet<String> =
                    this.registry.iter().map(|e| e.key().clone()).collect();

                for id in &new_ids {
                    if !old_ids.contains(id) {
                        manager.broadcast_plugin_changed(id.clone(), "added".into());
                    } else if needs_full_reload || affected_ids.contains(id) {
                        manager.broadcast_plugin_changed(id.clone(), "updated".into());
                    }
                }
                for id in &old_ids {
                    if !new_ids.contains(id) {
                        manager.broadcast_plugin_changed(id.clone(), "deleted".into());
                    }
                }
            }
        });
    }
}
