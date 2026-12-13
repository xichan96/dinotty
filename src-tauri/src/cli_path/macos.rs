#[allow(
    clippy::wildcard_imports,
    reason = "platform module reuses the parent module's shared CLI types"
)]
use super::*;
use dinotty_server::platform::process::CommandNoWindowExt;

const INSTALL_DIR: &str = "/usr/local/bin";

pub(super) fn status(cli: &Path) -> CliPathStatus {
    let mut status = base_status(CliPathPlatform::Macos, cli);
    let target = Path::new(INSTALL_DIR).join(CLI_FILE_NAME);
    status.install_path = path_string(&target);
    status.installed = symlink_resolves_to(&target, cli);
    status.requires_admin = !dir_writable(Path::new(INSTALL_DIR));

    let lookup = find_command(&search_dirs(), cli);
    let mut reason = None;
    if let Some((path, matched)) = lookup {
        status.command_path = path_string(&path);
        match matched {
            CommandMatch::Ours => status.on_path = true,
            CommandMatch::Other => reason = Some(CliPathSupportReason::CommandConflict),
        }
    }
    if reason.is_none() && !install_location_ok() {
        reason = Some(CliPathSupportReason::UnstableInstallLocation);
    }
    status.support_reason = reason;
    status.can_install = !status.on_path && status.support_reason.is_none();
    status
}

pub(super) fn install(cli: &Path, prompt: Option<&str>) -> Result<(), InstallError> {
    let target = Path::new(INSTALL_DIR).join(CLI_FILE_NAME);
    if let Ok(metadata) = std::fs::symlink_metadata(&target) {
        if !metadata.file_type().is_symlink() {
            return Err(InstallError::NotAllowed);
        }
        if symlink_resolves_to(&target, cli)
            || std::fs::read_link(&target).is_ok_and(|path| path == cli)
        {
            return Ok(());
        }
        // A dangling link is usually an older app location; replacing it is
        // the whole point of "repair". A link to another live binary is not
        // ours to overwrite.
        if std::fs::canonicalize(&target).is_ok() {
            return Err(InstallError::NotAllowed);
        }
        let _ = std::fs::remove_file(&target);
    }

    match std::os::unix::fs::symlink(cli, &target) {
        Ok(()) => verify(&target, cli),
        Err(error)
            if matches!(
                error.kind(),
                std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::NotFound
            ) =>
        {
            elevated_symlink(cli, &target, prompt)?;
            verify(&target, cli)
        }
        Err(error) => {
            // A concurrent install may have won the race.
            if symlink_resolves_to(&target, cli) {
                return Ok(());
            }
            // Replacing a dangling link can fail on permissions before the
            // privileged path gets a chance; `ln -sfn` handles that.
            if std::fs::symlink_metadata(&target).is_ok() {
                elevated_symlink(cli, &target, prompt)?;
                return verify(&target, cli);
            }
            Err(InstallError::Failed(error.to_string()))
        }
    }
}

fn verify(target: &Path, cli: &Path) -> Result<(), InstallError> {
    if symlink_resolves_to(target, cli) {
        Ok(())
    } else {
        Err(InstallError::Failed("symlink verification failed".into()))
    }
}

fn symlink_resolves_to(link: &Path, cli: &Path) -> bool {
    std::fs::canonicalize(link)
        .is_ok_and(|resolved| std::fs::canonicalize(cli).is_ok_and(|cli| resolved == cli))
}

fn search_dirs() -> Vec<PathBuf> {
    let mut dirs = env_search_dirs();
    dirs.push(PathBuf::from(INSTALL_DIR));
    dirs.push(PathBuf::from("/opt/homebrew/bin"));
    if let Some(home) = home_dir() {
        // A `cargo install`ed or user-local copy also means the command is
        // already callable; do not overwrite it from a first-launch prompt.
        dirs.push(home.join(".cargo/bin"));
        dirs.push(home.join(".local/bin"));
    }
    dirs.push(PathBuf::from("/usr/bin"));
    dirs.push(PathBuf::from("/bin"));
    dedup_dirs(dirs)
}

fn install_location_ok() -> bool {
    let Ok(executable) = std::env::current_exe() else {
        return false;
    };
    let Some(bundle) = executable
        .ancestors()
        .find(|path| path.extension().is_some_and(|extension| extension == "app"))
    else {
        return false;
    };
    if !executable.starts_with(bundle.join("Contents/MacOS")) {
        return false;
    }
    let installed = bundle.starts_with("/Applications")
        || home_dir().is_some_and(|home| bundle.starts_with(home.join("Applications")));
    let translocated = bundle.to_string_lossy().contains("/AppTranslocation/");
    installed && !translocated
}

fn elevated_symlink(
    source: &Path,
    target: &Path,
    prompt: Option<&str>,
) -> Result<(), InstallError> {
    let dir = target
        .parent()
        .ok_or_else(|| InstallError::Failed("install directory is unavailable".into()))?;
    // Arguments reach osascript directly, so paths and the prompt are never
    // interpolated into shell or AppleScript source; `quoted form of` does
    // the shell quoting inside the privileged command.
    let script = "on run argv\n\
            do shell script (\"mkdir -p \" & quoted form of item 1 of argv & \" && ln -sfn \" & quoted form of item 2 of argv & \" \" & quoted form of item 3 of argv) with administrator privileges with prompt (item 4 of argv)\n\
            end run";
    let output = std::process::Command::new("/usr/bin/osascript")
        .no_window_with_stdio()
        .arg("-e")
        .arg(script)
        .arg(dir)
        .arg(source)
        .arg(target)
        .arg(prompt.unwrap_or("Dinotty wants to add the dinotty command to PATH."))
        .output()
        .map_err(|error| InstallError::Failed(error.to_string()))?;
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    // -128 is AppleScript's user-canceled error; the localized message may
    // not contain the English word.
    if stderr.to_lowercase().contains("cancel") || stderr.contains("-128") {
        Err(InstallError::Canceled)
    } else {
        Err(InstallError::Failed(stderr.trim().to_string()))
    }
}
