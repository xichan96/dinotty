#[allow(
    clippy::wildcard_imports,
    reason = "platform backend reuses the parent module's shared autostart types"
)]
use super::*;
use plist::{Dictionary, Value};
use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;

const LABEL: &str = "com.dinotty.terminal.autostart";
const PLIST_NAME: &str = "com.dinotty.terminal.autostart.plist";

pub(super) struct MacosBackend {
    path: PathBuf,
}

impl AutostartBackend for MacosBackend {
    fn read(&self) -> Result<NativeRegistration, String> {
        read_plist(&self.path)
    }

    fn enable(&self, target: &AutostartTarget) -> Result<(), String> {
        if target.package_kind != AutostartPackageKind::MacosInstalledApp {
            return Err("target package does not belong to the macOS backend".into());
        }
        let mut dictionary = Dictionary::new();
        dictionary.insert("Label".into(), Value::String(LABEL.into()));
        dictionary.insert("RunAtLoad".into(), Value::Boolean(true));
        dictionary.insert("KeepAlive".into(), Value::Boolean(false));
        dictionary.insert(
            "ProgramArguments".into(),
            Value::Array(vec![
                Value::String(
                    target.executable.to_str().ok_or("executable path is not valid UTF-8")?.into(),
                ),
                Value::String(BACKGROUND_ARG.into()),
            ]),
        );
        let mut bytes = Vec::new();
        Value::Dictionary(dictionary)
            .to_writer_xml(&mut bytes)
            .map_err(|error| error.to_string())?;
        write_atomic(&self.path, &bytes, |path| match read_plist(path)? {
            NativeRegistration::Managed(_) => Ok(()),
            _ => Err("generated LaunchAgent failed validation".into()),
        })
    }

    fn disable(&self) -> Result<(), String> {
        std::fs::remove_file(&self.path).map_err(|error| error.to_string())
    }
}

pub(super) fn backend() -> Result<Box<dyn AutostartBackend>, String> {
    let home = home_dir().ok_or_else(|| "home directory is unavailable".to_string())?;
    Ok(Box::new(MacosBackend { path: home.join("Library/LaunchAgents").join(PLIST_NAME) }))
}

pub(super) fn capability(_tray_available: Option<bool>) -> Capability {
    let executable = match std::env::current_exe() {
        Ok(path) if valid_text_path(&path) && path.is_file() => path,
        _ => return Capability::unsupported(AutostartSupportReason::ExecutablePathUnavailable),
    };
    let Some(bundle) = executable
        .ancestors()
        .find(|path| path.extension().is_some_and(|extension| extension == "app"))
    else {
        return Capability::unsupported(AutostartSupportReason::UnsupportedPackage);
    };
    let valid_bundle_executable = executable.starts_with(bundle.join("Contents/MacOS"));
    let candidate = AutostartTarget {
        package_kind: AutostartPackageKind::MacosInstalledApp,
        executable: executable.clone(),
    };
    let home = home_dir();
    let installed = bundle.starts_with("/Applications")
        || home.as_ref().is_some_and(|home| bundle.starts_with(home.join("Applications")));
    let translocated = bundle.to_string_lossy().contains("/AppTranslocation/");
    let launch_agents_available = home.is_some();
    let writable_volume = !volume_is_read_only(bundle).unwrap_or(true);
    let eligible = valid_bundle_executable
        && installed
        && !translocated
        && launch_agents_available
        && writable_volume;
    Capability {
        package_kind: AutostartPackageKind::MacosInstalledApp,
        candidate: Some(candidate),
        target_eligible: eligible,
        support_reason: if !launch_agents_available {
            Some(AutostartSupportReason::HomeDirectoryUnavailable)
        } else if !eligible {
            Some(AutostartSupportReason::UnstableInstallLocation)
        } else {
            None
        },
        warnings: Vec::new(),
    }
}

pub(super) fn targets_equal(candidate: &AutostartTarget, registered: &Path) -> bool {
    candidate.executable.canonicalize().unwrap_or_else(|_| candidate.executable.clone())
        == registered.canonicalize().unwrap_or_else(|_| registered.to_path_buf())
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from).filter(|path| path.is_absolute())
}

fn volume_is_read_only(path: &Path) -> Result<bool, String> {
    let path = CString::new(path.as_os_str().as_bytes()).map_err(|error| error.to_string())?;
    let mut info = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    let result = unsafe { libc::statvfs(path.as_ptr(), info.as_mut_ptr()) };
    if result != 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    let info = unsafe { info.assume_init() };
    Ok(info.f_flag & libc::MNT_RDONLY as libc::c_ulong != 0)
}

fn read_plist(path: &Path) -> Result<NativeRegistration, String> {
    if !path.exists() {
        return Ok(NativeRegistration::Missing);
    }
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    let Ok(value) = Value::from_reader(std::io::Cursor::new(bytes)) else {
        return Ok(NativeRegistration::Malformed);
    };
    let Some(dictionary) = value.as_dictionary() else {
        return Ok(NativeRegistration::Malformed);
    };
    if dictionary.len() != 4
        || dictionary.get("Label").and_then(Value::as_string) != Some(LABEL)
        || dictionary.get("RunAtLoad").and_then(Value::as_boolean) != Some(true)
        || dictionary.get("KeepAlive").and_then(Value::as_boolean) != Some(false)
    {
        return Ok(NativeRegistration::Malformed);
    }
    let Some(arguments) = dictionary.get("ProgramArguments").and_then(Value::as_array) else {
        return Ok(NativeRegistration::Malformed);
    };
    if arguments.len() != 2 || arguments[1].as_string() != Some(BACKGROUND_ARG) {
        return Ok(NativeRegistration::Malformed);
    }
    let Some(path) = arguments[0].as_string().map(PathBuf::from) else {
        return Ok(NativeRegistration::Malformed);
    };
    Ok(if valid_text_path(&path) {
        NativeRegistration::Managed(path)
    } else {
        NativeRegistration::Malformed
    })
}

#[cfg(test)]
#[path = "platform/macos_tests.rs"]
mod tests;
