#[allow(
    clippy::wildcard_imports,
    reason = "platform backend reuses the parent module's shared autostart types"
)]
use super::*;
use std::collections::BTreeMap;
use std::os::unix::fs::{MetadataExt, PermissionsExt};

const DESKTOP_NAME: &str = "dinotty.desktop";

pub(super) struct LinuxBackend {
    path: PathBuf,
}

impl AutostartBackend for LinuxBackend {
    fn read(&self) -> Result<NativeRegistration, String> {
        read_desktop_file(&self.path)
    }

    fn enable(&self, target: &AutostartTarget) -> Result<(), String> {
        if !matches!(
            target.package_kind,
            AutostartPackageKind::LinuxDeb | AutostartPackageKind::LinuxAppImage
        ) {
            return Err("target package does not belong to the Linux backend".into());
        }
        let exec = encode_desktop_exec(&target.executable)?;
        let contents = format!(
            "[Desktop Entry]\nType=Application\nName=Dinotty\nExec={exec}\nTerminal=false\nX-Dinotty-Autostart=true\n"
        );
        write_atomic(&self.path, contents.as_bytes(), |path| match read_desktop_file(path)? {
            NativeRegistration::Managed(_) => Ok(()),
            _ => Err("generated desktop entry failed validation".into()),
        })
    }

    fn disable(&self) -> Result<(), String> {
        std::fs::remove_file(&self.path).map_err(|error| error.to_string())
    }
}

pub(super) fn backend() -> Result<Box<dyn AutostartBackend>, String> {
    Ok(Box::new(LinuxBackend { path: autostart_path()? }))
}

pub(super) fn capability(tray_available: Option<bool>) -> Capability {
    let appimage_attempt =
        std::env::var_os("APPIMAGE").is_some() || std::env::var_os("APPDIR").is_some();
    if appimage_attempt {
        return appimage_capability(tray_available);
    }

    let fixed = PathBuf::from("/usr/bin").join(env!("CARGO_PKG_NAME"));
    let Ok(current) = std::env::current_exe() else {
        return Capability::unsupported(AutostartSupportReason::ExecutablePathUnavailable);
    };
    if current != fixed {
        return Capability::unsupported(AutostartSupportReason::UnsupportedPackage);
    }
    let candidate =
        AutostartTarget { package_kind: AutostartPackageKind::LinuxDeb, executable: fixed.clone() };
    let xdg_available = autostart_path().is_ok();
    let identity_matches = same_file(&current, &fixed);
    let tray_ok = tray_available.unwrap_or(true);
    let eligible = identity_matches && xdg_available && tray_ok;
    Capability {
        package_kind: AutostartPackageKind::LinuxDeb,
        candidate: Some(candidate),
        target_eligible: eligible,
        support_reason: if !identity_matches {
            Some(AutostartSupportReason::ExecutablePathUnavailable)
        } else if !xdg_available {
            Some(AutostartSupportReason::HomeDirectoryUnavailable)
        } else if !tray_ok {
            Some(AutostartSupportReason::TrayUnavailable)
        } else {
            None
        },
        warnings: vec![AutostartWarning::DesktopEnvironmentDependent],
    }
}

fn appimage_capability(tray_available: Option<bool>) -> Capability {
    let invalid = || Capability {
        package_kind: AutostartPackageKind::LinuxAppImage,
        candidate: None,
        target_eligible: false,
        support_reason: Some(AutostartSupportReason::RuntimeEvidenceInvalid),
        warnings: vec![
            AutostartWarning::PathMoveBreaksRegistration,
            AutostartWarning::DesktopEnvironmentDependent,
        ],
    };
    let (Some(image), Some(appdir)) = (std::env::var_os("APPIMAGE"), std::env::var_os("APPDIR"))
    else {
        return invalid();
    };
    let image = PathBuf::from(image);
    let appdir = PathBuf::from(appdir);
    let Ok(current) = std::env::current_exe() else {
        return invalid();
    };
    let runtime_valid = valid_text_path(&image)
        && image.is_file()
        && image.metadata().is_ok_and(|metadata| metadata.permissions().mode() & 0o111 != 0)
        && appdir.is_absolute()
        && appdir.is_dir()
        && appdir.canonicalize().is_ok_and(|appdir| {
            current.canonicalize().is_ok_and(|current| current.starts_with(appdir))
        });
    if !runtime_valid {
        return invalid();
    }
    let candidate =
        AutostartTarget { package_kind: AutostartPackageKind::LinuxAppImage, executable: image };
    let xdg_available = autostart_path().is_ok();
    let tray_ok = tray_available.unwrap_or(true);
    Capability {
        package_kind: AutostartPackageKind::LinuxAppImage,
        candidate: Some(candidate),
        target_eligible: xdg_available && tray_ok,
        support_reason: if !xdg_available {
            Some(AutostartSupportReason::HomeDirectoryUnavailable)
        } else if !tray_ok {
            Some(AutostartSupportReason::TrayUnavailable)
        } else {
            None
        },
        warnings: vec![
            AutostartWarning::PathMoveBreaksRegistration,
            AutostartWarning::DesktopEnvironmentDependent,
        ],
    }
}

pub(super) fn targets_equal(candidate: &AutostartTarget, registered: &Path) -> bool {
    same_file(&candidate.executable, registered) || candidate.executable == registered
}

fn same_file(left: &Path, right: &Path) -> bool {
    let (Ok(left), Ok(right)) = (left.metadata(), right.metadata()) else {
        return false;
    };
    left.dev() == right.dev() && left.ino() == right.ino()
}

fn autostart_path() -> Result<PathBuf, String> {
    if let Some(config) = std::env::var_os("XDG_CONFIG_HOME") {
        let config = PathBuf::from(config);
        if !config.is_absolute() {
            return Err("XDG_CONFIG_HOME must be absolute".into());
        }
        return Ok(config.join("autostart").join(DESKTOP_NAME));
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or_else(|| "home directory is unavailable".to_string())?;
    Ok(home.join(".config/autostart").join(DESKTOP_NAME))
}

fn read_desktop_file(path: &Path) -> Result<NativeRegistration, String> {
    if !path.exists() {
        return Ok(NativeRegistration::Missing);
    }
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    let Ok(contents) = std::str::from_utf8(&bytes) else {
        return Ok(NativeRegistration::Malformed);
    };
    let mut lines = contents.lines();
    if lines.next() != Some("[Desktop Entry]") {
        return Ok(NativeRegistration::Malformed);
    }
    let mut fields = BTreeMap::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return Ok(NativeRegistration::Malformed);
        };
        if fields.insert(key, value).is_some() {
            return Ok(NativeRegistration::Malformed);
        }
    }
    if fields.len() != 5
        || fields.get("Type") != Some(&"Application")
        || fields.get("Name") != Some(&"Dinotty")
        || fields.get("Terminal") != Some(&"false")
        || fields.get("X-Dinotty-Autostart") != Some(&"true")
    {
        return Ok(NativeRegistration::Malformed);
    }
    let Some(exec) = fields.get("Exec") else {
        return Ok(NativeRegistration::Malformed);
    };
    Ok(match decode_desktop_exec(exec) {
        Ok(path) => NativeRegistration::Managed(path),
        Err(_) => NativeRegistration::Malformed,
    })
}

#[cfg(test)]
#[path = "platform/linux_tests.rs"]
mod tests;
