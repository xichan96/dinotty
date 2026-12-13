mod handlers;
mod io;
mod locales;
mod logging;
mod normalize;
mod remote_servers;
mod router;
mod themes;
mod types;

#[cfg(test)]
mod tests;

use std::path::PathBuf;

pub use router::router;

pub use handlers::{get_background, get_settings, put_settings, upload_background};
pub use io::{create_settings_state, load_settings, load_token, save_settings_sync, save_token};
pub use locales::{
    delete_locale, fetch_locale, get_locale_registry, get_locales, locales_dir, post_locale,
    LocaleFile, RegistryPack,
};
pub use logging::{
    get_log, init_logging, init_stderr_logging, log_dir, log_file_path, post_client_log,
};
pub use remote_servers::{
    get_remote_servers, probe_remote_server, put_remote_servers, ProbeRemoteServerRequest,
    ProbeRemoteServerResponse,
};
pub use themes::{
    delete_theme, get_theme_registry, get_themes, install_registry_theme, post_theme, themes_dir,
    RegistryTheme, ThemeFile,
};
pub use types::{
    default_upload_dir, ActionBottomCluster, ActionKey, ActionKeyboardConfig, AuthConfig,
    BackgroundConfig, BellNotificationConfig, CommandBookmark, CommandCompleteConfig, CustomColors,
    KeyBinding, KeywordRule, LogConfig, MobileInputMode, MonitorConfig, NotificationChannels,
    NotificationConfig, NotificationHook, NotificationSounds, NotificationType, OpenApiConfig,
    PanelPosition, PreviewConfig, RecentEntry, RemoteServer, SavedTheme, SensitiveString, Settings,
    SettingsState, SoundConfig, SshAuthMethod, SshProfile, SystemKeyboardConfig, SystemToolbarMode,
    TextConfig, ThemeColors, ThemeConfig, WebBookmark, WorkspaceBadgeMode, WorkspaceBookmark,
    CURRENT_SETTINGS_VERSION,
};

#[cfg(test)]
pub(crate) use handlers::{merge_remote_server_tokens, preserve_current_settings_on_legacy_put};
#[cfg(test)]
pub(crate) use io::migrate_settings;
#[cfg(test)]
pub(crate) use normalize::{
    clamp_custom_fonts, clamp_ime_keyboard_overlap_px, clamp_text_config, clamp_text_on_load,
    clamp_theme_on_put, normalize_action_keyboards,
};
#[cfg(test)]
pub(crate) use types::default_scroll_acceleration;

#[must_use]
pub fn instance_suffix() -> String {
    // Compile-time suffix (set via build script / `DINOTTY_CONFIG_SUFFIX` at
    // build) takes precedence; otherwise fall back to the runtime env var
    // (used by integration tests to isolate each server's config dir).
    option_env!("DINOTTY_CONFIG_SUFFIX")
        .map(str::to_string)
        .or_else(|| std::env::var("DINOTTY_CONFIG_SUFFIX").ok())
        .unwrap_or_default()
}

/// The directory that holds the server's configuration and token records.
///
/// `DINOTTY_CONFIG_DIR` overrides it with an explicit absolute path. The
/// platform location cannot be redirected on every platform — Windows resolves
/// the roaming `AppData` folder regardless of `HOME` or `XDG_CONFIG_HOME` — so
/// tests that must not touch the real one point this at a temporary directory.
/// The instance suffix does not apply to an explicit override.
#[must_use]
pub fn config_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("DINOTTY_CONFIG_DIR").filter(|dir| !dir.is_empty()) {
        return PathBuf::from(dir);
    }
    let suffix = instance_suffix();
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join(format!("dinotty{suffix}"))
}

#[cfg(test)]
mod action_key_display_tests {
    use super::normalize::normalize_action_keyboards;
    use super::types::{ActionKeyboardConfig, Settings};

    fn parse_config(json: &str) -> ActionKeyboardConfig {
        serde_json::from_str(json).expect("action keyboard config should deserialize")
    }

    #[test]
    fn valid_display_values_survive_put_normalization_and_round_trip() {
        let config = parse_config(
            r#"{"rows":[[
                {"label":"Icon","kind":"action","action":"newTab","display":"icon"},
                {"label":"Text","kind":"action","action":"newTab","display":"text"}
            ]]}"#,
        );
        let mut settings = Settings {
            action_keyboard: Some(config.clone()),
            action_keyboard_user_default: Some(config),
            ..Settings::default()
        };

        normalize_action_keyboards(&mut settings);
        let wire = serde_json::to_string(&settings).unwrap();
        let round_tripped: Settings = serde_json::from_str(&wire).unwrap();

        for config in [
            round_tripped.action_keyboard.unwrap(),
            round_tripped.action_keyboard_user_default.unwrap(),
        ] {
            assert_eq!(config.rows[0][0].display.as_deref(), Some("icon"));
            assert_eq!(config.rows[0][1].display.as_deref(), Some("text"));
        }
    }

    #[test]
    fn bogus_display_normalizes_to_none_without_rejecting_payload() {
        let mut config = parse_config(
            r#"{"rows":[[{"label":"Future","kind":"action","action":"newTab","display":"bogus"}]]}"#,
        );

        config.normalize();

        assert_eq!(config.rows[0][0].display, None);
    }

    #[test]
    fn absent_display_is_omitted_from_serialized_output() {
        let mut config = parse_config(
            r#"{"rows":[[{"label":"New tab","kind":"action","action":"newTab","display":"bogus"}]]}"#,
        );
        config.normalize();

        let wire = serde_json::to_value(&config).unwrap();

        assert!(wire["rows"][0][0].get("display").is_none());
    }
}

#[cfg(test)]
mod space_confirms_dialogs_tests {
    use super::types::Settings;

    #[test]
    fn space_confirms_dialogs_defaults_to_false() {
        let settings: Settings = serde_json::from_str(r"{}").unwrap();
        assert!(!settings.space_confirms_dialogs);
    }

    #[test]
    fn space_confirms_dialogs_round_trips() {
        let settings: Settings =
            serde_json::from_str(r#"{"space_confirms_dialogs":true}"#).unwrap();
        assert!(settings.space_confirms_dialogs);

        let serialized = serde_json::to_string(&settings).unwrap();
        let round_tripped: Settings = serde_json::from_str(&serialized).unwrap();
        assert!(round_tripped.space_confirms_dialogs);
    }
}
