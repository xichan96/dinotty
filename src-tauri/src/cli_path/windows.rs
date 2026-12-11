#[allow(
    clippy::wildcard_imports,
    reason = "platform module reuses the parent module's shared CLI types"
)]
use super::*;
use std::io;
use winreg::enums::{
    RegType, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_SET_VALUE, REG_EXPAND_SZ, REG_SZ,
};
use winreg::RegKey;

const ENVIRONMENT_KEY: &str = "Environment";
const PATH_VALUE: &str = "Path";

pub(super) fn status(cli: &Path) -> CliPathStatus {
    let mut status = base_status(CliPathPlatform::Windows, cli);
    let Some(dir) = cli.parent() else {
        status.support_reason = Some(CliPathSupportReason::UnsupportedPlatform);
        return status;
    };
    status.install_path = path_string(dir);
    status.installed = cli.is_file();

    let lookup = find_command(&search_dirs(), cli);
    if let Some((path, matched)) = lookup {
        status.command_path = path_string(&path);
        match matched {
            CommandMatch::Ours => status.on_path = true,
            CommandMatch::Other => {
                status.support_reason = Some(CliPathSupportReason::CommandConflict);
            }
        }
    }
    status.can_install = !status.on_path && status.support_reason.is_none();
    status
}

pub(super) fn install(cli: &Path) -> Result<(), InstallError> {
    let dir = cli.parent().ok_or(InstallError::NotAllowed)?;
    let (path, value_kind) = read_user_path()?;
    let updated = append_path_entry(&path, dir, ';', true);
    if updated == path {
        return Ok(());
    }
    write_user_path(&updated, value_kind)?;
    broadcast_environment_change();
    Ok(())
}

fn search_dirs() -> Vec<PathBuf> {
    let mut dirs = env_search_dirs();
    for raw in [read_user_path().ok().map(|(value, _)| value), machine_path()] {
        if let Some(raw) = raw {
            dirs.extend(
                raw.split(';')
                    .map(str::trim)
                    .map(|item| item.trim_matches('"'))
                    .filter(|item| !item.is_empty())
                    .map(PathBuf::from),
            );
        }
    }
    dedup_dirs(dirs)
}

fn read_user_path() -> Result<(String, RegType), InstallError> {
    read_path(HKEY_CURRENT_USER)
}

fn machine_path() -> Option<String> {
    read_path(HKEY_LOCAL_MACHINE).ok().map(|(value, _)| value)
}

fn read_path(hive: winreg::HKEY) -> Result<(String, RegType), InstallError> {
    let root = RegKey::predef(hive);
    let key = match root.open_subkey(ENVIRONMENT_KEY) {
        Ok(key) => key,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok((String::new(), REG_EXPAND_SZ));
        }
        Err(error) => return Err(InstallError::Failed(error.to_string())),
    };
    match key.get_raw_value(PATH_VALUE) {
        Ok(raw) => {
            let value = decode_reg_sz(&raw.bytes)
                .ok_or_else(|| InstallError::Failed("PATH is not valid UTF-16".into()))?;
            let kind = if raw.vtype == REG_SZ { REG_SZ } else { REG_EXPAND_SZ };
            Ok((value, kind))
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok((String::new(), REG_EXPAND_SZ)),
        Err(error) => Err(InstallError::Failed(error.to_string())),
    }
}

fn write_user_path(value: &str, value_kind: RegType) -> Result<(), InstallError> {
    let root = RegKey::predef(HKEY_CURRENT_USER);
    let key = root
        .open_subkey_with_flags(ENVIRONMENT_KEY, KEY_SET_VALUE)
        .or_else(|_| root.create_subkey(ENVIRONMENT_KEY).map(|(key, _)| key))
        .map_err(|error| InstallError::Failed(error.to_string()))?;
    let mut bytes = Vec::with_capacity((value.len() + 1) * 2);
    for unit in value.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes.extend_from_slice(&0u16.to_le_bytes());
    key.set_raw_value(PATH_VALUE, &winreg::RegValue { bytes, vtype: value_kind })
        .map_err(|error| InstallError::Failed(error.to_string()))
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

fn broadcast_environment_change() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE,
    };
    let parameter = "Environment\0".encode_utf16().collect::<Vec<_>>();
    let mut result = 0usize;
    // SAFETY: the message and its wide-string parameter are valid for the
    // duration of the call; the result pointer is a live stack slot.
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            0,
            parameter.as_ptr() as isize,
            SMTO_ABORTIFHUNG,
            5000,
            &mut result,
        );
    }
}
