//! Command-line parsing. Hand-rolled to keep the CLI dependency-light; the
//! surface is intentionally small and documented in `docs/dinotty-cli.md`.

use std::path::PathBuf;
use std::time::Duration;

use crate::error::CliError;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GlobalOptions {
    pub url: Option<String>,
    pub pane: Option<String>,
    pub token: Option<String>,
    pub json: bool,
    pub ansi: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    ViewerOpen {
        file: PathBuf,
    },
    SessionsList,
    TabsList,
    TabsCreate {
        cwd: Option<PathBuf>,
        title: Option<String>,
        env: Vec<(String, String)>,
        argv: Vec<String>,
    },
    TabsClose {
        tab_id: String,
    },
    TabsRename {
        tab_id: String,
        title: String,
    },
    TabsSplit {
        tab_id: String,
        pane_id: Option<String>,
        direction: String,
        cwd: Option<PathBuf>,
    },
    TabsActivate {
        tab_id: String,
        pane_id: Option<String>,
    },
    InputSend {
        pane_id: String,
        text: String,
    },
    Screen {
        pane_id: String,
    },
    WorkspaceList {
        path: String,
    },
    WorkspaceRead {
        path: String,
    },
    WorkspaceWrite {
        path: String,
    },
    WorkspaceGitStatus,
    WorkspaceGitDiff {
        path: String,
    },
    Wait {
        pane_ids: Vec<String>,
        until: Vec<WaitUntil>,
        timeout: Duration,
        interval: Duration,
        idle_for: Duration,
    },
    SettingsGet {
        path: Option<String>,
        reveal: bool,
    },
    SettingsSet {
        path: String,
        value: String,
    },
    SettingsPatch {
        patch: String,
    },
    Notify {
        body: String,
        title: Option<String>,
        notification_type: String,
        pane_id: Option<String>,
    },
}

/// Pane conditions understood by `dinotty wait`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitUntil {
    Approval,
    Change,
    Idle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HelpTopic {
    General,
    Viewer,
    Sessions,
    Tabs,
    Input,
    Screen,
    Workspace,
    Wait,
    Settings,
    Notify,
}

/// Command-specific options. The global parser recognises them anywhere so
/// they can follow the command (the common style), then each command rejects
/// the ones it does not accept.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommandOptions {
    pub cwd: Option<String>,
    pub title: Option<String>,
    pub env: Vec<String>,
    pub direction: Option<String>,
    pub until: Vec<String>,
    pub timeout: Option<String>,
    pub interval: Option<String>,
    pub idle_for: Option<String>,
    pub notify_type: Option<String>,
    pub reveal: bool,
}

impl CommandOptions {
    fn ensure_empty(&self, command: &str) -> Result<(), CliError> {
        self.reject_unless(command, &[])
    }

    fn reject_unless(&self, command: &str, allowed: &[&str]) -> Result<(), CliError> {
        let mut unused = Vec::new();
        for (name, present) in [
            ("--cwd", self.cwd.is_some()),
            ("--title", self.title.is_some()),
            ("--env", !self.env.is_empty()),
            ("--direction", self.direction.is_some()),
            ("--until", !self.until.is_empty()),
            ("--timeout", self.timeout.is_some()),
            ("--interval", self.interval.is_some()),
            ("--idle-for", self.idle_for.is_some()),
            ("--type", self.notify_type.is_some()),
            ("--reveal", self.reveal),
        ] {
            if present && !allowed.contains(&name) {
                unused.push(name);
            }
        }
        if unused.is_empty() {
            Ok(())
        } else {
            Err(CliError::usage(format!("{} does not accept {}", command, unused.join(", "))))
        }
    }
}

fn env_assignments(raw: &[String]) -> Result<Vec<(String, String)>, CliError> {
    raw.iter()
        .map(|assignment| {
            let (key, value) = assignment.split_once('=').ok_or_else(|| {
                CliError::usage(format!("--env expects KEY=VALUE, got {assignment:?}"))
            })?;
            if key.trim().is_empty() {
                return Err(CliError::usage("--env key must not be empty"));
            }
            Ok((key.to_string(), value.to_string()))
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Invocation {
    Run { options: GlobalOptions, command: Command },
    Help(HelpTopic),
    Version,
}

/// Parse `args` (without the program name).
///
/// # Errors
/// Returns a usage error for unknown options, missing option values, and
/// commands that do not match the documented shapes.
pub fn parse(args: &[String]) -> Result<Invocation, CliError> {
    let mut options = GlobalOptions::default();
    let mut command_options = CommandOptions::default();
    let mut positionals = Vec::new();
    let mut help = false;
    let mut version = false;
    let mut index = 0;
    let mut only_positionals = false;

    while index < args.len() {
        let arg = &args[index];
        if only_positionals {
            positionals.push(arg.clone());
            index += 1;
            continue;
        }
        match arg.as_str() {
            "--" => only_positionals = true,
            "-h" | "--help" => help = true,
            "-V" | "--version" => version = true,
            "--json" => options.json = true,
            "--ansi" => options.ansi = true,
            "--reveal" => command_options.reveal = true,
            "--url" | "--pane" | "--token" | "--cwd" | "--title" | "--env" | "--direction"
            | "--until" | "--timeout" | "--interval" | "--idle-for" | "--type" => {
                let value = args
                    .get(index + 1)
                    .ok_or_else(|| CliError::usage(format!("{arg} requires a value")))?;
                set_option(&mut options, &mut command_options, arg, value.clone())?;
                index += 1;
            }
            other if other.starts_with("--url=") => {
                options.url = Some(strip_option_value("--url", other)?.to_string());
            }
            other if other.starts_with("--pane=") => {
                options.pane = Some(strip_option_value("--pane", other)?.to_string());
            }
            other if other.starts_with("--token=") => {
                options.token = Some(strip_option_value("--token", other)?.to_string());
            }
            other if other.starts_with("--cwd=") => {
                command_options.cwd = Some(strip_option_value("--cwd", other)?.to_string());
            }
            other if other.starts_with("--title=") => {
                command_options.title = Some(strip_option_value("--title", other)?.to_string());
            }
            other if other.starts_with("--env=") => {
                command_options.env.push(strip_option_value("--env", other)?.to_string());
            }
            other if other.starts_with("--direction=") => {
                command_options.direction =
                    Some(strip_option_value("--direction", other)?.to_string());
            }
            other if other.starts_with("--until=") => {
                command_options.until.push(strip_option_value("--until", other)?.to_string());
            }
            other if other.starts_with("--timeout=") => {
                command_options.timeout = Some(strip_option_value("--timeout", other)?.to_string());
            }
            other if other.starts_with("--interval=") => {
                command_options.interval =
                    Some(strip_option_value("--interval", other)?.to_string());
            }
            other if other.starts_with("--idle-for=") => {
                command_options.idle_for =
                    Some(strip_option_value("--idle-for", other)?.to_string());
            }
            other if other.starts_with("--type=") => {
                command_options.notify_type =
                    Some(strip_option_value("--type", other)?.to_string());
            }
            other if other.starts_with('-') && other != "-" => {
                return Err(CliError::usage(format!(
                    "unknown option: {other}\nRun `dinotty --help` for usage."
                )));
            }
            other => positionals.push(other.to_string()),
        }
        index += 1;
    }

    if version {
        return Ok(Invocation::Version);
    }
    if help {
        return Ok(Invocation::Help(help_topic(&positionals)));
    }

    let command = command_from_positionals(&positionals, &options, &command_options)?;
    Ok(Invocation::Run { options, command })
}

fn set_option(
    options: &mut GlobalOptions,
    command_options: &mut CommandOptions,
    name: &str,
    value: String,
) -> Result<(), CliError> {
    if value.is_empty() {
        return Err(CliError::usage(format!("{name} must not be empty")));
    }
    match name {
        "--url" => options.url = Some(value),
        "--pane" => options.pane = Some(value),
        "--token" => options.token = Some(value),
        "--cwd" => command_options.cwd = Some(value),
        "--title" => command_options.title = Some(value),
        "--env" => command_options.env.push(value),
        "--direction" => command_options.direction = Some(value),
        "--until" => command_options.until.push(value),
        "--timeout" => command_options.timeout = Some(value),
        "--interval" => command_options.interval = Some(value),
        "--idle-for" => command_options.idle_for = Some(value),
        "--type" => command_options.notify_type = Some(value),
        _ => return Err(CliError::usage(format!("unknown option: {name}"))),
    }
    Ok(())
}

fn strip_option_value<'a>(name: &str, arg: &'a str) -> Result<&'a str, CliError> {
    let value = &arg[name.len() + 1..];
    if value.is_empty() {
        Err(CliError::usage(format!("{name} must not be empty")))
    } else {
        Ok(value)
    }
}

#[allow(
    clippy::too_many_lines,
    reason = "single match arm per CLI grammar rule; splitting would scatter the parser"
)]
fn command_from_positionals(
    positionals: &[String],
    options: &GlobalOptions,
    command_options: &CommandOptions,
) -> Result<Command, CliError> {
    let missing =
        |what: &str| CliError::usage(format!("missing {what}\nRun `dinotty --help` for usage."));
    match positionals {
        [group, action, rest @ ..] if group == "viewer" && action == "open" => {
            command_options.ensure_empty("viewer open")?;
            let file = rest.first().ok_or_else(|| missing("file path"))?;
            if rest.len() > 1 {
                return Err(CliError::usage("viewer open accepts exactly one file path"));
            }
            Ok(Command::ViewerOpen { file: PathBuf::from(file) })
        }
        [group, action] if group == "sessions" && action == "list" => {
            command_options.ensure_empty("sessions list")?;
            Ok(Command::SessionsList)
        }
        [group, action] if group == "tabs" && action == "list" => {
            command_options.ensure_empty("tabs list")?;
            Ok(Command::TabsList)
        }
        [group, action, rest @ ..] if group == "tabs" && action == "create" => {
            command_options.reject_unless("tabs create", &["--cwd", "--title", "--env"])?;
            let env = env_assignments(&command_options.env)?;
            if !env.is_empty() && rest.is_empty() {
                return Err(CliError::usage(
                    "--env requires an argv command after `--`, e.g. -- env KEY=VALUE claude",
                ));
            }
            if rest.first().is_some_and(String::is_empty) {
                return Err(CliError::usage("argv[0] must not be empty"));
            }
            Ok(Command::TabsCreate {
                cwd: command_options.cwd.clone().map(PathBuf::from),
                title: command_options.title.clone().filter(|title| !title.trim().is_empty()),
                env,
                argv: rest.to_vec(),
            })
        }
        [group, action, tab_id] if group == "tabs" && action == "close" => {
            command_options.ensure_empty("tabs close")?;
            Ok(Command::TabsClose { tab_id: tab_id.clone() })
        }
        [group, action, rest @ ..] if group == "tabs" && action == "rename" => {
            command_options.reject_unless("tabs rename", &["--title"])?;
            let tab_id = rest.first().ok_or_else(|| missing("tab id"))?;
            let title = rest
                .get(1)
                .cloned()
                .or_else(|| command_options.title.clone())
                .ok_or_else(|| missing("title"))?;
            if rest.len() > 2 {
                return Err(CliError::usage("tabs rename accepts one tab id and one title"));
            }
            if title.trim().is_empty() {
                return Err(CliError::usage("title must not be empty"));
            }
            Ok(Command::TabsRename { tab_id: tab_id.clone(), title })
        }
        [group, action, rest @ ..] if group == "tabs" && action == "split" => {
            command_options.reject_unless("tabs split", &["--direction", "--cwd"])?;
            let tab_id = rest.first().ok_or_else(|| missing("tab id"))?;
            if rest.len() > 1 {
                return Err(CliError::usage("tabs split accepts exactly one tab id"));
            }
            let raw_direction = command_options
                .direction
                .as_deref()
                .ok_or_else(|| missing("--direction horizontal|vertical"))?;
            let direction = normalize_direction(raw_direction)?;
            Ok(Command::TabsSplit {
                tab_id: tab_id.clone(),
                pane_id: options.pane.clone(),
                direction,
                cwd: command_options.cwd.clone().map(PathBuf::from),
            })
        }
        [group, action, rest @ ..] if group == "tabs" && action == "activate" => {
            command_options.ensure_empty("tabs activate")?;
            let tab_id = rest.first().ok_or_else(|| missing("tab id"))?;
            if rest.len() > 2 {
                return Err(CliError::usage(
                    "tabs activate accepts a tab id and an optional pane id",
                ));
            }
            let pane_id = rest.get(1).cloned().or_else(|| options.pane.clone());
            Ok(Command::TabsActivate { tab_id: tab_id.clone(), pane_id })
        }
        [group, action, rest @ ..] if group == "input" && action == "send" => {
            command_options.ensure_empty("input send")?;
            match rest {
                [pane_id, text] => {
                    Ok(Command::InputSend { pane_id: pane_id.clone(), text: text.clone() })
                }
                [text] => match options.pane.clone() {
                    Some(pane_id) => Ok(Command::InputSend { pane_id, text: text.clone() }),
                    // Without a default pane a lone argument is read as the pane
                    // id, which is the older two-argument form missing its text.
                    None => Err(missing("text to send")),
                },
                [] => Err(missing("text to send")),
                _ => Err(CliError::usage(
                    "input send accepts a pane id and one text argument; quote the text",
                )),
            }
        }
        [group, rest @ ..] if group == "screen" => {
            command_options.ensure_empty("screen")?;
            match rest {
                [pane_id] => Ok(Command::Screen { pane_id: pane_id.clone() }),
                [] => match options.pane.clone() {
                    Some(pane_id) => Ok(Command::Screen { pane_id }),
                    None => Err(missing("pane id (or set --pane / DINOTTY_PANE_ID)")),
                },
                _ => Err(CliError::usage("screen accepts exactly one pane id")),
            }
        }
        [group, rest @ ..] if group == "wait" => {
            if command_options.cwd.is_some()
                || command_options.title.is_some()
                || !command_options.env.is_empty()
                || command_options.direction.is_some()
            {
                return Err(CliError::usage(
                    "wait accepts --until/--timeout/--interval/--idle-for and pane ids only",
                ));
            }
            let until = parse_until(&command_options.until)?;
            let timeout = parse_duration_option(
                "--timeout",
                command_options.timeout.as_deref(),
                Duration::from_secs(3600),
            )?;
            let interval = parse_duration_option(
                "--interval",
                command_options.interval.as_deref(),
                Duration::from_secs(3),
            )?;
            if interval.is_zero() {
                return Err(CliError::usage("--interval must be greater than zero"));
            }
            let idle_for = parse_duration_option(
                "--idle-for",
                command_options.idle_for.as_deref(),
                Duration::from_mins(15),
            )?;
            if idle_for.is_zero() {
                return Err(CliError::usage("--idle-for must be greater than zero"));
            }
            if command_options.idle_for.is_some() && !until.contains(&WaitUntil::Idle) {
                return Err(CliError::usage("--idle-for requires --until idle"));
            }
            let mut pane_ids: Vec<String> = rest.to_vec();
            if pane_ids.is_empty() {
                let pane_id = options
                    .pane
                    .clone()
                    .ok_or_else(|| missing("pane id (or set --pane / DINOTTY_PANE_ID)"))?;
                pane_ids.push(pane_id);
            }
            pane_ids.dedup();
            Ok(Command::Wait { pane_ids, until, timeout, interval, idle_for })
        }
        [group, action, rest @ ..] if group == "settings" => match action.as_str() {
            "get" => {
                command_options.reject_unless("settings get", &["--reveal"])?;
                if rest.len() > 1 {
                    return Err(CliError::usage("settings get accepts at most one path"));
                }
                let path = rest.first().filter(|path| !path.trim().is_empty()).cloned();
                Ok(Command::SettingsGet { path, reveal: command_options.reveal })
            }
            "set" => {
                command_options.ensure_empty("settings set")?;
                let [path, value] = rest else {
                    return Err(CliError::usage("settings set expects <path> <value>"));
                };
                if path.trim().is_empty() {
                    return Err(CliError::usage("settings path must not be empty"));
                }
                Ok(Command::SettingsSet { path: path.clone(), value: value.clone() })
            }
            "patch" => {
                command_options.ensure_empty("settings patch")?;
                let [patch] = rest else {
                    return Err(CliError::usage(
                        "settings patch expects one JSON object, or `-` to read stdin",
                    ));
                };
                if patch.trim().is_empty() {
                    return Err(CliError::usage("settings patch must not be empty"));
                }
                Ok(Command::SettingsPatch { patch: patch.clone() })
            }
            other => Err(CliError::usage(format!(
                "unknown settings command: {other}\nRun `dinotty settings --help` for usage."
            ))),
        },
        [group, rest @ ..] if group == "notify" => {
            command_options.reject_unless("notify", &["--title", "--type"])?;
            let [body] = rest else {
                return Err(CliError::usage(
                    "notify expects one body argument; quote text that contains spaces",
                ));
            };
            if body.trim().is_empty() {
                return Err(CliError::usage("notification body must not be empty"));
            }
            let notification_type =
                normalize_notification_type(command_options.notify_type.as_deref())?;
            let title = command_options.title.clone().filter(|title| !title.trim().is_empty());
            Ok(Command::Notify {
                body: body.clone(),
                title,
                notification_type,
                pane_id: options.pane.clone(),
            })
        }
        [group, action, rest @ ..] if group == "workspace" && action == "list" => {
            command_options.ensure_empty("workspace list")?;
            if rest.len() > 1 {
                return Err(CliError::usage("workspace list accepts at most one path"));
            }
            Ok(Command::WorkspaceList { path: rest.first().cloned().unwrap_or_default() })
        }
        [group, action, path] if group == "workspace" && action == "read" => {
            command_options.ensure_empty("workspace read")?;
            Ok(Command::WorkspaceRead { path: path.clone() })
        }
        [group, action, _path] if group == "workspace" && action == "write" => {
            Err(CliError::usage("workspace write reads from stdin: pass the path followed by `-`"))
        }
        [group, action, path, dash @ ..] if group == "workspace" && action == "write" => {
            command_options.ensure_empty("workspace write")?;
            if dash.len() != 1 || dash[0] != "-" {
                return Err(CliError::usage(
                    "workspace write reads from stdin: pass the path followed by `-`",
                ));
            }
            Ok(Command::WorkspaceWrite { path: path.clone() })
        }
        [group, action, sub, rest @ ..] if group == "workspace" && action == "git" => {
            command_options.ensure_empty("workspace git")?;
            match (sub.as_str(), rest) {
                ("status", []) => Ok(Command::WorkspaceGitStatus),
                ("diff", [path]) => Ok(Command::WorkspaceGitDiff { path: path.clone() }),
                ("diff", []) => Err(missing("path for `workspace git diff`")),
                ("diff", _) => Err(CliError::usage("workspace git diff accepts one path")),
                _ => Err(CliError::usage(format!(
                    "unknown workspace git command: {sub}\nRun `dinotty workspace --help` for usage."
                ))),
            }
        }
        [group, action]
            if group == "tabs"
                && matches!(action.as_str(), "close" | "rename" | "split" | "activate") =>
        {
            Err(CliError::usage(format!(
                "missing tab id for `tabs {action}`\nRun `dinotty tabs --help` for usage."
            )))
        }
        [] => Err(CliError::usage("no command given\nRun `dinotty --help` for usage.")),
        [first, ..]
            if matches!(
                first.as_str(),
                "viewer"
                    | "sessions"
                    | "tabs"
                    | "input"
                    | "screen"
                    | "workspace"
                    | "wait"
                    | "settings"
                    | "notify"
            ) =>
        {
            Err(CliError::usage(format!(
                "unknown {} command: {}\nRun `dinotty {first} --help` for usage.",
                first,
                positionals[1..].join(" ")
            )))
        }
        _ => Err(CliError::usage(format!(
            "unknown command: {}\nRun `dinotty --help` for usage.",
            positionals.join(" ")
        ))),
    }
}

fn parse_until(raw: &[String]) -> Result<Vec<WaitUntil>, CliError> {
    if raw.is_empty() {
        return Err(CliError::usage("missing --until approval|idle|change"));
    }
    let mut until = Vec::new();
    for value in raw {
        let condition = match value.to_ascii_lowercase().as_str() {
            "approval" => WaitUntil::Approval,
            "change" => WaitUntil::Change,
            "idle" => WaitUntil::Idle,
            _ => {
                return Err(CliError::usage(format!(
                    "invalid --until {value:?}: use approval, change, or idle"
                )));
            }
        };
        if !until.contains(&condition) {
            until.push(condition);
        }
    }
    Ok(until)
}

fn parse_duration_option(
    name: &str,
    raw: Option<&str>,
    default: Duration,
) -> Result<Duration, CliError> {
    raw.map_or(Ok(default), |raw| parse_duration(name, raw))
}

fn parse_duration(name: &str, raw: &str) -> Result<Duration, CliError> {
    let raw = raw.trim();
    let (digits, multiplier) = if let Some(value) = raw.strip_suffix('s') {
        (value, 1)
    } else if let Some(value) = raw.strip_suffix('m') {
        (value, 60)
    } else if let Some(value) = raw.strip_suffix('h') {
        (value, 3600)
    } else {
        (raw, 1)
    };
    let value: u64 = digits.parse().map_err(|_| {
        CliError::usage(format!(
            "invalid {name} {raw:?}: use a whole number of seconds, e.g. 30s, 5m, or 2h"
        ))
    })?;
    let seconds = value
        .checked_mul(multiplier)
        .ok_or_else(|| CliError::usage(format!("invalid {name} {raw:?}: value is too large")))?;
    Ok(Duration::from_secs(seconds))
}

fn normalize_notification_type(raw: Option<&str>) -> Result<String, CliError> {
    let value = raw.unwrap_or("info");
    match value.to_ascii_lowercase().as_str() {
        "info" | "success" | "warning" | "error" | "urgent" => Ok(value.to_ascii_lowercase()),
        _ => Err(CliError::usage(format!(
            "invalid --type {value:?}: use info, success, warning, error, or urgent"
        ))),
    }
}

fn normalize_direction(raw: &str) -> Result<String, CliError> {
    match raw.to_ascii_lowercase().as_str() {
        "h" | "horizontal" => Ok("horizontal".to_string()),
        "v" | "vertical" => Ok("vertical".to_string()),
        _ => {
            Err(CliError::usage(format!("invalid --direction {raw:?}: use horizontal or vertical")))
        }
    }
}

fn help_topic(positionals: &[String]) -> HelpTopic {
    match positionals.first().map(String::as_str) {
        Some("viewer") => HelpTopic::Viewer,
        Some("sessions") => HelpTopic::Sessions,
        Some("tabs") => HelpTopic::Tabs,
        Some("input") => HelpTopic::Input,
        Some("screen") => HelpTopic::Screen,
        Some("workspace") => HelpTopic::Workspace,
        Some("wait") => HelpTopic::Wait,
        Some("settings") => HelpTopic::Settings,
        Some("notify") => HelpTopic::Notify,
        _ => HelpTopic::General,
    }
}

#[must_use]
pub const fn general_help() -> &'static str {
    "dinotty - command-line client for a running Dinotty instance

Usage:
  dinotty [GLOBAL OPTIONS] <COMMAND>

Commands:
  viewer open <file>            Open a file in the main UI's file viewer
  sessions list                 List terminal sessions
  tabs list|create|close|rename|split|activate
                                Inspect and manage tabs and panes
  input send <pane_id> <text>   Send text to a terminal pane
  screen <pane_id>              Print a terminal pane's screen
  workspace list|read|write|git
                                List, read, write, and diff workspace files
  wait [<pane_id>...]           Wait for approval, change, or idle on panes
  settings get|set|patch        Read or change Dinotty server settings
  notify <body>                 Send an in-app notification

Wait options:
  --until approval|change|idle  Condition to wait for (repeatable, OR semantics)
  --timeout <dur>               Give up after this long; 0 waits forever (default: 1h)
  --interval <dur>              Poll interval (default: 3s)
  --idle-for <dur>              With --until idle: unchanged time (default: 15m)

Settings options:
  --reveal                      With `settings get`: show secret values

Notify options:
  --title <title>               Notification title
  --type <type>                 info|success|warning|error|urgent (default: info)

Global options:
  --url <URL>       Dinotty base URL (env: DINOTTY_URL; default: http://127.0.0.1:8999)
  --pane <ID>       Pane id (env: DINOTTY_PANE_ID)
  --token <TOKEN>   Auth token (env: DINOTTY_TOKEN, then /api/auto-token, then the token file)
  --json            Print machine-readable JSON
  --ansi            With `screen`: return ANSI instead of plain text
  -h, --help        Show help (append to a command for command help)
  -V, --version     Show the version

Environment:
  DINOTTY_URL       Base URL, overridden by --url
  DINOTTY_PANE_ID   Default pane id, overridden by --pane
  DINOTTY_TOKEN     Auth token, overridden by --token
  DINOTTY_CONFIG_SUFFIX  Config-directory suffix used when locating the token file

Exit codes: 0 success, 1 API/runtime error, 2 usage error.
Docs: docs/dinotty-cli.md
"
}

#[must_use]
pub const fn viewer_help() -> &'static str {
    "dinotty viewer - open files in the main UI

Usage:
  dinotty [GLOBAL OPTIONS] viewer open <file>

`viewer open` resolves the pane's workspace with GET /api/workspace/cwd and
then POSTs /api/sessions/<pane>/viewer with a workspace-relative path. A file
outside the workspace is first copied to <workspace>/.claude/artifacts/.

The pane id comes from --pane or DINOTTY_PANE_ID. Global options apply.
"
}

#[must_use]
pub const fn sessions_help() -> &'static str {
    "dinotty sessions - inspect terminal sessions

Usage:
  dinotty [GLOBAL OPTIONS] sessions list

Requires the server's Open API to be enabled (Settings -> Open API).
"
}

#[must_use]
pub const fn tabs_help() -> &'static str {
    "dinotty tabs - inspect and manage tabs

Usage:
  dinotty [GLOBAL OPTIONS] tabs list
  dinotty [GLOBAL OPTIONS] tabs create [--cwd <dir>] [--title <title>] [--env KEY=V]... [-- <argv>...]
  dinotty [GLOBAL OPTIONS] tabs close <tab_id>
  dinotty [GLOBAL OPTIONS] tabs rename <tab_id> <title>
  dinotty [GLOBAL OPTIONS] tabs split <tab_id> --direction horizontal|vertical [--pane <id>] [--cwd <dir>]
  dinotty [GLOBAL OPTIONS] tabs activate <tab_id> [pane_id]

`tabs create` posts the argv verbatim to POST /api/tabs. Without an argv the
server opens the user's default shell. `--env KEY=VALUE` prefixes the argv with
/usr/bin/env assignments (POSIX only) because the HTTP API has no env field.

`tabs split` needs a target pane; it defaults to the tab's first pane. Like
`screen`, these commands do not require Open API, only the server token.
"
}

#[must_use]
pub const fn workspace_help() -> &'static str {
    "dinotty workspace - read and edit files under a pane's workspace

Usage:
  dinotty [GLOBAL OPTIONS] workspace list [<path>]
  dinotty [GLOBAL OPTIONS] workspace read <path>
  dinotty [GLOBAL OPTIONS] workspace write <path> -
  dinotty [GLOBAL OPTIONS] workspace git status
  dinotty [GLOBAL OPTIONS] workspace git diff <path>

Paths are relative to the pane workspace (leading slashes are stripped and
`..` is rejected by the server). The pane comes from --pane or
DINOTTY_PANE_ID. `workspace read` streams raw bytes to stdout; --json fetches
the text preview from /api/workspace/meta (capped at 512 KiB). `workspace
write` reads its content from stdin and requires a trailing `-`.
"
}

#[must_use]
pub const fn input_help() -> &'static str {
    "dinotty input - send text to a terminal

Usage:
  dinotty [GLOBAL OPTIONS] input send <pane_id> <text>

Requires the server's Open API to be enabled (Settings -> Open API). The text
is written verbatim; add a trailing newline by quoting it, e.g. \"ls\\n\".
With --pane or DINOTTY_PANE_ID set, the pane argument may be omitted.
"
}

#[must_use]
pub const fn screen_help() -> &'static str {
    "dinotty screen - print a terminal pane's screen

Usage:
  dinotty [GLOBAL OPTIONS] screen [<pane_id>]

Pass --ansi to keep escape sequences; the default is plain text. The pane id
may also come from --pane or DINOTTY_PANE_ID.

Requires the server's Open API to be enabled (Settings -> Open API).
"
}

#[must_use]
pub const fn wait_help() -> &'static str {
    "dinotty wait - wait for a terminal pane event

Usage:
  dinotty [GLOBAL OPTIONS] wait --until <condition>... [--timeout <dur>]
      [--interval <dur>] [--idle-for <dur>] [<pane_id>...]

Polls GET /api/sessions/<pane>/screen and exits when any pane matches one of
the --until conditions (OR semantics):

  approval  the screen contains an approval prompt, such as `to proceed?`
  change    the screen differs from the first sample
  idle      the screen has not changed for --idle-for

Durations accept s, m, and h suffixes (30s, 5m, 2h); a bare number is seconds.
Defaults: --timeout 1h (0 waits forever), --interval 3s, --idle-for 15m.
--idle-for requires --until idle.

On a match the command prints `<reason> pane <pane_id>`; --json prints
{reason, pane_id, content}. A timeout prints `timeout` and still exits 0, so
background watchers wake up either way. API errors exit 1.

The pane ids may also come from --pane or DINOTTY_PANE_ID. Requires Open API
(Settings -> Open API).
"
}

#[must_use]
pub const fn settings_help() -> &'static str {
    "dinotty settings - read and change Dinotty server settings

Usage:
  dinotty [GLOBAL OPTIONS] settings get [<path>] [--reveal]
  dinotty [GLOBAL OPTIONS] settings set <path> <value>
  dinotty [GLOBAL OPTIONS] settings patch <json|->

Paths are dot-separated: `notification.enabled`,
`notification.keyword_match.0.pattern`. Numeric segments index arrays.

`settings get` prints JSON. Password, passphrase, private-key, and token fields
are redacted unless --reveal is passed. `settings set` reads the current
settings, changes one path, and writes the whole object back; the value is
parsed as JSON when possible, otherwise used as a string. `settings patch`
applies an RFC 7386 merge patch object (null deletes a key); `-` reads the JSON
from stdin.

Requires the server token; no Open API needed. Notification presentation
settings (DND, quiet hours, popup, sounds) are per-device UI settings stored in
the browser, not in /api/settings.
"
}

#[must_use]
pub const fn notify_help() -> &'static str {
    "dinotty notify - send an in-app notification

Usage:
  dinotty [GLOBAL OPTIONS] notify <body> [--title <title>]
      [--type info|success|warning|error|urgent]

POSTs /api/notify. With --pane (or DINOTTY_PANE_ID) the notification targets
that pane; otherwise it is not pane-bound. Requires the server token; no Open
API needed.

Example:
  dinotty notify \"Build finished\" --title \"CI\" --type success
"
}

#[cfg(test)]
#[path = "args_tests.rs"]
mod tests;
