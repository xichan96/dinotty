//! Positional command parsing for [`crate::args::parse`].

use std::path::PathBuf;
use std::time::Duration;

use crate::args::{Command, CommandOptions, GlobalOptions, WaitUntil, WorkflowWorkerAddArgs};
use crate::error::CliError;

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

#[allow(
    clippy::too_many_lines,
    reason = "single match arm per CLI grammar rule; splitting would scatter the parser"
)]
pub(super) fn command_from_positionals(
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
            command_options.reject_unless("input send", &["--force"])?;
            let force = command_options.force;
            match rest {
                [pane_id, text] => Ok(Command::InputSend {
                    pane_id: pane_id.clone(),
                    text: text.clone(),
                    force,
                }),
                [text] => match options.pane.clone() {
                    Some(pane_id) => Ok(Command::InputSend { pane_id, text: text.clone(), force }),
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
        [group, action, rest @ ..] if group == "skill" && action == "status" => {
            command_options.reject_unless("skill status", &[])?;
            if !rest.is_empty() {
                return Err(CliError::usage("skill status takes no arguments"));
            }
            Ok(Command::SkillStatus)
        }
        [group, action, rest @ ..] if group == "skill" && action == "install" => {
            command_options.reject_unless("skill install", &["--agent", "--dir", "--force"])?;
            if !rest.is_empty() {
                return Err(CliError::usage("skill install takes no positional arguments"));
            }
            if command_options.dir.is_some() && !command_options.agents.is_empty() {
                return Err(CliError::usage("--dir cannot be combined with --agent"));
            }
            Ok(Command::SkillInstall {
                agents: command_options.agents.clone(),
                dir: command_options.dir.clone().map(PathBuf::from),
                force: command_options.force,
            })
        }
        [group, rest @ ..] if group == "skill" => Err(CliError::usage(format!(
            "unknown skill command: {}\nRun `dinotty skill --help` for usage.",
            positionals[1..].join(" ")
        ))),
        [group, action, rest @ ..] if group == "workflow" && action == "attach" => {
            command_options.reject_unless("workflow attach", &["--agent"])?;
            if rest.len() > 1 {
                return Err(CliError::usage("workflow attach accepts at most one pane id"));
            }
            let pane_id = rest
                .first()
                .cloned()
                .or_else(|| options.pane.clone())
                .ok_or_else(|| missing("pane id (or set --pane / DINOTTY_PANE_ID)"))?;
            if command_options.agents.len() > 1 {
                return Err(CliError::usage("workflow attach accepts at most one --agent"));
            }
            Ok(Command::WorkflowAttach { pane_id, agent: command_options.agents.first().cloned() })
        }
        [group, action, sub, rest @ ..]
            if group == "workflow" && action == "worker" && sub == "add" =>
        {
            command_options.reject_unless(
                "workflow worker add",
                &["--title", "--agent", "--cwd", "--background"],
            )?;
            let run_id = rest.first().ok_or_else(|| missing("run id"))?;
            let argv = rest.get(1..).unwrap_or(&[]).to_vec().into_boxed_slice();
            if argv.first().is_some_and(|program| program.trim().is_empty()) {
                return Err(CliError::usage("argv[0] must not be empty"));
            }
            let title = command_options
                .title
                .clone()
                .filter(|title| !title.trim().is_empty())
                .ok_or_else(|| missing("--title <title>"))?;
            if command_options.agents.len() > 1 {
                return Err(CliError::usage("workflow worker add accepts at most one --agent"));
            }
            Ok(Command::WorkflowWorkerAdd(Box::new(WorkflowWorkerAddArgs {
                run_id: run_id.clone(),
                title,
                agent: command_options.agents.first().cloned(),
                cwd: command_options.cwd.clone().map(PathBuf::from),
                background: command_options.background,
                argv,
            })))
        }
        [group, action, sub, rest @ ..]
            if group == "workflow" && action == "seq" && sub == "add" =>
        {
            command_options
                .reject_unless("workflow seq add", &["--from", "--to", "--kind", "--text"])?;
            let run_id = rest.first().ok_or_else(|| missing("run id"))?;
            if rest.len() > 1 {
                return Err(CliError::usage("workflow seq add accepts exactly one run id"));
            }
            let from = command_options
                .from
                .clone()
                .filter(|value| !value.trim().is_empty())
                .ok_or_else(|| missing("--from <actor>"))?;
            let to = command_options
                .to
                .clone()
                .filter(|value| !value.trim().is_empty())
                .ok_or_else(|| missing("--to <actor>"))?;
            let kind = command_options
                .kind
                .clone()
                .filter(|value| !value.trim().is_empty())
                .ok_or_else(|| missing("--kind <kind>"))?;
            let text = command_options
                .text
                .clone()
                .filter(|value| !value.trim().is_empty())
                .ok_or_else(|| missing("--text <text>"))?;
            Ok(Command::WorkflowSeqAdd { run_id: run_id.clone(), from, to, kind, text })
        }
        [group, rest @ ..] if group == "workflow" => Err(CliError::usage(format!(
            "unknown workflow command: {}\nRun `dinotty workflow --help` for usage.",
            positionals[1..].join(" ")
        ))),
        [group, rest @ ..] if group == "wait" => {
            command_options.reject_unless(
                "wait",
                &["--until", "--timeout", "--interval", "--idle-for", "--run", "--after-seq"],
            )?;
            let until = parse_until(&command_options.until)?;
            let timeout = parse_duration_option(
                "--timeout",
                command_options.timeout.as_deref(),
                Duration::from_secs(3600),
            )?;
            // `--interval` is accepted for one release but ignored: wait is
            // event-driven now.
            if let Some(raw) = command_options.interval.as_deref() {
                if parse_duration("--interval", raw)?.is_zero() {
                    return Err(CliError::usage("--interval must be greater than zero"));
                }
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
            let run_id = command_options.run.clone().filter(|run| !run.trim().is_empty());
            let after_seq = match command_options.after_seq.as_deref() {
                Some(raw) => {
                    if run_id.is_none() {
                        return Err(CliError::usage("--after-seq requires --run <run_id>"));
                    }
                    Some(raw.trim().parse::<u64>().map_err(|_| {
                        CliError::usage(format!(
                            "invalid --after-seq {raw:?}: expected a non-negative integer"
                        ))
                    })?)
                }
                None => None,
            };
            let mut pane_ids: Vec<String> = Vec::new();
            for pane in rest {
                if !pane_ids.contains(pane) {
                    pane_ids.push(pane.clone());
                }
            }
            let wants_screen = until
                .iter()
                .any(|condition| matches!(condition, WaitUntil::Approval | WaitUntil::Change | WaitUntil::Idle));
            let wants_default_pane = wants_screen
                || (until.contains(&WaitUntil::WorkerDone) && run_id.is_none());
            if pane_ids.is_empty() && wants_default_pane {
                if let Some(pane_id) = options.pane.clone() {
                    pane_ids.push(pane_id);
                }
            }
            if wants_screen && pane_ids.is_empty() {
                return Err(missing("pane id (or set --pane / DINOTTY_PANE_ID)"));
            }
            if until.contains(&WaitUntil::WorkerDone) && run_id.is_none() && pane_ids.is_empty() {
                return Err(CliError::usage(
                    "--until worker_done requires --run <run_id> or at least one pane id",
                ));
            }
            Ok(Command::Wait { pane_ids, until, timeout, idle_for, run_id, after_seq })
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
        [group, rest @ ..] if group == "signal" => {
            command_options.reject_unless("signal", &["--note"])?;
            let [kind] = rest else {
                return Err(CliError::usage(
                    "signal expects one kind: done, blocked, failed, question, or working",
                ));
            };
            let normalized = kind.trim().to_ascii_lowercase();
            if !matches!(normalized.as_str(), "done" | "blocked" | "failed" | "question" | "working")
            {
                return Err(CliError::usage(format!(
                    "invalid signal kind {kind:?}: use done, blocked, failed, question, or working"
                )));
            }
            Ok(Command::Signal {
                kind: normalized,
                note: command_options.note.clone().unwrap_or_default(),
                pane_id: options.pane.clone(),
            })
        }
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
                    | "signal"
                    | "skill"
                    | "workflow"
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
        return Err(CliError::usage("missing --until approval|change|idle|worker_done"));
    }
    let mut until = Vec::new();
    for value in raw {
        let condition = match value.to_ascii_lowercase().as_str() {
            "approval" => WaitUntil::Approval,
            "change" => WaitUntil::Change,
            "idle" => WaitUntil::Idle,
            "worker_done" => WaitUntil::WorkerDone,
            _ => {
                return Err(CliError::usage(format!(
                    "invalid --until {value:?}: use approval, change, idle, or worker_done"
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
