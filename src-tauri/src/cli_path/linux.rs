#[allow(
    clippy::wildcard_imports,
    reason = "platform module reuses the parent module's shared CLI types"
)]
use super::*;
use std::os::unix::fs::PermissionsExt;

pub(super) fn deb_status(cli: &Path) -> CliPathStatus {
    let mut status = base_status(CliPathPlatform::LinuxDeb, cli);
    status.install_path = path_string(cli);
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
    status
}

pub(super) fn appimage_status(cli: &Path) -> CliPathStatus {
    let mut status = base_status(CliPathPlatform::LinuxAppImage, cli);
    let Some(target) = appimage_target() else {
        status.support_reason = Some(CliPathSupportReason::HomeDirectoryUnavailable);
        return status;
    };
    status.install_path = path_string(&target);
    status.installed = target.is_file();

    let lookup = find_command(&search_dirs(), &target);
    match lookup {
        Some((path, CommandMatch::Ours)) => {
            status.on_path = true;
            status.command_path = path_string(&path);
        }
        Some((path, CommandMatch::Other)) => {
            status.command_path = path_string(&path);
            status.support_reason = Some(CliPathSupportReason::CommandConflict);
        }
        None if status.installed => {
            status.support_reason = Some(CliPathSupportReason::PathDirectoryNotOnPath);
        }
        None => {}
    }
    // Reinstalling is meaningful on an AppImage even when the command is
    // already on PATH: the extracted copy is stale after an app upgrade.
    status.can_install = status.support_reason != Some(CliPathSupportReason::CommandConflict)
        && status.support_reason != Some(CliPathSupportReason::HomeDirectoryUnavailable);
    status
}

pub(super) fn install_appimage(cli: &Path) -> Result<(), InstallError> {
    let target = appimage_target().ok_or(InstallError::NotAllowed)?;
    let dir = target
        .parent()
        .ok_or_else(|| InstallError::Failed("install directory is unavailable".into()))?;
    std::fs::create_dir_all(dir).map_err(|error| InstallError::Failed(error.to_string()))?;
    let temp = dir.join(format!(".dinotty-cli-{}.tmp", uuid::Uuid::new_v4()));
    let result = (|| {
        std::fs::copy(cli, &temp).map_err(|error| InstallError::Failed(error.to_string()))?;
        std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o755))
            .map_err(|error| InstallError::Failed(error.to_string()))?;
        std::fs::rename(&temp, &target).map_err(|error| InstallError::Failed(error.to_string()))
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result?;
    if target.is_file() {
        Ok(())
    } else {
        Err(InstallError::Failed("copied command is missing".into()))
    }
}

fn appimage_target() -> Option<PathBuf> {
    let home = home_dir()?;
    let local = home.join(".local/bin");
    let dirs = search_dirs();
    if dirs.iter().any(|dir| same_file(dir, &local) || dir == &local) {
        return Some(local.join(CLI_FILE_NAME));
    }
    // Prefer any user-writable directory the shell already searches, so the
    // copy works without asking the user to edit PATH.
    let target_dir =
        dirs.into_iter().find(|dir| dir.starts_with(&home) && dir.is_dir() && dir_writable(dir));
    Some(target_dir.map_or_else(|| local.join(CLI_FILE_NAME), |dir| dir.join(CLI_FILE_NAME)))
}

fn search_dirs() -> Vec<PathBuf> {
    let mut dirs = env_search_dirs();
    if let Some(home) = home_dir() {
        dirs.push(home.join(".local/bin"));
    }
    dirs.push(PathBuf::from("/usr/local/bin"));
    dirs.push(PathBuf::from("/usr/bin"));
    dedup_dirs(dirs)
}
