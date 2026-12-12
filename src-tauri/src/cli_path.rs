//! Make the bundled `dinotty` command available on the user's `PATH`.
//!
//! The desktop installer bundles the CLI as a Tauri sidecar:
//! `Dinotty.app/Contents/MacOS/dinotty` on macOS and `dinotty.exe` next to the
//! app on Windows. Linux debs already install it to `/usr/bin`. This module
//! reports whether a terminal would find that binary and, when it would not,
//! installs it:
//!
//! - macOS: symlink `/usr/local/bin/dinotty` (administrator prompt when the
//!   directory is not writable), offered once on first launch and from Settings.
//! - Windows: append the install directory to the current user's `PATH`
//!   (the NSIS installer also does this at install time; this repairs manual
//!   edits and covers portable builds).
//! - Linux `AppImage`: copy the bundled CLI out of the mounted `AppDir` into a
//!   writable PATH directory, because the mount disappears with the app.

use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::State;

#[cfg(target_os = "macos")]
use dinotty_server::settings::config_dir;

/// Marker recorded once macOS has offered to install the command, so a cancel
/// is not re-prompted on every launch. Settings can always retry manually.
#[cfg(target_os = "macos")]
const PROMPT_MARKER: &str = "cli-path-prompted";

#[cfg(windows)]
const CLI_FILE_NAME: &str = "dinotty.exe";
#[cfg(not(windows))]
const CLI_FILE_NAME: &str = "dinotty";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub enum CliPathPlatform {
    Macos,
    Windows,
    LinuxDeb,
    LinuxAppImage,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub enum CliPathSupportReason {
    CliMissing,
    UnsupportedPlatform,
    UnstableInstallLocation,
    CommandConflict,
    PathDirectoryNotOnPath,
    HomeDirectoryUnavailable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CliPathOperationError {
    NotAllowed,
    InstallFailed,
    Canceled,
    VerificationFailed,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[allow(
    clippy::struct_excessive_bools,
    reason = "the UI needs each independent state as a distinct flag"
)]
pub struct CliPathStatus {
    pub platform: CliPathPlatform,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cli_path: Option<String>,
    /// The `dinotty` a shell would currently resolve, when there is one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command_path: Option<String>,
    /// Where this platform installs (or already installed) the command.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub install_path: Option<String>,
    pub on_path: bool,
    /// Our command file is present at `install_path`.
    pub installed: bool,
    pub can_install: bool,
    /// macOS only: installing will ask for administrator permission.
    pub requires_admin: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub support_reason: Option<CliPathSupportReason>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CliPathResult {
    pub status: CliPathStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operation_error: Option<CliPathOperationError>,
}

/// Serializes installs so two windows (or the first-launch prompt and the
/// Settings button) cannot race on the same symlink or PATH value.
#[derive(Default)]
pub struct CliPathController(Mutex<()>);

#[derive(Debug, Eq, PartialEq)]
#[allow(dead_code, reason = "Canceled is only constructed by the macOS elevated-install path")]
enum InstallError {
    NotAllowed,
    Canceled,
    Failed(String),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CommandMatch {
    Ours,
    Other,
}

#[tauri::command]
pub fn cli_path_status() -> CliPathStatus {
    status()
}

#[tauri::command]
#[allow(
    clippy::needless_pass_by_value,
    reason = "tauri command arguments and extractors are passed by value by the macro"
)]
pub fn install_cli_path(
    prompt: Option<String>,
    controller: State<'_, CliPathController>,
) -> CliPathResult {
    let _guard = controller.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    install_locked(prompt.as_deref())
}

/// First-launch entry point for macOS. Offers the administrator prompt once;
/// a cancel records the marker so the user is not asked again.
#[tauri::command]
#[allow(
    clippy::needless_pass_by_value,
    reason = "tauri command arguments and extractors are passed by value by the macro"
)]
pub fn prompt_cli_path_once(
    prompt: String,
    controller: State<'_, CliPathController>,
) -> CliPathResult {
    let _guard = controller.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);

    #[cfg(target_os = "macos")]
    {
        let current = status();
        if current.on_path {
            let _ = mark_prompted();
            return CliPathResult { status: current, operation_error: None };
        }
        // Do not burn the one-shot prompt on a dev build, a DMG run, or a
        // conflicting command: those cannot be fixed by this prompt.
        if !current.can_install || current.support_reason.is_some() {
            return CliPathResult { status: current, operation_error: None };
        }
        if marker_path().exists() {
            return CliPathResult { status: current, operation_error: None };
        }
        // Write the marker after the attempt, not before: a crash while the
        // password dialog is open should retry on the next launch.
        let result = install_locked(Some(&prompt));
        let _ = mark_prompted();
        result
    }

    #[cfg(not(target_os = "macos"))]
    {
        let _ = prompt;
        CliPathResult { status: status(), operation_error: None }
    }
}

fn install_locked(prompt: Option<&str>) -> CliPathResult {
    #[cfg(not(target_os = "macos"))]
    let _ = prompt;
    let before = status();
    if !before.can_install {
        return CliPathResult {
            status: before,
            operation_error: Some(CliPathOperationError::NotAllowed),
        };
    }
    let Some(cli) = bundled_cli_path() else {
        return CliPathResult {
            status: before,
            operation_error: Some(CliPathOperationError::NotAllowed),
        };
    };

    let outcome = match before.platform {
        #[cfg(target_os = "macos")]
        CliPathPlatform::Macos => macos::install(&cli, prompt),
        #[cfg(target_os = "windows")]
        CliPathPlatform::Windows => windows::install(&cli),
        #[cfg(target_os = "linux")]
        CliPathPlatform::LinuxAppImage => linux::install_appimage(&cli),
        _ => Err(InstallError::NotAllowed),
    };

    let after = status();
    let operation_error = match outcome {
        Ok(()) if after.on_path => None,
        // The AppImage copy can be correct while its directory is still absent
        // from PATH; that is a documented outcome, not a failed install.
        Ok(())
            if after.platform == CliPathPlatform::LinuxAppImage
                && after.installed
                && after.support_reason == Some(CliPathSupportReason::PathDirectoryNotOnPath) =>
        {
            None
        }
        Ok(()) => Some(CliPathOperationError::VerificationFailed),
        Err(InstallError::NotAllowed) => Some(CliPathOperationError::NotAllowed),
        Err(InstallError::Canceled) => Some(CliPathOperationError::Canceled),
        Err(InstallError::Failed(error)) => {
            tracing::warn!(%error, "CLI PATH install failed");
            Some(CliPathOperationError::InstallFailed)
        }
    };

    CliPathResult { status: after, operation_error }
}

fn status() -> CliPathStatus {
    let Some(cli) = bundled_cli_path() else {
        return CliPathStatus {
            platform: platform_kind(),
            cli_path: None,
            command_path: None,
            install_path: None,
            on_path: false,
            installed: false,
            can_install: false,
            requires_admin: false,
            support_reason: Some(CliPathSupportReason::CliMissing),
        };
    };
    let platform = platform_kind_for(&cli);

    match platform {
        #[cfg(target_os = "macos")]
        CliPathPlatform::Macos => macos::status(&cli),
        #[cfg(target_os = "windows")]
        CliPathPlatform::Windows => windows::status(&cli),
        #[cfg(target_os = "linux")]
        CliPathPlatform::LinuxDeb => linux::deb_status(&cli),
        #[cfg(target_os = "linux")]
        CliPathPlatform::LinuxAppImage => linux::appimage_status(&cli),
        _ => unsupported_status(platform, &cli),
    }
}

fn unsupported_status(platform: CliPathPlatform, cli: &Path) -> CliPathStatus {
    CliPathStatus {
        platform,
        cli_path: path_string(cli),
        command_path: None,
        install_path: None,
        on_path: false,
        installed: false,
        can_install: false,
        requires_admin: false,
        support_reason: Some(CliPathSupportReason::UnsupportedPlatform),
    }
}

fn base_status(platform: CliPathPlatform, cli: &Path) -> CliPathStatus {
    CliPathStatus {
        platform,
        cli_path: path_string(cli),
        command_path: None,
        install_path: None,
        on_path: false,
        installed: false,
        can_install: false,
        requires_admin: false,
        support_reason: None,
    }
}

fn path_string(path: &Path) -> Option<String> {
    path.to_str().filter(|value| !value.is_empty()).map(str::to_string)
}

pub(crate) fn bundled_cli_path() -> Option<PathBuf> {
    let executable = std::env::current_exe().ok()?;
    let candidate = executable.parent()?.join(CLI_FILE_NAME);
    candidate.is_file().then_some(candidate)
}

#[cfg(target_os = "macos")]
fn platform_kind() -> CliPathPlatform {
    CliPathPlatform::Macos
}

#[cfg(target_os = "windows")]
fn platform_kind() -> CliPathPlatform {
    CliPathPlatform::Windows
}

#[cfg(target_os = "linux")]
fn platform_kind() -> CliPathPlatform {
    if std::env::var_os("APPIMAGE").is_some() {
        CliPathPlatform::LinuxAppImage
    } else {
        CliPathPlatform::LinuxDeb
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
fn platform_kind() -> CliPathPlatform {
    CliPathPlatform::Unknown
}

#[cfg(target_os = "linux")]
fn platform_kind_for(cli: &Path) -> CliPathPlatform {
    if std::env::var_os("APPIMAGE").is_some() {
        return CliPathPlatform::LinuxAppImage;
    }
    // A locally built or portable Linux copy keeps a sidecar next to the app
    // binary. Only the deb installs it to /usr/bin; anything else is unknown.
    if cli == Path::new("/usr/bin/dinotty") {
        CliPathPlatform::LinuxDeb
    } else {
        CliPathPlatform::Unknown
    }
}

#[cfg(not(target_os = "linux"))]
fn platform_kind_for(_cli: &Path) -> CliPathPlatform {
    platform_kind()
}

#[cfg(target_os = "macos")]
fn marker_path() -> PathBuf {
    config_dir().join(PROMPT_MARKER)
}

#[cfg(target_os = "macos")]
fn mark_prompted() -> bool {
    let path = marker_path();
    if let Some(parent) = path.parent() {
        if std::fs::create_dir_all(parent).is_err() {
            return false;
        }
    }
    std::fs::write(&path, b"1").is_ok()
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(metadata) = std::fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        metadata.is_file()
    }
}

fn same_file(left: &Path, right: &Path) -> bool {
    match (std::fs::canonicalize(left), std::fs::canonicalize(right)) {
        (Ok(left), Ok(right)) => left == right,
        _ => false,
    }
}

/// The first `dinotty` a shell would find, and whether it is the bundled one.
fn find_command(dirs: &[PathBuf], cli: &Path) -> Option<(PathBuf, CommandMatch)> {
    for dir in dirs {
        let candidate = dir.join(CLI_FILE_NAME);
        if is_executable_file(&candidate) {
            let matched =
                if same_file(&candidate, cli) { CommandMatch::Ours } else { CommandMatch::Other };
            return Some((candidate, matched));
        }
    }
    None
}

fn env_search_dirs() -> Vec<PathBuf> {
    std::env::var_os("PATH").map_or_default(|value| {
        std::env::split_paths(&value).filter(|path| path.is_absolute()).collect::<Vec<_>>()
    })
}

fn dedup_dirs(dirs: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut seen = std::collections::HashSet::new();
    dirs.into_iter()
        .filter(|dir| seen.insert(normalize_path_entry(&dir.to_string_lossy(), cfg!(windows))))
        .collect()
}

/// Compare PATH directory entries the way the platform does: quotes and
/// trailing separators are ignored, and Windows compares case-insensitively.
fn normalize_path_entry(raw: &str, case_insensitive: bool) -> String {
    let trimmed = raw.trim().trim_matches('"');
    let trimmed = trim_trailing_separators(trimmed);
    if case_insensitive {
        trimmed.to_lowercase()
    } else {
        trimmed.to_string()
    }
}

fn trim_trailing_separators(mut value: &str) -> &str {
    while value.len() > 1 {
        let bytes = value.as_bytes();
        if bytes.last() != Some(&b'/') && bytes.last() != Some(&b'\\') {
            break;
        }
        // Keep the separator in the root of a Windows drive (`C:\`).
        if value.len() == 3 && bytes[1] == b':' {
            break;
        }
        value = &value[..value.len() - 1];
    }
    value
}

#[cfg_attr(not(windows), allow(dead_code))]
fn path_contains(list: &str, entry: &Path, separator: char, case_insensitive: bool) -> bool {
    let needle = normalize_path_entry(&entry.to_string_lossy(), case_insensitive);
    list.split(separator)
        .map(|item| normalize_path_entry(item, case_insensitive))
        .any(|item| item == needle)
}

#[cfg_attr(not(windows), allow(dead_code))]
fn append_path_entry(list: &str, entry: &Path, separator: char, case_insensitive: bool) -> String {
    if path_contains(list, entry, separator, case_insensitive) {
        return list.to_string();
    }
    let entry = entry.to_string_lossy();
    let trimmed = list.trim_end_matches(separator);
    if trimmed.is_empty() {
        entry.into_owned()
    } else {
        format!("{trimmed}{separator}{entry}")
    }
}

#[cfg(test)]
fn remove_path_entry(list: &str, entry: &Path, separator: char, case_insensitive: bool) -> String {
    let needle = normalize_path_entry(&entry.to_string_lossy(), case_insensitive);
    list.split(separator)
        .filter(|item| !item.trim().is_empty())
        .filter(|item| normalize_path_entry(item, case_insensitive) != needle)
        .collect::<Vec<_>>()
        .join(&separator.to_string())
}

#[cfg(unix)]
fn dir_writable(dir: &Path) -> bool {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let Ok(dir) = CString::new(dir.as_os_str().as_bytes()) else {
        return false;
    };
    // SAFETY: `dir` is a valid NUL-terminated path and `access` does not retain it.
    unsafe { libc::access(dir.as_ptr(), libc::W_OK) == 0 }
}

#[cfg(unix)]
fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from).filter(|path| path.is_absolute())
}

#[cfg(target_os = "macos")]
mod macos;

#[cfg(target_os = "linux")]
mod linux;

#[cfg(target_os = "windows")]
mod windows;

#[cfg(test)]
mod tests;
