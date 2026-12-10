use crate::platform::fs as platform_fs;
use crate::plugin::helpers::{copy_plugin_dir, extract_tar_gz, require_native_approval};
use crate::plugin::types::{PluginInfo, PluginManifest, PluginStateValue};

use super::{now_unix_seconds, reject_reserved_plugin_id, PluginManager};

impl PluginManager {
    pub(in crate::plugin) fn staging_dir(&self, prefix: &str) -> Result<tempfile::TempDir, String> {
        let root = self.plugin_dir.join(".staging");
        std::fs::create_dir_all(&root)
            .map_err(|e| format!("failed to create plugin staging directory: {e}"))?;
        tempfile::Builder::new()
            .prefix(prefix)
            .tempdir_in(root)
            .map_err(|e| format!("failed to create plugin staging directory: {e}"))
    }

    pub(in crate::plugin) fn replace_with_staged(
        &self,
        id: &str,
        staged: &std::path::Path,
    ) -> Result<(), String> {
        let plugin_path = self.plugin_dir.join(id);
        let backup_slot = self.staging_dir(&format!("backup-{id}-"))?;
        let backup_path = backup_slot.path().to_path_buf();
        backup_slot.close().map_err(|e| format!("failed to reserve plugin backup path: {e}"))?;

        let had_old = platform_fs::path_exists_or_symlink(&plugin_path);
        if had_old {
            std::fs::rename(&plugin_path, &backup_path)
                .map_err(|e| format!("failed to stage existing plugin: {e}"))?;
        }

        if let Err(install_error) = std::fs::rename(staged, &plugin_path) {
            if had_old {
                if let Err(rollback_error) = std::fs::rename(&backup_path, &plugin_path) {
                    return Err(format!(
                        "failed to install update: {install_error}; rollback failed: {rollback_error}"
                    ));
                }
            }
            return Err(format!("failed to install update: {install_error}"));
        }

        if had_old {
            if let Err(error) = platform_fs::remove_plugin_path(&backup_path) {
                tracing::warn!(
                    plugin_id = id,
                    %error,
                    backup = %backup_path.display(),
                    "updated plugin but failed to remove backup"
                );
            }
        }
        Ok(())
    }

    /// # Errors
    /// Returns `Err` if the archive cannot be extracted, the manifest is invalid,
    /// or the plugin directory operations fail.
    pub async fn install(&self, archive: &[u8]) -> Result<PluginManifest, String> {
        self.install_with_approval(archive, false).await
    }

    /// Install an archive after the caller has explicitly approved native capabilities.
    ///
    /// # Errors
    /// Returns `Err` if validation, approval, extraction, or installation fails.
    pub(in crate::plugin) async fn install_with_approval(
        &self,
        archive: &[u8],
        approve_native: bool,
    ) -> Result<PluginManifest, String> {
        std::fs::create_dir_all(&self.plugin_dir).map_err(|e| e.to_string())?;
        let tmp = self.staging_dir("install-")?;
        extract_tar_gz(archive, tmp.path())?;

        let manifest_path = tmp.path().join("plugin.json");
        let content = std::fs::read_to_string(&manifest_path)
            .map_err(|_| "plugin.json not found in archive".to_string())?;
        let manifest: PluginManifest =
            serde_json::from_str(&content).map_err(|e| format!("invalid plugin.json: {e}"))?;

        self.validate_for_host(&manifest)?;
        reject_reserved_plugin_id(&manifest.id)?;
        require_native_approval(&manifest, approve_native)?;
        self.prepare_binary(tmp.path(), &manifest)?;

        let operation_lock = self.operation_lock(&manifest.id);
        let _operation = operation_lock.write_owned().await;
        let dest = self.plugin_dir.join(&manifest.id);
        if self.registry.contains_key(&manifest.id) || platform_fs::path_exists_or_symlink(&dest) {
            return Err(format!("plugin '{}' already installed, use update instead", manifest.id));
        }

        std::fs::rename(tmp.path(), &dest).map_err(|e| e.to_string())?;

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

        Ok(manifest)
    }

    /// # Errors
    /// Returns `Err` if the manifest is invalid or the directory operations fail.
    pub async fn install_from_dir(
        &self,
        src: &std::path::Path,
        dev_link: bool,
    ) -> Result<PluginManifest, String> {
        self.install_from_dir_with_approval(src, dev_link, false).await
    }

    /// Install a folder after the caller has explicitly approved native capabilities.
    ///
    /// # Errors
    /// Returns `Err` if validation, approval, copying, or linking fails.
    pub(in crate::plugin) async fn install_from_dir_with_approval(
        &self,
        src: &std::path::Path,
        dev_link: bool,
        approve_native: bool,
    ) -> Result<PluginManifest, String> {
        let manifest_path = src.join("plugin.json");
        let content = std::fs::read_to_string(&manifest_path)
            .map_err(|_| "plugin.json not found in directory".to_string())?;
        let manifest: PluginManifest =
            serde_json::from_str(&content).map_err(|e| format!("invalid plugin.json: {e}"))?;

        self.validate_for_host(&manifest)?;
        reject_reserved_plugin_id(&manifest.id)?;
        require_native_approval(&manifest, approve_native)?;
        self.prepare_binary(src, &manifest)?;

        std::fs::create_dir_all(&self.plugin_dir)
            .map_err(|e| format!("failed to create plugin directory: {e}"))?;

        let staged = if dev_link {
            None
        } else {
            let staged = self.staging_dir("folder-install-")?;
            if let Err(error) = copy_plugin_dir(src, staged.path()) {
                return Err(format!("failed to copy plugin files: {error}"));
            }
            if let Err(error) = self.prepare_binary(staged.path(), &manifest) {
                return Err(format!("failed to validate copied plugin files: {error}"));
            }
            Some(staged)
        };

        let operation_lock = self.operation_lock(&manifest.id);
        let _operation = operation_lock.write_owned().await;
        let dest = self.plugin_dir.join(&manifest.id);
        if self.registry.contains_key(&manifest.id) || platform_fs::path_exists_or_symlink(&dest) {
            return Err(format!("plugin '{}' already installed, use update instead", manifest.id));
        }

        if let Some(staged) = staged {
            std::fs::rename(staged.path(), &dest)
                .map_err(|e| format!("failed to install copied plugin files: {e}"))?;
        } else {
            platform_fs::create_dir_symlink(src, &dest)
                .map_err(|e| format!("failed to create development link: {e}"))?;
        }

        self.registry.insert(
            manifest.id.clone(),
            PluginInfo {
                manifest: manifest.clone(),
                install_date: now_unix_seconds(),
                state: PluginStateValue::Active,
                error: None,
                is_dev_link: dev_link,
            },
        );

        Ok(manifest)
    }

    /// Install or update a packaged plugin directory using the same-filesystem staging area.
    ///
    /// # Errors
    /// Returns `Err` when validation, process shutdown, or filesystem replacement fails.
    pub(in crate::plugin) async fn upsert_from_dir(
        &self,
        src: &std::path::Path,
        manifest: PluginManifest,
        approve_native: bool,
    ) -> Result<PluginManifest, String> {
        self.validate_for_host(&manifest)?;
        reject_reserved_plugin_id(&manifest.id)?;
        require_native_approval(&manifest, approve_native)?;
        std::fs::create_dir_all(&self.plugin_dir)
            .map_err(|e| format!("failed to create plugin directory: {e}"))?;
        let staged = self.staging_dir("git-install-")?;
        copy_plugin_dir(src, staged.path())?;
        self.prepare_binary(staged.path(), &manifest)?;

        let operation_lock = self.operation_lock(&manifest.id);
        let _operation = operation_lock.write_owned().await;
        let old_info = self.registry.get(&manifest.id).map(|info| info.clone());
        if old_info.is_some()
            || platform_fs::path_exists_or_symlink(&self.plugin_dir.join(&manifest.id))
        {
            self.kill_plugin_processes(&manifest.id).await?;
        }
        self.replace_with_staged(&manifest.id, staged.path())?;

        let install_date = old_info.and_then(|info| info.install_date).or_else(now_unix_seconds);
        self.registry.insert(
            manifest.id.clone(),
            PluginInfo {
                manifest: manifest.clone(),
                install_date,
                state: PluginStateValue::Active,
                error: None,
                is_dev_link: false,
            },
        );
        Ok(manifest)
    }

    /// # Errors
    /// Returns `Err` if the plugin is not installed, the archive cannot be extracted,
    /// the manifest is invalid, or the directory operations fail.
    pub async fn update(&self, id: &str, archive: &[u8]) -> Result<PluginManifest, String> {
        self.update_with_approval(id, archive, false).await
    }

    /// Update an archive after the caller has explicitly approved native capabilities.
    ///
    /// # Errors
    /// Returns `Err` if validation, approval, process shutdown, or replacement fails.
    pub(in crate::plugin) async fn update_with_approval(
        &self,
        id: &str,
        archive: &[u8],
        approve_native: bool,
    ) -> Result<PluginManifest, String> {
        std::fs::create_dir_all(&self.plugin_dir).map_err(|e| e.to_string())?;
        let tmp = self.staging_dir("update-")?;
        extract_tar_gz(archive, tmp.path())?;

        let manifest: PluginManifest = serde_json::from_str(
            &std::fs::read_to_string(tmp.path().join("plugin.json"))
                .map_err(|_| "plugin.json not found".to_string())?,
        )
        .map_err(|e| format!("invalid plugin.json: {e}"))?;

        self.validate_for_host(&manifest)?;
        reject_reserved_plugin_id(&manifest.id)?;
        require_native_approval(&manifest, approve_native)?;
        if manifest.id != id {
            return Err("plugin id in archive does not match".into());
        }
        self.prepare_binary(tmp.path(), &manifest)?;

        let operation_lock = self.operation_lock(id);
        let _operation = operation_lock.write_owned().await;
        let old_info =
            self.registry.get(id).ok_or_else(|| format!("plugin '{id}' not installed"))?.clone();
        if old_info.is_dev_link {
            return Err(
                "cannot update a dev-link plugin; unlink it and install a packaged plugin instead"
                    .into(),
            );
        }
        self.kill_plugin_processes(id).await?;

        self.replace_with_staged(id, tmp.path())?;

        self.registry.insert(
            id.to_string(),
            PluginInfo {
                manifest: manifest.clone(),
                install_date: old_info.install_date,
                state: PluginStateValue::Active,
                error: None,
                is_dev_link: false,
            },
        );

        Ok(manifest)
    }

    /// # Errors
    /// Returns `Err` if the plugin directory cannot be removed.
    pub async fn delete(&self, id: &str, keep_data: bool) -> Result<(), String> {
        let operation_lock = self.operation_lock(id);
        let _operation = operation_lock.write_owned().await;
        self.kill_plugin_processes(id).await?;

        let plugin_path = self.plugin_dir.join(id);
        if platform_fs::path_exists_or_symlink(&plugin_path) {
            platform_fs::remove_plugin_path(&plugin_path)?;
        }

        if !keep_data {
            let data_path = self.data_dir.join(id);
            if data_path.exists() {
                std::fs::remove_dir_all(&data_path).map_err(|e| e.to_string())?;
            }
        }

        self.registry.remove(id);
        Ok(())
    }
}
