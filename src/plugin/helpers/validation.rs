use crate::plugin::types::{BinConfig, HostTarget, PluginManifest};

pub const NATIVE_EXECUTE_PERMISSION: &str = "native.execute";
pub const LONG_RUNNING_PERMISSION: &str = "process.long-running";
pub const WORKSPACE_READ_PERMISSION: &str = "workspace.read";
pub const WORKSPACE_WRITE_PERMISSION: &str = "workspace.write";

pub fn validate_manifest(manifest: &PluginManifest) -> Result<(), String> {
    if manifest.id.is_empty() {
        return Err("id is required".into());
    }
    if !manifest.id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
        return Err("id must match [a-z0-9-]".into());
    }
    if manifest.name.is_empty() {
        return Err("name is required".into());
    }
    if manifest.version.is_empty() {
        return Err("version is required".into());
    }
    if let Some(category) = &manifest.category {
        if !is_known_category(category) {
            return Err(format!("unknown category '{category}'"));
        }
    }
    if let Some(targets) = &manifest.targets {
        for target in targets {
            if !is_known_host_target(target) {
                return Err(format!("unknown host target '{target}'"));
            }
        }
    }
    if let Some(bin) = &manifest.bin {
        if bin.mode != "cli" {
            return Err("bin.mode must be 'cli'".into());
        }
        if bin.entry.is_none() && bin.entries.is_empty() {
            return Err("bin.entry or bin.entries is required".into());
        }
        if let Some(lifecycle) = &bin.lifecycle {
            if lifecycle.shutdown_deadline_ms > lifecycle.force_kill_after_ms {
                return Err(
                    "bin.lifecycle.shutdownDeadlineMs must not exceed forceKillAfterMs".into()
                );
            }
            if lifecycle.shutdown_deadline_ms > 30_000 {
                return Err("bin.lifecycle.shutdownDeadlineMs must not exceed 30000".into());
            }
            if lifecycle.force_kill_after_ms > 60_000 {
                return Err("bin.lifecycle.forceKillAfterMs must not exceed 60000".into());
            }
        }

        let permissions = manifest.permissions.as_deref().unwrap_or_default();
        let uses_native_runtime = !bin.entries.is_empty() || bin.lifecycle.is_some();
        if uses_native_runtime && !permissions.iter().any(|p| p == NATIVE_EXECUTE_PERMISSION) {
            return Err(format!(
                "native plugin features require permission '{NATIVE_EXECUTE_PERMISSION}'"
            ));
        }
        if bin.lifecycle.is_some() && !permissions.iter().any(|p| p == LONG_RUNNING_PERMISSION) {
            return Err(format!(
                "managed process lifecycle requires permission '{LONG_RUNNING_PERMISSION}'"
            ));
        }
    }

    if let Some(permissions) = &manifest.permissions {
        for permission in permissions {
            if (permission.starts_with("native.") || permission.starts_with("process."))
                && permission != NATIVE_EXECUTE_PERMISSION
                && permission != LONG_RUNNING_PERMISSION
            {
                return Err(format!("unknown native permission '{permission}'"));
            }
            if permission.starts_with("workspace.")
                && permission != WORKSPACE_READ_PERMISSION
                && permission != WORKSPACE_WRITE_PERMISSION
            {
                return Err(format!("unknown workspace permission '{permission}'"));
            }
        }
    }
    Ok(())
}

/// Categories recognised by the plugin UI. Keep in sync with frontend category list.
#[must_use]
pub fn is_known_category(category: &str) -> bool {
    matches!(category, "system" | "dev" | "ai" | "files" | "network" | "other")
}

#[must_use]
pub fn is_known_host_target(target: &str) -> bool {
    matches!(
        target,
        "windows-x86_64" | "linux-x86_64" | "linux-aarch64" | "macos-x86_64" | "macos-aarch64"
    )
}

/// Returns true if the plugin's declared `targets` cover the current host.
/// `None` means "all platforms supported".
#[must_use]
pub fn is_compatible(manifest_targets: Option<&[String]>, host: Option<HostTarget>) -> bool {
    let Some(host) = host else {
        // Unknown host: don't claim compatibility, but don't block either.
        return true;
    };
    match manifest_targets {
        None => true,
        Some(targets) => targets.iter().any(|t| t == host.as_str()),
    }
}

#[must_use]
pub fn required_native_permissions(manifest: &PluginManifest) -> Vec<&str> {
    let Some(bin) = &manifest.bin else {
        return Vec::new();
    };
    if bin.entries.is_empty() && bin.lifecycle.is_none() {
        return Vec::new();
    }

    let mut permissions = vec![NATIVE_EXECUTE_PERMISSION];
    if bin.lifecycle.is_some() {
        permissions.push(LONG_RUNNING_PERMISSION);
    }
    permissions
}

pub fn require_native_approval(manifest: &PluginManifest, approved: bool) -> Result<(), String> {
    let permissions = required_native_permissions(manifest);
    if permissions.is_empty() || approved {
        return Ok(());
    }
    Err(format!("native permissions require approval: {}", permissions.join(", ")))
}

pub fn validate_min_app_version(
    manifest: &PluginManifest,
    host_version: &str,
) -> Result<(), String> {
    if let Some(required) = manifest.min_app_version.as_deref() {
        let required_version = semver::Version::parse(required.trim_start_matches('v'))
            .map_err(|e| format!("invalid minAppVersion '{required}': {e}"))?;
        let host_version_value = semver::Version::parse(host_version.trim_start_matches('v'))
            .map_err(|e| format!("invalid Dinotty host version '{host_version}': {e}"))?;
        if required_version > host_version_value {
            return Err(format!(
                "plugin requires Dinotty {required} or newer (current: {host_version})"
            ));
        }
    }
    Ok(())
}

pub fn selected_binary_entry(bin: &BinConfig, target: HostTarget) -> Result<&str, String> {
    bin.entries
        .get(target.as_str())
        .map(String::as_str)
        .or(bin.entry.as_deref())
        .ok_or_else(|| format!("plugin has no binary for host target {}", target.as_str()))
}

pub fn resolve_binary(
    plugin_root: &std::path::Path,
    bin: &BinConfig,
    target: HostTarget,
) -> Result<std::path::PathBuf, String> {
    use std::path::Component;

    let entry = selected_binary_entry(bin, target)?;
    let entry_path = std::path::Path::new(entry);
    if entry_path.is_absolute()
        || entry_path.components().any(|component| {
            matches!(component, Component::ParentDir | Component::RootDir | Component::Prefix(_))
        })
    {
        return Err("binary entry must be a relative path inside the plugin directory".into());
    }

    let canonical_root = std::fs::canonicalize(plugin_root)
        .map_err(|e| format!("failed to resolve plugin directory: {e}"))?;
    let canonical_binary = std::fs::canonicalize(plugin_root.join(entry_path))
        .map_err(|e| format!("failed to resolve plugin binary '{entry}': {e}"))?;
    if !canonical_binary.starts_with(&canonical_root) {
        return Err("binary entry resolves outside the plugin directory".into());
    }
    let metadata = std::fs::metadata(&canonical_binary)
        .map_err(|e| format!("failed to inspect plugin binary: {e}"))?;
    if !metadata.is_file() {
        return Err("binary entry is not a regular file".into());
    }
    Ok(canonical_binary)
}

pub fn set_executable(path: &std::path::Path) -> Result<(), String> {
    crate::platform::fs::set_executable(path)
}

#[cfg(test)]
#[path = "validation_tests.rs"]
mod tests;
