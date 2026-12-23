use portable_pty::CommandBuilder;

#[cfg(not(windows))]
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, PartialEq, Eq)]
struct LocalePlan {
    remove_lc_all: bool,
    remove_lc_ctype: bool,
    remove_lang: bool,
    set_lang: bool,
}

/// Apply environment variables that describe Dinotty's terminal capabilities.
///
/// `CommandBuilder` owns a snapshot of the child environment, so locale
/// decisions are made against the environment that will actually reach the
/// PTY rather than against the mutable process-wide environment.
pub fn configure_terminal_environment(cmd: &mut CommandBuilder) {
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    cmd.env("TERM_PROGRAM", "dinotty");
    cmd.env("TERM_PROGRAM_VERSION", env!("CARGO_PKG_VERSION"));
    // Inline image support advertised to TUI applications (iTerm2 OSC 1337).
    // DINOTTY_IMAGE_PROTOCOL is Dinotty's explicit capability signal;
    // LC_TERMINAL is the iTerm2 convention that existing tools (chafa, viu,
    // ...) already probe for iTerm2 inline image support.
    cmd.env("DINOTTY_IMAGE_PROTOCOL", "iterm2");
    cmd.env("LC_TERMINAL", "iTerm2");

    // Native Windows shells manage their own locale configuration. WSL is
    // launched by a native Windows process too, so its distribution remains
    // the authority for locale variables.
    #[cfg(not(windows))]
    apply_locale(cmd);
}

#[cfg(not(windows))]
fn apply_locale(cmd: &mut CommandBuilder) {
    let lc_all = env_value(cmd, "LC_ALL");
    let lc_ctype = env_value(cmd, "LC_CTYPE");
    let lang = env_value(cmd, "LANG");
    let plan = locale_plan_for_platform(
        lc_all.as_deref(),
        lc_ctype.as_deref(),
        lang.as_deref(),
        cfg!(target_os = "macos"),
    );

    if plan.remove_lc_all {
        cmd.env_remove("LC_ALL");
    }
    if plan.remove_lc_ctype {
        cmd.env_remove("LC_CTYPE");
    }
    if plan.remove_lang {
        cmd.env_remove("LANG");
    }
    if plan.set_lang {
        cmd.env("LANG", default_utf8_locale());
    }
}

#[cfg(not(windows))]
fn env_value(cmd: &CommandBuilder, key: &str) -> Option<String> {
    cmd.get_env(key).map(|value| value.to_string_lossy().into_owned())
}

#[cfg(not(windows))]
fn present(value: Option<&str>) -> Option<&str> {
    value.filter(|value| !value.trim().is_empty())
}

// Darwin has no C.UTF-8 locale. Treating it as UTF-8 by name silently makes
// libc fall back to C, which breaks multibyte input and cursor handling.
#[cfg(not(windows))]
fn known_unsupported_locale(value: &str, is_macos: bool) -> bool {
    is_macos && matches!(value.trim().to_ascii_uppercase().as_str(), "C.UTF-8" | "C.UTF8")
}

#[cfg(not(windows))]
fn locale_plan_for_platform(
    lc_all: Option<&str>,
    lc_ctype: Option<&str>,
    lang: Option<&str>,
    is_macos: bool,
) -> LocalePlan {
    let remove_lc_all =
        present(lc_all).is_some_and(|value| known_unsupported_locale(value, is_macos));
    let remove_lc_ctype =
        present(lc_ctype).is_some_and(|value| known_unsupported_locale(value, is_macos));
    let remove_lang = present(lang).is_some_and(|value| known_unsupported_locale(value, is_macos));

    let usable_lc_all = present(lc_all).filter(|_| !remove_lc_all);
    let usable_lc_ctype = present(lc_ctype).filter(|_| !remove_lc_ctype);
    let usable_lang = present(lang).filter(|_| !remove_lang);

    LocalePlan {
        remove_lc_all,
        remove_lc_ctype,
        remove_lang,
        // Preserve every explicit, usable locale — including C, POSIX, and
        // non-UTF-8 choices — using the normal LC_ALL > LC_CTYPE > LANG
        // precedence. Only GUI-style absent/invalid environments get a
        // coherent UTF-8 LANG default for all locale categories.
        set_lang: usable_lc_all.is_none() && usable_lc_ctype.is_none() && usable_lang.is_none(),
    }
}

#[cfg(not(windows))]
fn default_utf8_locale() -> &'static str {
    if cfg!(target_os = "macos") {
        "en_US.UTF-8"
    } else {
        "C.UTF-8"
    }
}

/// Merge PATH entries while preserving their first-seen order.
#[must_use]
pub fn path_with_fallbacks(path: &str, fallbacks: &[&str]) -> String {
    let mut entries = Vec::new();
    for entry in path.split(':').chain(fallbacks.iter().copied()) {
        if !entries.iter().any(|known: &String| known == entry) {
            entries.push(entry.to_string());
        }
    }
    entries.join(":")
}

/// Fallback PATH entries appended after the inherited PATH. Includes common
/// user-level npm/yarn/pnpm global bin directories so bare agent names resolve
/// even when the server process inherited a minimal PATH.
#[must_use]
pub fn command_path_fallbacks(home: &str) -> Vec<String> {
    let mut extras: Vec<String> = if cfg!(target_os = "macos") {
        vec!["/opt/homebrew/bin".into(), "/usr/local/bin".into()]
    } else {
        vec!["/usr/local/bin".into()]
    };
    for relative in [
        ".local/bin",
        ".cargo/bin",
        ".volta/bin",
        ".bun/bin",
        ".npm-global/bin",
        ".npm/bin",
        ".yarn/bin",
        "Library/pnpm",
        ".local/share/pnpm",
    ] {
        extras.push(format!("{home}/{relative}"));
    }
    extras
}

/// A GUI-launched macOS app has `LaunchServices`' minimal PATH. Cache the
/// user's login-shell PATH exclusively for direct-argv tabs; interactive
/// login shells keep the original environment and evaluate startup files once.
#[cfg(target_os = "macos")]
#[must_use]
pub fn direct_command_path() -> Option<&'static str> {
    use std::sync::OnceLock;

    static LOGIN_SHELL_PATH: OnceLock<Option<String>> = OnceLock::new();
    LOGIN_SHELL_PATH.get_or_init(read_login_shell_path).as_deref()
}

#[cfg(not(target_os = "macos"))]
#[must_use]
pub fn direct_command_path() -> Option<&'static str> {
    None
}

/// Prime the cached direct-command PATH during desktop startup, before the
/// runtime starts spawning PTYs. This never mutates the parent process PATH.
pub fn prime_direct_command_path() {
    let _ = direct_command_path();
}

#[cfg(target_os = "macos")]
fn read_login_shell_path() -> Option<String> {
    use crate::platform::process::CommandNoWindowExt;

    const START_MARKER: &[u8] = b"__DINOTTY_PATH_START__";
    const END_MARKER: &[u8] = b"__DINOTTY_PATH_END__";

    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".to_string());
    let mut command = std::process::Command::new(shell);
    command.no_window();
    let out = command
        .args(["-lc", "printf '__DINOTTY_PATH_START__%s__DINOTTY_PATH_END__' \"$PATH\""])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }

    let start = out.stdout.windows(START_MARKER.len()).position(|window| window == START_MARKER)?;
    let value_start = start + START_MARKER.len();
    let end = out.stdout[value_start..]
        .windows(END_MARKER.len())
        .position(|window| window == END_MARKER)?;
    let path = std::str::from_utf8(&out.stdout[value_start..value_start + end]).ok()?.trim();
    (!path.is_empty()).then(|| path.to_string())
}

#[cfg(test)]
#[path = "terminal_env_tests.rs"]
mod tests;
