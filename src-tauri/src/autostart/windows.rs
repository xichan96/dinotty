#[allow(
    clippy::wildcard_imports,
    reason = "platform backend reuses the parent module's shared autostart types"
)]
use super::*;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::{Component, Prefix};
use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
use windows_sys::Win32::System::WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOVABLE};
use winreg::enums::{HKEY_CURRENT_USER, REG_SZ};
use winreg::RegKey;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "Dinotty";
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Dinotty";

pub(super) struct WindowsBackend;

impl AutostartBackend for WindowsBackend {
    fn read(&self) -> Result<NativeRegistration, String> {
        let current_user = RegKey::predef(HKEY_CURRENT_USER);
        let key = match current_user.open_subkey(RUN_KEY) {
            Ok(key) => key,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(NativeRegistration::Missing)
            }
            Err(error) => return Err(error.to_string()),
        };
        let raw = match key.get_raw_value(RUN_VALUE) {
            Ok(raw) => raw,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(NativeRegistration::Missing)
            }
            Err(error) => return Err(error.to_string()),
        };
        if raw.vtype != REG_SZ {
            return Ok(NativeRegistration::Malformed);
        }
        let Some(command) = decode_reg_sz(&raw.bytes) else {
            return Ok(NativeRegistration::Malformed);
        };
        Ok(match parse_windows_command(&command) {
            Ok(path) => NativeRegistration::Managed(path),
            Err(_) => NativeRegistration::Malformed,
        })
    }

    fn enable(&self, target: &AutostartTarget) -> Result<(), String> {
        if target.package_kind != AutostartPackageKind::WindowsDesktop {
            return Err("target package does not belong to the Windows backend".into());
        }
        let command = format_windows_command(&target.executable)?;
        let current_user = RegKey::predef(HKEY_CURRENT_USER);
        let (key, _) = current_user.create_subkey(RUN_KEY).map_err(|error| error.to_string())?;
        key.set_value(RUN_VALUE, &command).map_err(|error| error.to_string())
    }

    fn disable(&self) -> Result<(), String> {
        let current_user = RegKey::predef(HKEY_CURRENT_USER);
        let key = current_user
            .open_subkey_with_flags(RUN_KEY, winreg::enums::KEY_SET_VALUE)
            .map_err(|error| error.to_string())?;
        key.delete_value(RUN_VALUE).map_err(|error| error.to_string())
    }
}

// The `Result` is the signature every platform module shares; constructing
// the Windows backend has nothing that can fail.
#[allow(
    clippy::unnecessary_wraps,
    reason = "the return type is the signature shared by every platform backend"
)]
pub(super) fn backend() -> Result<Box<dyn AutostartBackend>, String> {
    Ok(Box::new(WindowsBackend))
}

pub(super) fn capability(_tray_available: Option<bool>) -> Capability {
    let executable = match std::env::current_exe() {
        Ok(path) if valid_text_path(&path) && path.is_file() => path,
        _ => {
            return Capability {
                package_kind: AutostartPackageKind::WindowsDesktop,
                candidate: None,
                target_eligible: false,
                support_reason: Some(AutostartSupportReason::ExecutablePathUnavailable),
                warnings: vec![AutostartWarning::PathMoveBreaksRegistration],
            }
        }
    };
    let candidate = AutostartTarget {
        package_kind: AutostartPackageKind::WindowsDesktop,
        executable: executable.clone(),
    };
    let mut warnings = Vec::new();
    if !is_nsis_install(&executable) {
        warnings.push(AutostartWarning::PathMoveBreaksRegistration);
    }
    match drive_type(&executable) {
        Some(DRIVE_FIXED) => Capability {
            package_kind: AutostartPackageKind::WindowsDesktop,
            candidate: Some(candidate),
            target_eligible: true,
            support_reason: None,
            warnings,
        },
        Some(DRIVE_REMOVABLE) => {
            warnings.push(AutostartWarning::RemovableVolumeMayBeUnavailable);
            Capability {
                package_kind: AutostartPackageKind::WindowsDesktop,
                candidate: Some(candidate),
                target_eligible: true,
                support_reason: None,
                warnings,
            }
        }
        // Any other drive type (network, optical, RAM disk, unknown) or a
        // path whose drive cannot be resolved may disappear under a running
        // app: registration is offered, but not targeted by default.
        _ => Capability {
            package_kind: AutostartPackageKind::WindowsDesktop,
            candidate: Some(candidate),
            target_eligible: false,
            support_reason: Some(AutostartSupportReason::UnstableInstallLocation),
            warnings,
        },
    }
}

pub(super) fn targets_equal(candidate: &AutostartTarget, registered: &Path) -> bool {
    windows_path_key(&candidate.executable) == windows_path_key(registered)
}

fn format_windows_command(path: &Path) -> Result<String, String> {
    let is_exe = path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"));
    if !valid_text_path(path) || !is_exe || path.to_str().is_some_and(|value| value.contains('"')) {
        return Err("invalid Windows executable path".into());
    }
    // `valid_text_path` already guarantees `to_str()` is `Some`; bind it
    // once so the command is built from the text that was validated.
    let path_text = path.to_str().ok_or_else(|| "invalid Windows executable path".to_string())?;
    Ok(format!("\"{path_text}\" {BACKGROUND_ARG}"))
}

fn parse_windows_command(command: &str) -> Result<PathBuf, String> {
    let suffix = format!("\" {BACKGROUND_ARG}");
    if !command.starts_with('"') || !command.ends_with(&suffix) {
        return Err("invalid managed command".into());
    }
    let path = PathBuf::from(&command[1..command.len() - suffix.len()]);
    let is_exe = path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"));
    if valid_text_path(&path) && is_exe && path.to_str().is_some_and(|value| !value.contains('"')) {
        Ok(path)
    } else {
        Err("invalid managed executable path".into())
    }
}

fn decode_reg_sz(bytes: &[u8]) -> Option<String> {
    if !bytes.len().is_multiple_of(2) {
        return None;
    }
    let mut units =
        bytes.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect::<Vec<_>>();
    if units.last() == Some(&0) {
        units.pop();
    }
    if units.contains(&0) {
        return None;
    }
    String::from_utf16(&units).ok()
}

fn drive_type(path: &Path) -> Option<u32> {
    let letter = match path.components().next()? {
        Component::Prefix(prefix) => match prefix.kind() {
            Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => letter,
            _ => return None,
        },
        _ => return None,
    };
    let root = [u16::from(letter), u16::from(b':'), u16::from(b'\\'), 0];
    Some(unsafe { GetDriveTypeW(root.as_ptr()) })
}

fn windows_path_key(path: &Path) -> String {
    let normalized = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let value = normalized.as_os_str().encode_wide().collect::<Vec<_>>();
    let mut value = String::from_utf16_lossy(&value).replace('/', "\\");
    if let Some(stripped) = value.strip_prefix(r"\\?\") {
        value = stripped.to_string();
    }
    value.to_lowercase()
}

fn is_nsis_install(executable: &Path) -> bool {
    let current_user = RegKey::predef(HKEY_CURRENT_USER);
    let Ok(key) = current_user.open_subkey(UNINSTALL_KEY) else {
        return false;
    };
    let Ok(raw): Result<winreg::RegValue, _> = key.get_raw_value("InstallLocation") else {
        return false;
    };
    if raw.vtype != REG_SZ {
        return false;
    }
    let Some(location) = decode_reg_sz(&raw.bytes) else {
        return false;
    };
    let location =
        location.strip_prefix('"').and_then(|v| v.strip_suffix('"')).unwrap_or(&location);
    let installed_exe = PathBuf::from(location).join(format!("{}.exe", env!("CARGO_PKG_NAME")));
    windows_path_key(executable) == windows_path_key(&installed_exe)
}

#[cfg(test)]
#[path = "platform/windows_tests.rs"]
mod tests;
