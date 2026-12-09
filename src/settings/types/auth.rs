use serde::{Deserialize, Serialize};

#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct AuthConfig {
    #[serde(default)]
    pub allowed_origins: Vec<String>,
    #[serde(default)]
    pub trusted_proxies: Vec<String>,
    #[serde(default = "default_lockout_strategy")]
    pub lockout_strategy: String,
    #[serde(default = "default_session_ttl_days")]
    #[cfg_attr(feature = "typegen", ts(type = "number"))]
    pub session_ttl_days: u64,
    #[serde(default = "default_lockout_max_failures")]
    pub lockout_max_failures: u32,
    #[serde(default = "default_lockout_secs")]
    #[cfg_attr(feature = "typegen", ts(type = "number"))]
    pub lockout_secs: u64,
    #[serde(default = "default_global_lockout_max_failures")]
    pub global_lockout_max_failures: u32,
    #[serde(default = "default_global_lockout_secs")]
    #[cfg_attr(feature = "typegen", ts(type = "number"))]
    pub global_lockout_secs: u64,
    #[serde(default = "default_login_method")]
    pub login_method: String,
    #[serde(default = "default_verification_code_ttl_seconds")]
    #[cfg_attr(feature = "typegen", ts(type = "number"))]
    pub verification_code_ttl_seconds: u64,
    #[serde(default = "default_verification_code_rate_limit_per_minute")]
    pub verification_code_rate_limit_per_minute: u32,
}

impl Default for AuthConfig {
    fn default() -> Self {
        Self {
            allowed_origins: vec![],
            trusted_proxies: vec![],
            lockout_strategy: default_lockout_strategy(),
            session_ttl_days: default_session_ttl_days(),
            lockout_max_failures: default_lockout_max_failures(),
            lockout_secs: default_lockout_secs(),
            global_lockout_max_failures: default_global_lockout_max_failures(),
            global_lockout_secs: default_global_lockout_secs(),
            login_method: default_login_method(),
            verification_code_ttl_seconds: default_verification_code_ttl_seconds(),
            verification_code_rate_limit_per_minute:
                default_verification_code_rate_limit_per_minute(),
        }
    }
}

pub(crate) fn default_lockout_strategy() -> String {
    "ip".into()
}

pub(crate) fn default_session_ttl_days() -> u64 {
    7
}

pub(crate) fn default_lockout_max_failures() -> u32 {
    5
}

pub(crate) fn default_lockout_secs() -> u64 {
    60
}

pub(crate) fn default_global_lockout_max_failures() -> u32 {
    50
}

pub(crate) fn default_global_lockout_secs() -> u64 {
    300
}

pub(crate) fn default_login_method() -> String {
    "token".into()
}

pub(crate) fn default_verification_code_ttl_seconds() -> u64 {
    300
}

pub(crate) fn default_verification_code_rate_limit_per_minute() -> u32 {
    5
}

#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct PreviewConfig {
    #[serde(default = "default_preview_allow_external")]
    pub allow_external: bool,
    #[serde(default = "default_preview_toolbar_items")]
    pub toolbar_items: Vec<PreviewToolbarItem>,
}

pub(crate) fn default_preview_allow_external() -> bool {
    true
}

#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct PreviewToolbarItem {
    pub id: String,
    #[serde(default = "default_preview_toolbar_item_visible")]
    pub visible: bool,
}

pub(crate) fn default_preview_toolbar_item_visible() -> bool {
    true
}

pub(crate) fn default_preview_toolbar_items() -> Vec<PreviewToolbarItem> {
    vec![
        PreviewToolbarItem { id: "broadcast".into(), visible: true },
        PreviewToolbarItem { id: "new_tab".into(), visible: true },
        PreviewToolbarItem { id: "plugins".into(), visible: true },
        PreviewToolbarItem { id: "files".into(), visible: true },
        PreviewToolbarItem { id: "web".into(), visible: true },
        PreviewToolbarItem { id: "reload".into(), visible: true },
        PreviewToolbarItem { id: "settings".into(), visible: true },
        PreviewToolbarItem { id: "notifications".into(), visible: true },
    ]
}

impl Default for PreviewConfig {
    fn default() -> Self {
        Self {
            // External callers still need a valid session or Bearer token;
            // this flag only decides whether the route is reachable at all
            // from another device.
            allow_external: default_preview_allow_external(),
            toolbar_items: default_preview_toolbar_items(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::PreviewConfig;

    #[test]
    fn legacy_preview_config_gets_the_default_toolbar() {
        let config: PreviewConfig = serde_json::from_str(r#"{"allow_external":false}"#).unwrap();

        assert!(!config.allow_external);
        assert_eq!(config.toolbar_items.len(), 8);
        assert_eq!(config.toolbar_items[0].id, "broadcast");
        assert_eq!(config.toolbar_items[1].id, "new_tab");
        assert_eq!(config.toolbar_items[2].id, "plugins");
        assert_eq!(config.toolbar_items[3].id, "files");
        assert!(config.toolbar_items[3].visible);
        assert_eq!(config.toolbar_items[4].id, "web");
        assert!(config.toolbar_items[4].visible);
        assert_eq!(config.toolbar_items[5].id, "reload");
        assert_eq!(config.toolbar_items[6].id, "settings");
        assert_eq!(config.toolbar_items[7].id, "notifications");
    }

    #[test]
    fn default_preview_config_has_the_full_toolbar_and_allows_external() {
        let config = PreviewConfig::default();

        assert!(config.allow_external);
        assert_eq!(config.toolbar_items.len(), 8);
    }
}

#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct PluginPrefsConfig {
    #[serde(default)]
    pub hidden_toolbar: Vec<String>,
    #[serde(default)]
    pub hidden_overlays: Vec<String>,
    #[serde(default)]
    pub show_incompatible: bool,
    /// Per-plugin open mode for component plugins: "tab" (default) or "floating".
    /// Absent key = "tab". Plain string values tolerate junk instead of failing
    /// the settings PUT; the frontend normalizes on read.
    #[serde(default)]
    pub open_modes: std::collections::HashMap<String, String>,
    /// Per-plugin floating-window opacity (0.3–1.0). Absent key = fully opaque.
    #[serde(default)]
    pub float_opacity: std::collections::HashMap<String, f64>,
}
