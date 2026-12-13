use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::State;

use crate::tray::state::{TrayCapability, TrayCapabilityState};

const BACKGROUND_ARG: &str = "--background";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub enum AutostartPackageKind {
    WindowsDesktop,
    MacosInstalledApp,
    LinuxDeb,
    LinuxAppImage,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AutostartState {
    Off,
    OnCurrent,
    OnDifferentPath,
    Error,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub enum AutostartSupportReason {
    UnsupportedPlatform,
    UnsupportedPackage,
    UnstableInstallLocation,
    ExecutablePathUnavailable,
    HomeDirectoryUnavailable,
    TrayUnavailable,
    RuntimeEvidenceInvalid,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AutostartStateError {
    RegistrationMalformed,
    RegistrationUnreadable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AutostartOperationError {
    NotAllowed,
    WriteFailed,
    DeleteFailed,
    VerificationFailed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub enum AutostartWarning {
    PathMoveBreaksRegistration,
    RemovableVolumeMayBeUnavailable,
    DesktopEnvironmentDependent,
    SystemMaySuppress,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutostartStatus {
    pub package_kind: AutostartPackageKind,
    pub can_enable: bool,
    pub can_disable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub support_reason: Option<AutostartSupportReason>,
    pub state: AutostartState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state_error: Option<AutostartStateError>,
    pub warnings: Vec<AutostartWarning>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetAutostartResult {
    pub status: AutostartStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operation_error: Option<AutostartOperationError>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct AutostartTarget {
    package_kind: AutostartPackageKind,
    executable: PathBuf,
}

#[derive(Debug)]
enum NativeRegistration {
    Missing,
    Managed(PathBuf),
    Malformed,
}

trait AutostartBackend {
    fn read(&self) -> Result<NativeRegistration, String>;
    fn enable(&self, target: &AutostartTarget) -> Result<(), String>;
    fn disable(&self) -> Result<(), String>;
}

#[derive(Debug)]
struct Capability {
    package_kind: AutostartPackageKind,
    candidate: Option<AutostartTarget>,
    target_eligible: bool,
    support_reason: Option<AutostartSupportReason>,
    warnings: Vec<AutostartWarning>,
}

impl Capability {
    #[allow(dead_code)]
    fn unsupported(reason: AutostartSupportReason) -> Self {
        Self {
            package_kind: AutostartPackageKind::Unknown,
            candidate: None,
            target_eligible: false,
            support_reason: Some(reason),
            warnings: Vec::new(),
        }
    }
}

#[derive(Default)]
pub struct AutostartController(Mutex<()>);

fn tray_available(capability: &TrayCapability) -> bool {
    capability.is_available()
}

fn status_with_tray(tray_is_available: bool) -> AutostartStatus {
    let capability = platform::capability(Some(tray_is_available));
    status_from_capability(capability)
}

fn status_from_capability(capability: Capability) -> AutostartStatus {
    let registration = match platform::backend().and_then(|backend| backend.read()) {
        Ok(registration) => registration,
        Err(error) => {
            tracing::warn!(%error, "autostart registration could not be read");
            return AutostartStatus {
                package_kind: capability.package_kind,
                can_enable: false,
                can_disable: false,
                support_reason: capability.support_reason,
                state: AutostartState::Error,
                state_error: Some(AutostartStateError::RegistrationUnreadable),
                warnings: capability.warnings,
            };
        }
    };

    status_from_registration(capability, registration)
}

fn status_from_registration(
    mut capability: Capability,
    registration: NativeRegistration,
) -> AutostartStatus {
    let (state, can_disable, state_error) = match registration {
        NativeRegistration::Missing => (AutostartState::Off, false, None),
        NativeRegistration::Managed(path) => {
            let is_current = capability
                .candidate
                .as_ref()
                .is_some_and(|candidate| platform::targets_equal(candidate, &path));
            if capability.package_kind == AutostartPackageKind::WindowsDesktop {
                capability.warnings.push(AutostartWarning::SystemMaySuppress);
            }
            (
                if is_current {
                    AutostartState::OnCurrent
                } else {
                    AutostartState::OnDifferentPath
                },
                true,
                None,
            )
        }
        NativeRegistration::Malformed => {
            (AutostartState::Error, false, Some(AutostartStateError::RegistrationMalformed))
        }
    };

    capability.warnings.sort_by_key(|warning| *warning as u8);
    capability.warnings.dedup();
    AutostartStatus {
        package_kind: capability.package_kind,
        can_enable: capability.target_eligible && state != AutostartState::Error,
        can_disable,
        support_reason: capability.support_reason,
        state,
        state_error,
        warnings: capability.warnings,
    }
}

#[tauri::command]
#[allow(
    clippy::needless_pass_by_value,
    reason = "tauri command extractors are passed by value by the macro"
)]
pub fn autostart_status(tray: State<'_, TrayCapabilityState>) -> AutostartStatus {
    status_with_tray(tray_available(&tray.get()))
}

#[tauri::command]
#[allow(
    clippy::needless_pass_by_value,
    reason = "tauri command extractors are passed by value by the macro"
)]
pub fn set_autostart(
    enabled: bool,
    tray: State<'_, TrayCapabilityState>,
    controller: State<'_, AutostartController>,
) -> SetAutostartResult {
    let _guard = controller.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let tray_is_available = tray_available(&tray.get());
    let capability = platform::capability(Some(tray_is_available));
    let before = status_from_capability(capability);
    let allowed = if enabled { before.can_enable } else { before.can_disable };
    if !allowed {
        return SetAutostartResult {
            status: before,
            operation_error: Some(AutostartOperationError::NotAllowed),
        };
    }

    // Re-evaluate immediately before writing so a moved executable or changed runtime
    // environment cannot use a stale settings-page snapshot.
    let capability = platform::capability(Some(tray_is_available));
    if enabled && !capability.target_eligible {
        return SetAutostartResult {
            status: status_from_capability(capability),
            operation_error: Some(AutostartOperationError::NotAllowed),
        };
    }
    let operation = match platform::backend() {
        Ok(backend) if enabled => capability
            .candidate
            .as_ref()
            .ok_or_else(|| "autostart target is unavailable".to_string())
            .and_then(|target| backend.enable(target)),
        Ok(backend) => backend.disable(),
        Err(error) => Err(error),
    };

    let after = status_with_tray(tray_is_available);
    if after.state_error == Some(AutostartStateError::RegistrationUnreadable) {
        return SetAutostartResult {
            status: after,
            operation_error: Some(AutostartOperationError::VerificationFailed),
        };
    }

    let operation_error = match operation {
        Err(error) => {
            tracing::warn!(enabled, %error, "autostart operation failed");
            Some(if enabled {
                AutostartOperationError::WriteFailed
            } else {
                AutostartOperationError::DeleteFailed
            })
        }
        Ok(())
            if (enabled && after.state != AutostartState::OnCurrent)
                || (!enabled && after.state != AutostartState::Off) =>
        {
            Some(AutostartOperationError::VerificationFailed)
        }
        Ok(()) => None,
    };

    SetAutostartResult { status: after, operation_error }
}

/// Background launch validation intentionally ignores tray state because the tray has
/// not been installed yet; setup exits if that installation subsequently fails.
pub fn background_package_supported() -> bool {
    platform::capability(None).target_eligible
}

fn valid_text_path(path: &Path) -> bool {
    path.is_absolute()
        && path
            .to_str()
            .is_some_and(|value| !value.is_empty() && !value.contains(['\0', '\n', '\r']))
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn write_atomic(
    path: &Path,
    contents: &[u8],
    validate: impl Fn(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let parent = path.parent().ok_or_else(|| "registration path has no parent".to_string())?;
    std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    let temp = parent.join(format!(".dinotty-autostart-{}.tmp", uuid::Uuid::new_v4()));
    let result = (|| {
        std::fs::write(&temp, contents).map_err(|error| error.to_string())?;
        validate(&temp)?;
        std::fs::rename(&temp, path).map_err(|error| error.to_string())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result
}

#[cfg(any(target_os = "linux", test))]
fn encode_desktop_exec(path: &Path) -> Result<String, String> {
    if !valid_text_path(path) {
        return Err("executable path cannot be represented in a desktop entry".into());
    }
    let mut exec = String::from("\"");
    // `valid_text_path` already guarantees this is `Some`; binding it keeps
    // the unreachable case on the same error path as the guard above.
    let Some(path_text) = path.to_str() else {
        return Err("executable path cannot be represented in a desktop entry".into());
    };
    for character in path_text.chars() {
        match character {
            '"' | '\\' | '`' | '$' => {
                exec.push('\\');
                exec.push(character);
            }
            '%' => exec.push_str("%%"),
            _ => exec.push(character),
        }
    }
    exec.push_str("\" ");
    exec.push_str(BACKGROUND_ARG);

    let mut value = String::with_capacity(exec.len());
    for character in exec.chars() {
        match character {
            '\\' => value.push_str("\\\\"),
            _ => value.push(character),
        }
    }
    Ok(value)
}

#[cfg(any(target_os = "linux", test))]
fn decode_desktop_value(value: &str) -> Result<String, String> {
    let mut decoded = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(character) = chars.next() {
        if character != '\\' {
            decoded.push(character);
            continue;
        }
        match chars.next() {
            Some('\\') => decoded.push('\\'),
            Some('s') => decoded.push(' '),
            Some('n') => decoded.push('\n'),
            Some('t') => decoded.push('\t'),
            Some('r') => decoded.push('\r'),
            _ => return Err("invalid desktop entry escape".into()),
        }
    }
    Ok(decoded)
}

#[cfg(any(target_os = "linux", test))]
fn decode_desktop_exec(value: &str) -> Result<PathBuf, String> {
    let value = decode_desktop_value(value)?;
    let suffix = format!("\" {BACKGROUND_ARG}");
    if !value.starts_with('"') || !value.ends_with(&suffix) {
        return Err("desktop Exec must contain one quoted path and --background".into());
    }
    let encoded = &value[1..value.len() - suffix.len()];
    let mut path = String::with_capacity(encoded.len());
    let mut chars = encoded.chars();
    while let Some(character) = chars.next() {
        match character {
            '\\' => match chars.next() {
                Some(next @ ('"' | '\\' | '`' | '$')) => path.push(next),
                _ => return Err("invalid desktop Exec quoting".into()),
            },
            '%' => match chars.next() {
                Some('%') => path.push('%'),
                _ => return Err("desktop Exec contains a field code".into()),
            },
            _ => path.push(character),
        }
    }
    let path = PathBuf::from(path);
    if valid_text_path(&path) {
        Ok(path)
    } else {
        Err("desktop Exec path is invalid".into())
    }
}

#[cfg(target_os = "windows")]
#[path = "autostart/windows.rs"]
mod platform;

#[cfg(target_os = "macos")]
#[path = "autostart/macos.rs"]
mod platform;

#[cfg(target_os = "linux")]
#[path = "autostart/linux.rs"]
mod platform;

#[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
#[path = "autostart/other.rs"]
mod platform;

#[cfg(test)]
#[path = "autostart_tests.rs"]
mod tests;
