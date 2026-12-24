//! Command-line parsing. Hand-rolled to keep the CLI dependency-light; the
//! surface is intentionally small and documented in `docs/dinotty-cli.md`.

use std::path::PathBuf;
use std::time::Duration;

use crate::error::CliError;

#[path = "args_command.rs"]
mod command_parser;
use command_parser::command_from_positionals;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GlobalOptions {
    pub url: Option<String>,
    pub pane: Option<String>,
    pub token: Option<String>,
    pub json: bool,
    pub ansi: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkflowWorkerAddArgs {
    pub run_id: String,
    pub title: String,
    pub agent: Option<String>,
    pub cwd: Option<PathBuf>,
    pub background: bool,
    pub argv: Box<[String]>,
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
        force: bool,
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
        idle_for: Duration,
        run_id: Option<String>,
        after_seq: Option<u64>,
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
    Signal {
        kind: String,
        note: String,
        pane_id: Option<String>,
    },
    SkillStatus,
    SkillInstall {
        agents: Vec<String>,
        dir: Option<PathBuf>,
        force: bool,
    },
    WorkflowAttach {
        pane_id: String,
        agent: Option<String>,
    },
    WorkflowWorkerAdd(Box<WorkflowWorkerAddArgs>),
    WorkflowSeqAdd {
        run_id: String,
        from: String,
        to: String,
        kind: String,
        text: String,
    },
}

/// Pane conditions understood by `dinotty wait`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitUntil {
    Approval,
    Change,
    Idle,
    WorkerDone,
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
    Signal,
    Skill,
    Workflow,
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
    pub note: Option<String>,
    pub run: Option<String>,
    pub after_seq: Option<String>,
    pub reveal: bool,
    pub agents: Vec<String>,
    pub dir: Option<String>,
    pub force: bool,
    pub background: bool,
    pub from: Option<String>,
    pub to: Option<String>,
    pub kind: Option<String>,
    pub text: Option<String>,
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
            ("--note", self.note.is_some()),
            ("--run", self.run.is_some()),
            ("--after-seq", self.after_seq.is_some()),
            ("--reveal", self.reveal),
            ("--agent", !self.agents.is_empty()),
            ("--dir", self.dir.is_some()),
            ("--force", self.force),
            ("--background", self.background),
            ("--from", self.from.is_some()),
            ("--to", self.to.is_some()),
            ("--kind", self.kind.is_some()),
            ("--text", self.text.is_some()),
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

#[allow(
    clippy::large_enum_variant,
    reason = "one command is parsed per process; boxing would obscure the parser"
)]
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
#[cfg(test)]
pub fn parse(args: &[String]) -> Result<Invocation, CliError> {
    parse_with_default_pane(args, None)
}

/// Parse `args` with an optional default pane id (typically `DINOTTY_PANE_ID`).
/// The default is applied only when neither `--pane` nor a positional pane was
/// supplied, so commands whose pane argument may be omitted agree with the
/// documented `--pane <ID>` / `DINOTTY_PANE_ID` precedence.
///
/// # Errors
/// Returns the same usage errors as parsing without a default pane.
#[expect(
    clippy::too_many_lines,
    reason = "single pass over CLI tokens; splitting the option table would obscure precedence"
)]
pub fn parse_with_default_pane(
    args: &[String],
    default_pane: Option<String>,
) -> Result<Invocation, CliError> {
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
            "--force" => command_options.force = true,
            "--background" => command_options.background = true,
            "--url" | "--pane" | "--token" | "--cwd" | "--title" | "--env" | "--direction"
            | "--until" | "--timeout" | "--interval" | "--idle-for" | "--type" | "--agent"
            | "--dir" | "--from" | "--to" | "--kind" | "--text" | "--note" | "--run"
            | "--after-seq" => {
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
            other if other.starts_with("--note=") => {
                command_options.note = Some(strip_option_value("--note", other)?.to_string());
            }
            other if other.starts_with("--run=") => {
                command_options.run = Some(strip_option_value("--run", other)?.to_string());
            }
            other if other.starts_with("--after-seq=") => {
                command_options.after_seq =
                    Some(strip_option_value("--after-seq", other)?.to_string());
            }
            other if other.starts_with("--agent=") => {
                command_options.agents.push(strip_option_value("--agent", other)?.to_string());
            }
            other if other.starts_with("--dir=") => {
                command_options.dir = Some(strip_option_value("--dir", other)?.to_string());
            }
            other if other.starts_with("--from=") => {
                command_options.from = Some(strip_option_value("--from", other)?.to_string());
            }
            other if other.starts_with("--to=") => {
                command_options.to = Some(strip_option_value("--to", other)?.to_string());
            }
            other if other.starts_with("--kind=") => {
                command_options.kind = Some(strip_option_value("--kind", other)?.to_string());
            }
            other if other.starts_with("--text=") => {
                command_options.text = Some(strip_option_value("--text", other)?.to_string());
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

    if options.pane.is_none() {
        options.pane = default_pane.filter(|pane| !pane.trim().is_empty());
    }
    let command = command_from_positionals(&positionals, &options, &command_options)?;
    Ok(Invocation::Run { options, command })
}

/// Whether `args` explicitly passed the deprecated `wait --interval` option.
#[must_use]
pub fn uses_deprecated_wait_interval(args: &[String]) -> bool {
    args.iter().any(|arg| arg == "--interval" || arg.starts_with("--interval="))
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
        "--note" => command_options.note = Some(value),
        "--run" => command_options.run = Some(value),
        "--after-seq" => command_options.after_seq = Some(value),
        "--agent" => command_options.agents.push(value),
        "--dir" => command_options.dir = Some(value),
        "--from" => command_options.from = Some(value),
        "--to" => command_options.to = Some(value),
        "--kind" => command_options.kind = Some(value),
        "--text" => command_options.text = Some(value),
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
        Some("signal") => HelpTopic::Signal,
        Some("skill") => HelpTopic::Skill,
        Some("workflow") => HelpTopic::Workflow,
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
  input send <pane_id> <text>   Send text to a terminal pane (--force past prompts)
  screen <pane_id>              Print a terminal pane's screen
  workspace list|read|write|git
                                List, read, write, and diff workspace files
  wait [<pane_id>...]           Subscribe to pane events until a condition matches
  settings get|set|patch        Read or change Dinotty server settings
  notify <body>                 Send an in-app notification
  signal <kind> [--note <text>] Report a worker signal (OSC fallback)
  skill status|install          Install the Agent Skills package for local agents
  workflow attach|worker add|seq add
                                Attach a workflow run and record sequence events

Wait options:
  --until approval|change|idle|worker_done
                                Condition to wait for (repeatable, OR semantics)
  --timeout <dur>               Give up after this long; 0 waits forever (default: 1h)
  --idle-for <dur>              With --until idle: unchanged time (default: 15m)
  --run <run_id>                With --until worker_done: filter by workflow run
  --after-seq <n>               With --run: reconcile worker signals after sequence n

Settings options:
  --reveal                      With `settings get`: show secret values

Notify options:
  --title <title>               Notification title
  --type <type>                 info|success|warning|error|urgent (default: info)

Skill options:
  --agent <id>                  Target agent (repeatable; default: agents)
  --dir <path>                  Install into an explicit skill directory
  --force                       Overwrite locally modified skill files; with
                                `input send`: write past an approval/queue prompt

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
  dinotty [GLOBAL OPTIONS] input send <pane_id> <text> [--force]

Requires the server's Open API to be enabled (Settings -> Open API). The text
is written verbatim; add a trailing newline by quoting it, e.g. \"ls\\n\".
With --pane or DINOTTY_PANE_ID set, the pane argument may be omitted.

Automated writes are refused (409 pane_needs_attention) when the pane's visible
screen is an approval prompt or the queued-message editor. Read the screen
(`dinotty screen <pane>`), choose the intended option by text, and pass
--force to write anyway.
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
    "dinotty wait - subscribe to pane events until a condition matches

Usage:
  dinotty [GLOBAL OPTIONS] wait --until <condition>... [--run <run_id>]
      [--after-seq <n>] [--timeout <dur>] [--idle-for <dur>] [<pane_id>...]

Subscribes to the server event stream (WS /ws/events) and exits when one of
the --until conditions matches (OR semantics):

  approval     PaneAttention arrived for a watched pane (approval prompt or
               queued-message editor)
  change       PaneChanged arrived for a watched pane
  idle         a watched pane had no PaneChanged for --idle-for
  worker_done  WorkerSignal (done/blocked/failed/question) for --run or a
               watched pane

Durations accept s, m, and h suffixes (30s, 5m, 2h); a bare number is seconds.
Defaults: --timeout 1h (0 waits forever), --idle-for 15m. --idle-for requires
--until idle; --after-seq requires --run; worker_done always needs --run or
at least one pane id. approval/change/idle need at least one pane id.
--interval is deprecated and ignored.

Startup and reconnect reconcile once via GET /api/attention and the workflow
run (--run/--after-seq) so an edge that fired before subscribing is caught.
On a match the command prints a one-line summary; --json prints a JSON object
with reason and details. A timeout prints `timeout` and still exits 0. Errors
exit 1. approval uses the Open API reconciliation endpoint; the other
conditions only need the server token (or loopback local access).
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

#[must_use]
pub const fn signal_help() -> &'static str {
    "dinotty signal - report a worker signal

Usage:
  dinotty [GLOBAL OPTIONS] signal <done|blocked|failed|question|working>
      [--note <text>] [--pane <pane_id>]

POSTs /api/signal. This is the HTTP fallback for the reserved OSC
notification sequence (`OSC 777 notifysend;dinotty:worker;<kind>: <text>`).
The pane comes from --pane or DINOTTY_PANE_ID when run inside a Dinotty tab.
When the pane belongs to a workflow worker, the server updates worker.state
and appends a sequence event. Requires the server token; no Open API needed.
"
}

#[must_use]
pub const fn skill_help() -> &'static str {
    "dinotty skill - install the bundled Agent Skills package

Usage:
  dinotty skill status
  dinotty skill install [--agent <id>]... [--dir <path>] [--force]

The package is embedded in this binary; these commands never contact the
Dinotty server. With no --agent, it installs to the interoperable
~/.agents/skills/dinotty target.

Agents:
  agents     ~/.agents/skills/dinotty   (shared alias: Codex, Gemini, Zed, ...)
  claude     ~/.claude/skills/dinotty
  codex      ~/.codex/skills/dinotty    (older Codex builds)
  gemini     ~/.gemini/skills/dinotty
  copilot    ~/.copilot/skills/dinotty
  cursor     ~/.cursor/skills/dinotty
  opencode   ~/.config/opencode/skills/dinotty
  windsurf   ~/.codeium/windsurf/skills/dinotty
  cline      ~/.cline/skills/dinotty
  kiro       ~/.kiro/skills/dinotty

`--dir` installs the package directory verbatim (for project-scoped or
non-standard locations) and cannot be combined with --agent. Locally modified
files are left untouched unless --force is passed. `status` lists every known
target; --json prints the machine-readable report.
"
}

#[must_use]
pub const fn workflow_help() -> &'static str {
    "dinotty workflow - workflow runs and sequence events

Usage:
  dinotty [GLOBAL OPTIONS] workflow attach [<pane_id>] [--agent <id>]
  dinotty [GLOBAL OPTIONS] workflow worker add <run_id> --title <title>
      [--agent <id|default>] [--cwd <dir>] [--background] [-- <argv>...]
  dinotty [GLOBAL OPTIONS] workflow seq add <run_id> --from <actor> --to <actor>
      --kind <kind> --text <text>

`workflow attach` attaches a run to the manager pane (default: --pane /
DINOTTY_PANE_ID) and inserts or focuses the sequence-diagram plugin pane on its
right. `worker add` opens a new worker tab (default agent: the manager agent)
and registers it in the run; pass `--background` to run it without a tab.
Without an explicit argv the server launches the bare agent command from its
PATH; pass `-- <program> [args...]` (for example `-- /absolute/path/claude
--permission-mode acceptEdits`) when the agent needs an absolute executable path
or extra flags. Everything after `--` goes verbatim to the agent argv, so put
`--json` and other global options before `--`. `seq add` appends a collaboration sequence event recorded by
the manager; `--from`/`--to` must be `user`, `manager`, or a worker id returned
by `worker add` (w1, w2, ...).
"
}

#[cfg(test)]
#[path = "args_tests.rs"]
mod tests;
