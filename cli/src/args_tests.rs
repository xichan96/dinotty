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
    assert_eq!(parse_ok(&["wait", "--help"]), Invocation::Help(HelpTopic::Wait));
    assert_eq!(parse_ok(&["settings", "--help"]), Invocation::Help(HelpTopic::Settings));
    assert_eq!(parse_ok(&["notify", "--help"]), Invocation::Help(HelpTopic::Notify));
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
            command: Command::InputSend {
                pane_id: "pane-1".into(),
                text: "echo hi".into(),
                force: false
            },
        }
    );
    assert!(parse_err(&["input", "send", "pane-1"]).contains("missing text"));
    assert_eq!(
        parse_ok(&["--pane", "pane-2", "input", "send", "hi"]),
        Invocation::Run {
            options: GlobalOptions { pane: Some("pane-2".into()), ..GlobalOptions::default() },
            command: Command::InputSend {
                pane_id: "pane-2".into(),
                text: "hi".into(),
                force: false
            },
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
    assert!(parse_err(&["tabs", "list", "--until", "idle"]).contains("does not accept"));
    assert!(parse_err(&["tabs", "create", "--type", "info"]).contains("does not accept"));
    assert!(parse_err(&["tabs", "split", "tab-1", "--direction", "h", "--reveal"])
        .contains("does not accept"));
}

#[test]
fn parses_wait_with_defaults_and_multiple_panes() {
    assert_eq!(
        parse_ok(&["wait", "--until", "approval", "p1", "p2"]),
        Invocation::Run {
            options: GlobalOptions::default(),
            command: Command::Wait {
                pane_ids: vec!["p1".into(), "p2".into()],
                until: vec![WaitUntil::Approval],
                timeout: Duration::from_secs(3600),
                idle_for: Duration::from_mins(15),
                run_id: None,
                after_seq: None,
            },
        }
    );
}

#[test]
fn wait_accepts_repeated_conditions_and_suffixed_durations() {
    assert_eq!(
        parse_ok(&[
            "--pane",
            "p1",
            "wait",
            "--until",
            "approval",
            "--until=change",
            "--until",
            "idle",
            "--timeout",
            "5m",
            "--interval=2s",
            "--idle-for",
            "1h",
        ]),
        Invocation::Run {
            options: GlobalOptions { pane: Some("p1".into()), ..GlobalOptions::default() },
            command: Command::Wait {
                pane_ids: vec!["p1".into()],
                until: vec![WaitUntil::Approval, WaitUntil::Change, WaitUntil::Idle],
                timeout: Duration::from_secs(300),
                idle_for: Duration::from_secs(3600),
                run_id: None,
                after_seq: None,
            },
        }
    );
}

#[test]
fn parses_settings_commands() {
    assert_eq!(
        parse_ok(&["settings", "get"]),
        Invocation::Run {
            options: GlobalOptions::default(),
            command: Command::SettingsGet { path: None, reveal: false },
        }
    );
    assert_eq!(
        parse_ok(&["settings", "get", "notification", "--reveal"]),
        Invocation::Run {
            options: GlobalOptions::default(),
            command: Command::SettingsGet { path: Some("notification".into()), reveal: true },
        }
    );
    assert_eq!(
        parse_ok(&["settings", "set", "notification.enabled", "false"]),
        Invocation::Run {
            options: GlobalOptions::default(),
            command: Command::SettingsSet {
                path: "notification.enabled".into(),
                value: "false".into(),
            },
        }
    );
    assert_eq!(
        parse_ok(&["settings", "patch", "{\"notification\":{\"enabled\":false}}"]),
        Invocation::Run {
            options: GlobalOptions::default(),
            command: Command::SettingsPatch {
                patch: "{\"notification\":{\"enabled\":false}}".into(),
            },
        }
    );
    assert_eq!(
        parse_ok(&["settings", "patch", "-"]),
        Invocation::Run {
            options: GlobalOptions::default(),
            command: Command::SettingsPatch { patch: "-".into() },
        }
    );
}

#[test]
fn settings_commands_validate_their_arguments() {
    assert!(parse_err(&["settings"]).contains("unknown settings command"));
    assert!(parse_err(&["settings", "get", "a", "b"]).contains("at most one path"));
    assert!(parse_err(&["settings", "set", "path"]).contains("expects <path> <value>"));
    assert!(parse_err(&["settings", "patch"]).contains("expects one JSON object"));
    assert!(parse_err(&["settings", "get", "--cwd", "/tmp"]).contains("does not accept"));
    assert!(parse_err(&["settings", "set", "p", "v", "--reveal"]).contains("does not accept"));
}

#[test]
fn parses_notify_with_title_type_and_pane() {
    assert_eq!(
        parse_ok(&["notify", "Build finished"]),
        Invocation::Run {
            options: GlobalOptions::default(),
            command: Command::Notify {
                body: "Build finished".into(),
                title: None,
                notification_type: "info".into(),
                pane_id: None,
            },
        }
    );
    assert_eq!(
        parse_ok(&[
            "--pane",
            "p1",
            "notify",
            "Build finished",
            "--title",
            "CI",
            "--type",
            "success",
        ]),
        Invocation::Run {
            options: GlobalOptions { pane: Some("p1".into()), ..GlobalOptions::default() },
            command: Command::Notify {
                body: "Build finished".into(),
                title: Some("CI".into()),
                notification_type: "success".into(),
                pane_id: Some("p1".into()),
            },
        }
    );
}

#[test]
fn notify_validates_body_and_type() {
    assert!(parse_err(&["notify"]).contains("one body argument"));
    assert!(parse_err(&["notify", "x", "y"]).contains("one body argument"));
    assert!(parse_err(&["notify", ""]).contains("must not be empty"));
    assert!(parse_err(&["notify", "x", "--type", "nope"]).contains("invalid --type"));
    assert!(parse_err(&["notify", "x", "--cwd", "/tmp"]).contains("does not accept"));
}

#[test]
fn wait_validates_conditions_durations_and_panes() {
    assert!(parse_err(&["wait", "p1"]).contains("missing --until"));
    assert!(parse_err(&["wait", "--until", "nope", "p1"]).contains("invalid --until"));
    assert!(parse_err(&["wait", "--until", "approval"]).contains("missing pane"));
    assert!(parse_err(&["wait", "--until", "approval", "p1", "--interval", "0"])
        .contains("greater than zero"));
    assert!(parse_err(&["wait", "--until", "approval", "p1", "--timeout", "soon"])
        .contains("invalid --timeout"));
    assert!(parse_err(&["wait", "--until", "approval", "p1", "--idle-for", "5m"])
        .contains("requires --until idle"));
    assert!(parse_err(&["wait", "--until", "approval", "p1", "--cwd", "/tmp"])
        .contains("wait does not accept"));
    assert!(parse_err(&["wait", "--until", "worker_done"]).contains("worker_done requires"));
    assert!(parse_err(&["wait", "--until", "worker_done", "--run", "r1", "--after-seq", "x"])
        .contains("invalid --after-seq"));
    assert!(parse_err(&["wait", "--until", "worker_done", "--after-seq", "1"])
        .contains("--after-seq requires --run"));

    let Invocation::Run { command, .. } =
        parse_ok(&["wait", "--until", "worker_done", "--run", "run-1", "--after-seq", "4"])
    else {
        panic!("expected a command");
    };
    assert_eq!(
        command,
        Command::Wait {
            pane_ids: Vec::new(),
            until: vec![WaitUntil::WorkerDone],
            timeout: Duration::from_secs(3600),
            idle_for: Duration::from_mins(15),
            run_id: Some("run-1".into()),
            after_seq: Some(4),
        }
    );
}

#[test]
fn parses_skill_status_and_install() {
    let Invocation::Run { command, .. } = parse_ok(&["skill", "status"]) else {
        panic!("expected a command");
    };
    assert_eq!(command, Command::SkillStatus);

    let Invocation::Run { command, .. } =
        parse_ok(&["skill", "install", "--agent", "claude", "--agent=agents", "--force"])
    else {
        panic!("expected a command");
    };
    assert_eq!(
        command,
        Command::SkillInstall {
            agents: vec!["claude".into(), "agents".into()],
            dir: None,
            force: true,
        }
    );

    let Invocation::Run { command, .. } =
        parse_ok(&["skill", "install", "--dir", "/tmp/dinotty-skill"])
    else {
        panic!("expected a command");
    };
    assert_eq!(
        command,
        Command::SkillInstall {
            agents: Vec::new(),
            dir: Some(PathBuf::from("/tmp/dinotty-skill")),
            force: false,
        }
    );
}

#[test]
fn skill_validates_its_options() {
    assert!(parse_err(&["skill", "install", "--dir", "/tmp/a", "--agent", "claude"])
        .contains("cannot be combined"));
    assert!(parse_err(&["skill", "status", "--force"]).contains("does not accept"));
    assert!(parse_err(&["skill", "install", "extra"]).contains("no positional"));
    assert!(parse_err(&["skill", "nope"]).contains("unknown skill command"));
    assert_eq!(parse_ok(&["skill", "install", "--help"]), Invocation::Help(HelpTopic::Skill));
}

#[test]
fn parses_workflow_worker_add_with_explicit_argv() {
    let Invocation::Run { command, .. } = parse_ok(&[
        "workflow",
        "worker",
        "add",
        "run-1",
        "--title",
        "agent-1",
        "--agent",
        "claude",
        "--cwd",
        "/tmp/work",
        "--background",
        "--",
        "/Users/me/.npm-global/bin/claude",
        "--permission-mode",
        "acceptEdits",
    ]) else {
        panic!("expected a command");
    };
    assert_eq!(
        command,
        Command::WorkflowWorkerAdd(Box::new(WorkflowWorkerAddArgs {
            run_id: "run-1".into(),
            title: "agent-1".into(),
            agent: Some("claude".into()),
            cwd: Some(PathBuf::from("/tmp/work")),
            background: true,
            argv: vec![
                "/Users/me/.npm-global/bin/claude".into(),
                "--permission-mode".into(),
                "acceptEdits".into(),
            ]
            .into_boxed_slice(),
        }))
    );
}

#[test]
fn workflow_worker_add_without_argv_keeps_builtin_lookup() {
    let Invocation::Run { command, .. } =
        parse_ok(&["workflow", "worker", "add", "run-1", "--title", "agent-1"])
    else {
        panic!("expected a command");
    };
    assert_eq!(
        command,
        Command::WorkflowWorkerAdd(Box::new(WorkflowWorkerAddArgs {
            run_id: "run-1".into(),
            title: "agent-1".into(),
            agent: None,
            cwd: None,
            background: false,
            argv: Vec::new().into_boxed_slice(),
        }))
    );
    assert!(parse_err(&["workflow", "worker", "add", "run-1", "--title", "a", "--", ""])
        .contains("argv[0] must not be empty"));
}

#[test]
fn default_pane_from_environment_applies_to_omitted_pane_arguments() {
    let parse_with = |args: &[&str], pane: Option<&str>| {
        let raw: Vec<String> = args.iter().map(|arg| (*arg).to_string()).collect();
        parse_with_default_pane(&raw, pane.map(str::to_string)).unwrap()
    };
    let Invocation::Run { command, .. } = parse_with(&["screen"], Some("pane-env")) else {
        panic!("expected a command");
    };
    assert_eq!(command, Command::Screen { pane_id: "pane-env".into() });

    let Invocation::Run { command, .. } = parse_with(&["wait", "--until", "approval"], Some("p1"))
    else {
        panic!("expected a command");
    };
    let Command::Wait { pane_ids, .. } = command else { panic!("expected wait") };
    assert_eq!(pane_ids, vec!["p1".to_string()]);

    let Invocation::Run { command, .. } = parse_with(&["input", "send", "hello"], Some("pane-env"))
    else {
        panic!("expected a command");
    };
    assert_eq!(
        command,
        Command::InputSend { pane_id: "pane-env".into(), text: "hello".into(), force: false }
    );

    let Invocation::Run { command, .. } = parse_with(&["notify", "done"], Some("pane-env")) else {
        panic!("expected a command");
    };
    let Command::Notify { pane_id, .. } = command else { panic!("expected notify") };
    assert_eq!(pane_id.as_deref(), Some("pane-env"));

    // Explicit --pane wins over the environment default.
    let Invocation::Run { command, .. } =
        parse_with(&["--pane", "explicit", "screen"], Some("pane-env"))
    else {
        panic!("expected a command");
    };
    assert_eq!(command, Command::Screen { pane_id: "explicit".into() });

    // A blank environment value is ignored.
    let Invocation::Run { .. } = parse_with(&["screen", "pane-1"], Some("  ")) else {
        panic!("expected a command");
    };
}

#[test]
fn detects_deprecated_wait_interval_option() {
    let args = |raw: &[&str]| raw.iter().map(|arg| (*arg).to_string()).collect::<Vec<_>>();
    assert!(uses_deprecated_wait_interval(&args(&[
        "wait",
        "--until",
        "approval",
        "--interval",
        "2s",
        "p1"
    ])));
    assert!(uses_deprecated_wait_interval(&args(&["wait", "--interval=1s", "p1"])));
    assert!(!uses_deprecated_wait_interval(&args(&["wait", "--until", "approval", "p1"])));
}

#[test]
fn parses_signal_with_kind_note_and_default_pane() {
    let Invocation::Run { command, .. } = parse_with_default_pane(
        &["signal", "DONE", "--note", "fixed"].iter().map(|s| (*s).to_string()).collect::<Vec<_>>(),
        Some("pane-env".into()),
    )
    .unwrap() else {
        panic!("expected a command");
    };
    assert_eq!(
        command,
        Command::Signal {
            kind: "done".into(),
            note: "fixed".into(),
            pane_id: Some("pane-env".into()),
        }
    );
    assert!(parse_err(&["signal", "bogus"]).contains("invalid signal kind"));
    assert!(parse_err(&["signal"]).contains("expects one kind"));
    assert!(parse_err(&["signal", "done", "--pane", "p1", "--note=x", "extra"])
        .contains("expects one kind"));
}

#[test]
fn input_send_accepts_force() {
    let Invocation::Run { command, .. } = parse_ok(&["input", "send", "p1", "1", "--force"]) else {
        panic!("expected a command");
    };
    assert_eq!(command, Command::InputSend { pane_id: "p1".into(), text: "1".into(), force: true });
}
