#[cfg(windows)]
use super::simplify_host_cwd;
use super::{append_wsl_cwd_args, is_claude_session_env_key, notify_url_for, zshrc_contents};
use crate::platform::process::CommandNoWindowExt;

// Both callers are `#[cfg(unix)]`, so on other targets this helper is
// compiled but never called. Keeping it compiled (rather than gating it
// out) also keeps the `zshrc_contents` import above in use.
#[cfg_attr(not(unix), allow(dead_code))]
fn run_zshrc(
    home: &std::path::Path,
    zdotdir: &std::path::Path,
    histfile: &std::path::Path,
) -> String {
    let script_path = zdotdir.join(".zshrc");
    std::fs::write(&script_path, zshrc_contents(&home.display().to_string(), zdotdir)).unwrap();
    std::fs::write(
        home.join(".zshrc"),
        r#"print -r -- "user_histfile=$HISTFILE"
if (( ${+ZDOTDIR} )); then
  print -r -- "user_zdotdir=set"
else
  print -r -- "user_zdotdir=unset"
fi
"#,
    )
    .unwrap();

    // `no_window` is a no-op off Windows; it is called here because the
    // Windows smoke test scans every `Command::new(` in `src/` and cannot
    // tell that this helper is only reachable from `#[cfg(unix)]` callers.
    let mut command = std::process::Command::new("/bin/zsh");
    command.no_window();
    let output = command
        .args([
            "-f",
            "-c",
            r#"source "$1"
print -r -- "after_histfile=$HISTFILE"
if (( ${+ZDOTDIR} )); then
  print -r -- "after_zdotdir=set"
else
  print -r -- "after_zdotdir=unset"
fi
print -r -- "sharehistory=${options[sharehistory]}"
print -r -- "incappendhistory=${options[incappendhistory]}"
print -r -- "incappendhistorytime=${options[incappendhistorytime]}"
"#,
            "zsh",
            script_path.to_str().unwrap(),
        ])
        .env("HOME", home)
        .env("HISTFILE", histfile)
        .env("ZDOTDIR", zdotdir)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "zsh integration failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn builds_notify_url_for_bound_port() {
    assert_eq!(notify_url_for(8999), Some("http://127.0.0.1:8999".to_string()));
    assert_eq!(notify_url_for(0), None);
}

#[test]
fn wsl_cwd_is_always_passed_as_a_separate_argument() {
    let mut default_args = vec!["--distribution".to_string(), "Ubuntu Dev".to_string()];
    append_wsl_cwd_args(&mut default_args, None);
    assert_eq!(default_args, ["--distribution", "Ubuntu Dev", "--cd", "~"]);

    let host_path = std::path::Path::new(r"C:\Work Files\project");
    let mut explicit_args = Vec::new();
    append_wsl_cwd_args(&mut explicit_args, Some(host_path));
    assert_eq!(explicit_args, ["--cd", r"C:\Work Files\project"]);
}

#[test]
fn strips_claude_session_keys_case_insensitive() {
    for k in [
        "CLAUDE_CODE_CHILD_SESSION",
        "claude_code_child_session",
        "CLAUDECODE",
        "claudecode",
        "CLAUDE_SESSION_ID",
        "Claude_Session_Id",
        "CLAUDE_CODE_ENTRYPOINT",
    ] {
        assert!(is_claude_session_env_key(k), "should strip {k}");
    }
}

#[test]
fn preserves_generic_and_dinotty_keys() {
    for k in [
        "CLAUDE_CONFIG_DIR",
        "DINOTTY_PANE_ID",
        "DINOTTY_TAB_ID",
        "PATH",
        "HOME",
        "TERM",
        "CLAUDECODEX",
    ] {
        assert!(!is_claude_session_env_key(k), "should preserve {k}");
    }
}

#[cfg(windows)]
#[test]
fn local_cwd_is_simplified_before_pty_spawn() {
    let temp = std::env::temp_dir();
    let verbatim = std::path::PathBuf::from(format!(r"\\?\{}", temp.display()));

    let effective = simplify_host_cwd(verbatim);

    assert!(!effective.to_string_lossy().starts_with(r"\\?\"));
    assert_eq!(effective, dunce::canonicalize(temp).unwrap());
}

#[cfg(unix)]
#[test]
fn zsh_integration_restores_only_dinotty_history_and_unsets_zdotdir() {
    if !std::path::Path::new("/bin/zsh").is_file() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let zdotdir = tempfile::tempdir().unwrap();
    let dinotty_history = zdotdir.path().join(".zsh_history");

    let output = run_zshrc(home.path(), zdotdir.path(), &dinotty_history);

    assert!(
        output.contains(&format!("user_histfile={}/.zsh_history", home.path().display())),
        "unexpected zsh integration output: {output}"
    );
    assert!(output.contains("user_zdotdir=unset"));
    assert!(output.contains(&format!("after_histfile={}/.zsh_history", home.path().display())));
    assert!(output.contains("after_zdotdir=unset"));
    assert!(output.contains("sharehistory=on"));
    assert!(output.contains("incappendhistory=off"));
    assert!(output.contains("incappendhistorytime=off"));
}

#[cfg(unix)]
#[test]
fn zsh_integration_preserves_custom_history() {
    if !std::path::Path::new("/bin/zsh").is_file() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let zdotdir = tempfile::tempdir().unwrap();
    let custom_history = home.path().join("custom-zsh-history");

    let output = run_zshrc(home.path(), zdotdir.path(), &custom_history);

    assert!(output.contains(&format!("user_histfile={}", custom_history.display())));
    assert!(output.contains(&format!("after_histfile={}", custom_history.display())));
    assert!(output.contains("user_zdotdir=unset"));
}

/// End-to-end check of the DSR/CPR path: the child asks for the cursor
/// position and must receive the terminal's reply through the PTY.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dsr_query_is_answered_on_the_pty_input() {
    if !std::path::Path::new("/bin/sh").is_file() {
        return;
    }
    let manager = std::sync::Arc::new(crate::session::SessionManager::new());
    let script = r#"stty raw -echo
printf '\033[6n'
reply=$(dd bs=1 count=6 2>/dev/null)
stty sane
if [ "$reply" = "$(printf '\033[1;1R')" ]; then printf 'CPR_OK\n'; else printf 'CPR_BAD\n'; fi
exit 0"#;
    let (session, _) = super::create_session(
        &manager,
        "dsr-reply-pane",
        None,
        None,
        None,
        Some(vec!["/bin/sh".to_string(), "-c".to_string(), script.to_string()]),
        None,
    )
    .expect("create session");

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        let screen =
            session.screen.lock().unwrap_or_else(std::sync::PoisonError::into_inner).snapshot();
        if screen.contains("CPR_OK") {
            break;
        }
        assert!(
            !screen.contains("CPR_BAD"),
            "child received a malformed cursor position report: {screen:?}"
        );
        assert!(
            std::time::Instant::now() < deadline,
            "child never received a cursor position report: {screen:?}"
        );
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}

#[test]
fn command_path_fallbacks_include_npm_global_bin() {
    let fallbacks = super::command_path_fallbacks("/home/tester");
    assert!(fallbacks.iter().any(|entry| entry == "/home/tester/.npm-global/bin"));
    assert!(fallbacks.iter().any(|entry| entry == "/home/tester/Library/pnpm"));
    assert!(fallbacks.iter().any(|entry| entry == "/home/tester/.local/share/pnpm"));
}
