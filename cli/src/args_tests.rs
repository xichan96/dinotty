use super::*;

fn parse_ok(args: &[&str]) -> Invocation {
    parse(&args.iter().map(|arg| (*arg).to_string()).collect::<Vec<_>>()).unwrap()
}

fn parse_err(args: &[&str]) -> String {
    parse(&args.iter().map(|arg| (*arg).to_string()).collect::<Vec<_>>()).unwrap_err().message
}

#[test]
fn parses_viewer_open_with_file() {
    let Invocation::Run { command, .. } = parse_ok(&["viewer", "open", "a.html"]) else {
        panic!("expected a command");
    };
    assert_eq!(command, Command::ViewerOpen { file: PathBuf::from("a.html") });
}

#[test]
fn parses_global_options_before_and_after_the_command() {
    let Invocation::Run { options, command } = parse_ok(&[
        "--url",
        "http://example.test:9000",
        "viewer",
        "open",
        "a.html",
        "--pane",
        "pane-1",
        "--json",
    ]) else {
        panic!("expected a command");
    };
    assert_eq!(options.url.as_deref(), Some("http://example.test:9000"));
    assert_eq!(options.pane.as_deref(), Some("pane-1"));
    assert!(options.json);
    assert!(matches!(command, Command::ViewerOpen { .. }));
}

#[test]
fn supports_equals_form_options() {
    let Invocation::Run { options, .. } = parse_ok(&["--token=secret", "sessions", "list"]) else {
        panic!("expected a command");
    };
    assert_eq!(options.token.as_deref(), Some("secret"));
}

#[test]
fn rejects_unknown_options_and_missing_values() {
    assert!(parse_err(&["--bogus", "sessions", "list"]).contains("unknown option"));
    assert!(parse_err(&["--url"]).contains("requires a value"));
    assert!(parse_err(&["--url="]).contains("must not be empty"));
}

#[test]
fn requires_the_viewer_file() {
    assert!(parse_err(&["viewer", "open"]).contains("missing file path"));
    assert!(parse_err(&["viewer", "open", "a", "b"]).contains("exactly one file path"));
}

#[test]
fn supports_help_for_each_command() {
    assert_eq!(parse_ok(&["--help"]), Invocation::Help(HelpTopic::General));
    assert_eq!(parse_ok(&["viewer", "open", "--help"]), Invocation::Help(HelpTopic::Viewer));
    assert_eq!(parse_ok(&["sessions", "list", "-h"]), Invocation::Help(HelpTopic::Sessions));
    assert_eq!(parse_ok(&["tabs", "--help"]), Invocation::Help(HelpTopic::Tabs));
    assert_eq!(parse_ok(&["input", "--help"]), Invocation::Help(HelpTopic::Input));
    assert_eq!(parse_ok(&["screen", "--help"]), Invocation::Help(HelpTopic::Screen));
}

#[test]
fn parses_screen_with_explicit_or_default_pane() {
    assert_eq!(
        parse_ok(&["screen", "pane-1"]),
        Invocation::Run {
            options: GlobalOptions::default(),
            command: Command::Screen { pane_id: "pane-1".into() },
        }
    );
    assert_eq!(
        parse_ok(&["--pane", "pane-2", "--ansi", "screen"]),
        Invocation::Run {
            options: GlobalOptions {
                pane: Some("pane-2".into()),
                ansi: true,
                ..GlobalOptions::default()
            },
            command: Command::Screen { pane_id: "pane-2".into() },
        }
    );
}

#[test]
fn parses_input_send_text_verbatim() {
    assert_eq!(
        parse_ok(&["input", "send", "pane-1", "echo hi"]),
        Invocation::Run {
            options: GlobalOptions::default(),
            command: Command::InputSend { pane_id: "pane-1".into(), text: "echo hi".into() },
        }
    );
    assert!(parse_err(&["input", "send", "pane-1"]).contains("missing text"));
    assert_eq!(
        parse_ok(&["--pane", "pane-2", "input", "send", "hi"]),
        Invocation::Run {
            options: GlobalOptions { pane: Some("pane-2".into()), ..GlobalOptions::default() },
            command: Command::InputSend { pane_id: "pane-2".into(), text: "hi".into() },
        }
    );
}

#[test]
fn double_dash_allows_dash_prefixed_paths() {
    let Invocation::Run { command, .. } = parse_ok(&["viewer", "open", "--", "-notes.html"]) else {
        panic!("expected a command");
    };
    assert_eq!(command, Command::ViewerOpen { file: PathBuf::from("-notes.html") });
}

#[test]
fn reports_unknown_commands_and_subcommands() {
    assert!(parse_err(&[]).contains("no command given"));
    assert!(parse_err(&["frobnicate"]).contains("unknown command"));
    assert!(parse_err(&["viewer", "close"]).contains("unknown viewer command"));
    assert!(parse_err(&["workspace", "nope"]).contains("unknown workspace command"));
}

#[test]
fn parses_tabs_create_with_options_and_argv() {
    assert_eq!(
        parse_ok(&[
            "tabs",
            "create",
            "--cwd",
            "/tmp/work",
            "--title",
            "agent",
            "--env",
            "A=1",
            "--env=B=two",
            "--",
            "claude",
            "--model",
            "x",
        ]),
        Invocation::Run {
            options: GlobalOptions::default(),
            command: Command::TabsCreate {
                cwd: Some(PathBuf::from("/tmp/work")),
                title: Some("agent".into()),
                env: vec![("A".into(), "1".into()), ("B".into(), "two".into())],
                argv: vec!["claude".into(), "--model".into(), "x".into()],
            },
        }
    );
}

#[test]
fn tabs_create_without_argv_uses_the_server_default_shell() {
    let Invocation::Run { command, .. } = parse_ok(&["tabs", "create", "--cwd", "."]) else {
        panic!("expected a command");
    };
    assert_eq!(
        command,
        Command::TabsCreate {
            cwd: Some(PathBuf::from(".")),
            title: None,
            env: Vec::new(),
            argv: Vec::new(),
        }
    );
}

#[test]
fn tabs_create_validates_env_and_direction() {
    assert!(parse_err(&["tabs", "create", "--env", "NO_EQUALS", "--", "sh"]).contains("KEY=VALUE"));
    assert!(parse_err(&["tabs", "create", "--env", "A=1"]).contains("requires an argv"));
    assert!(parse_err(&["tabs", "create", "--env", "=1", "--", "sh"]).contains("must not be empty"));
    assert!(parse_err(&["tabs", "create", "--direction", "h"]).contains("does not accept"));
}

#[test]
fn parses_tab_management_commands() {
    assert_eq!(
        parse_ok(&["tabs", "close", "tab-1"]),
        Invocation::Run {
            options: GlobalOptions::default(),
            command: Command::TabsClose { tab_id: "tab-1".into() },
        }
    );
    assert_eq!(
        parse_ok(&["tabs", "rename", "tab-1", "build"]),
        Invocation::Run {
            options: GlobalOptions::default(),
            command: Command::TabsRename { tab_id: "tab-1".into(), title: "build".into() },
        }
    );
    assert_eq!(
        parse_ok(&["tabs", "rename", "tab-1", "--title", "build"]),
        Invocation::Run {
            options: GlobalOptions::default(),
            command: Command::TabsRename { tab_id: "tab-1".into(), title: "build".into() },
        }
    );
    assert_eq!(
        parse_ok(&[
            "--pane",
            "pane-1",
            "tabs",
            "split",
            "tab-1",
            "--direction",
            "v",
            "--cwd",
            "/tmp",
        ]),
        Invocation::Run {
            options: GlobalOptions { pane: Some("pane-1".into()), ..GlobalOptions::default() },
            command: Command::TabsSplit {
                tab_id: "tab-1".into(),
                pane_id: Some("pane-1".into()),
                direction: "vertical".into(),
                cwd: Some(PathBuf::from("/tmp")),
            },
        }
    );
    assert_eq!(
        parse_ok(&["tabs", "activate", "tab-1", "pane-2"]),
        Invocation::Run {
            options: GlobalOptions::default(),
            command: Command::TabsActivate {
                tab_id: "tab-1".into(),
                pane_id: Some("pane-2".into()),
            },
        }
    );
}

#[test]
fn tab_management_commands_require_their_arguments() {
    assert!(parse_err(&["tabs", "close"]).contains("missing tab id"));
    assert!(parse_err(&["tabs", "rename", "tab-1"]).contains("missing title"));
    assert!(parse_err(&["tabs", "split", "tab-1"]).contains("missing --direction"));
    assert!(parse_err(&["tabs", "split", "tab-1", "--direction", "diagonal"])
        .contains("invalid --direction"));
    assert!(parse_err(&["tabs", "activate"]).contains("missing tab id"));
}

#[test]
fn parses_workspace_commands() {
    assert_eq!(
        parse_ok(&["workspace", "list"]),
        Invocation::Run {
            options: GlobalOptions::default(),
            command: Command::WorkspaceList { path: String::new() },
        }
    );
    assert_eq!(
        parse_ok(&["workspace", "list", "src"]),
        Invocation::Run {
            options: GlobalOptions::default(),
            command: Command::WorkspaceList { path: "src".into() },
        }
    );
    assert_eq!(
        parse_ok(&["workspace", "read", "Cargo.toml"]),
        Invocation::Run {
            options: GlobalOptions::default(),
            command: Command::WorkspaceRead { path: "Cargo.toml".into() },
        }
    );
    assert_eq!(
        parse_ok(&["workspace", "write", "a.txt", "-"]),
        Invocation::Run {
            options: GlobalOptions::default(),
            command: Command::WorkspaceWrite { path: "a.txt".into() },
        }
    );
    assert_eq!(
        parse_ok(&["workspace", "git", "status"]),
        Invocation::Run { options: GlobalOptions::default(), command: Command::WorkspaceGitStatus }
    );
    assert_eq!(
        parse_ok(&["workspace", "git", "diff", "a.txt"]),
        Invocation::Run {
            options: GlobalOptions::default(),
            command: Command::WorkspaceGitDiff { path: "a.txt".into() },
        }
    );
}

#[test]
fn workspace_write_requires_stdin_marker() {
    assert!(parse_err(&["workspace", "write", "a.txt"]).contains("reads from stdin"));
    assert!(parse_err(&["workspace", "write", "a.txt", "content"]).contains("reads from stdin"));
    assert!(parse_err(&["workspace", "git", "diff"]).contains("missing path"));
    assert!(parse_err(&["workspace", "git", "log"]).contains("unknown workspace git"));
    assert!(parse_err(&["workspace", "read"]).contains("unknown workspace command"));
}

#[test]
fn command_options_are_rejected_by_unrelated_commands() {
    assert!(parse_err(&["sessions", "list", "--cwd", "/tmp"]).contains("does not accept"));
    assert!(parse_err(&["viewer", "open", "a.html", "--env", "A=1"]).contains("does not accept"));
}
