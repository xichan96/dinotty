---
name: dinotty
description: Operate a running Dinotty instance through the `dinotty` CLI. Use for opening or previewing files in the Dinotty UI, inspecting tabs and terminal sessions, reading a pane's screen, sending input or approving an agent, opening/closing/renaming/splitting tabs, reading or writing a pane's workspace, dispatching parallel agents into tabs, or supervising a long-running agent's CI and PRs.
# `allowed-tools` is optional and host-specific (Claude Code uses it for
# pre-approval); other agents ignore it. Keep it to the portable tools plus the
# optional scheduler used by the supervisor fallback.
allowed-tools: Bash, Read, Write, Edit, CronCreate, CronDelete, CronList
---

# Dinotty

All Dinotty operations go through the `dinotty` CLI. This skill is
self-contained: it assumes only a running Dinotty instance and the `dinotty`
binary, not a source checkout. It is a router: read only the reference that
matches the task.

This package follows the portable Agent Skills format and is **not tied to one
agent**. It needs shell and file read/write access. Where a reference mentions a
host-specific feature (scheduled tasks, todo lists, subagents), treat it as
optional: use your host's equivalent when it exists, otherwise follow the shell
fallback given there. The core commands and safety rules are identical in every
agent.

**Read the matching reference before the first mutating action** in a task:
writing a file, sending input, approving a prompt, or creating/closing a tab.
The core table below is a map, not the full contract.

## Prerequisites

- Dinotty is running (default `http://127.0.0.1:8999`).
- The `dinotty` binary is available. The desktop app can put it on PATH
  (macOS offers a `/usr/local/bin/dinotty` symlink when the app is in
  `/Applications` or `~/Applications`; the Windows installer adds the install
  directory; the Linux deb installs `/usr/bin/dinotty`). Older installs may not
  have it on PATH yet: the bundled binaries live at
  `/Applications/Dinotty.app/Contents/MacOS/dinotty` (or under
  `~/Applications`) and `%LOCALAPPDATA%\Dinotty\dinotty.exe`.
  `references/cli.md` shows how to resolve either form.
- `sessions`, `screen`, and `input send` need **Settings → Open API** enabled.
  `wait` needs it only for `--until approval` (the `/api/attention` reconcile);
  `wait --until change|idle|worker_done`, `signal`, `viewer`, `tabs`,
  `workspace`, `settings`, and `notify` do not.
- Notification DND, quiet hours, popup, sounds, and device text overrides are
  **per-device UI settings** stored in the browser; the server API and CLI
  cannot change them. Only the server-side `notification.*` config is
  writable through `settings`.

## Mode selection and confirmation

You are the manager for this workflow: the agent the user is already talking to.
Before mutating anything, infer the workflow mode from the conversation so far
(a finished design, task list, follow-up plan, etc.):

| Mode | Use when | Read |
|---|---|---|
| single task | one focused task to do directly | `references/tabs.md`, `references/sessions.md` |
| parallel dispatch | multiple independent tasks; N workers | `references/dispatch.md` |
| long-run supervision | a long-running agent with PR/CI follow-up | `references/supervisor.md` |
| view file | show HTML/Markdown/PDF/images to the user | `references/viewer.md` |

Rules:

- If the conversation already implies a mode, do not ask a menu. State the
  inferred mode in one line and present a short execution plan.
- If there is no useful context or the intent is ambiguous, ask one concise
  question with at most four numbered options in the user's language.
- **Confirm before creating tabs, worktrees, or worker agents** unless the user
  explicitly told you to proceed without confirmation in this session.
- The confirmation plan must include: mode, task split, worker count,
  **worker agent(s)**, and cwd.
- **Worker agent selection**: default is the agent used in this conversation
  (you). Before planning, list agents installed on this machine with
  `dinotty skill status --json` (for example Claude Code, Codex, opencode) and
  offer them; the user may choose default or any installed agent, optionally
  per worker. Do not assume an agent is installed when detection says it is not.
- **Approval boundary**: the user approves the manager only. Handle worker
  approval prompts yourself per the matching reference; escalate to the user
  only when a decision needs the owner. Record approval decisions in the
  sequence diagram per the matching reference (one yellow `approval` /
  `attention` event per decision; routine allow-list approvals and repeated
  prompts are not recorded).
- If the installed `dinotty` supports `workflow` commands (`dinotty workflow
  --help` succeeds), call `dinotty workflow attach --pane "$DINOTTY_PANE_ID"
  --agent <claude|codex|opencode>` after confirmation to auto-open the
  sequence-diagram pane; `<agent>` identifies the current manager agent and is
  the default worker agent. **Create every parallel worker with `dinotty
  --json workflow worker add <run_id> --title <title> [--agent <id|default>]
  [--background]`, and record its returned `worker.id` (w1, w2, …).** Workers
  open a new tab by default; pass `--background` only when the user explicitly
  asks for a headless worker. Never create unregistered worker tabs with
  `tabs create` in place of `worker add`: a failed `worker add` must be retried
  with a corrected command or reported, not silently replaced. If the bare
  agent command is not executable on the server (for example a stale
  `/opt/homebrew/bin/claude` while the working binary lives in
  `~/.npm-global/bin`), pass an explicit argv after `--`:
  `dinotty --json workflow worker add <run_id> --title <title> --agent claude --
  /absolute/path/to/claude [args...]`. When recording progress with `dinotty
  workflow seq add <run_id> --from <actor> --to <actor> --kind <kind> --text
  <text>`, `<actor>` MUST be `user`, `manager`, or a registered `worker.id`
  returned by `worker add`; invented names such as `backend` or `ui` are
  rejected with `unknown_actor`. Only when the `workflow` commands are absent
  from the installed CLI should you continue with the normal `tabs` flow.
- After confirmation, read the matching reference and execute.

## Pick a reference

| Task | Read |
|---|---|
| Install/upgrade the CLI; token, global options, command and error reference | `references/cli.md` |
| Open HTML/Markdown/PDF/office/images in the Dinotty UI, with staging | `references/viewer.md` |
| List sessions, read a pane's screen, send text/keys, approval safety | `references/sessions.md` |
| List/create/close/rename/split/activate tabs; argv/env conventions | `references/tabs.md` |
| List/read/write workspace files, path jail, git status/diff | `references/workspace.md` |
| Dispatch a batch of tasks to parallel agents in worktrees and tabs | `references/dispatch.md` |
| Supervise a long-running agent: CI/PR checks, merges, cron fallback | `references/supervisor.md` |
| Read/write all server settings; notification config; send test notifications | `references/settings.md` |

## Core commands

| Command | Purpose | Open API |
|---|---|---|
| `viewer open <file>` | Open a file in the main UI's file viewer (stages outside files) | No |
| `sessions list` | List terminal sessions | Yes |
| `screen [pane_id]` | Print a pane's current screen | Yes |
| `input send <pane_id> <text> [--force]` | Write text into a pane (`--force` past approval/queue prompts) | Yes |
| `wait --until <condition>... [--run <id>] [pane_id...]` | Subscribe to pane events until approval, change, idle, or worker_done | Approval only |
| `signal <kind> [--note <text>]` | Report a worker signal (OSC fallback) | No |
| `tabs list` | List tabs (id/pane/title/cwd) | No |
| `tabs create [--cwd --title --env] [-- argv...]` | Create a tab | No |
| `tabs close/rename/split/activate` | Manage tabs and panes | No |
| `workspace list/read/write/git` | Read, write, and diff workspace files | No |
| `settings get/set/patch` | Read or change any server setting | No |
| `notify <body>` | Send an in-app notification | No |

`dinotty <group> --help` has the full argument list; the references below carry
the operational contract.

## Runtime quick reference

Inside a Dinotty terminal tab, Dinotty injects `DINOTTY_URL` (default
`http://127.0.0.1:8999`) and `DINOTTY_PANE_ID`, so `viewer`, `workspace`,
`screen`, `signal`, and `wait` can omit `--pane`. Outside a tab, pass `--url`, `--pane`,
and `--token` (or the environment variables). Token precedence: `--token`,
`DINOTTY_TOKEN`, `/api/auto-token` on loopback, then the desktop token file.
`--json` makes output machine-readable; errors go to stderr as
`CODE: message` with an optional `hint:`.

Exit codes: `0` success, `1` API/runtime error, `2` usage error.

## Waiting for pane events

`dinotty wait --until approval|change|idle|worker_done [--until ...]
[--run <run_id>] [--after-seq <n>] [--timeout 30m] [--idle-for 15m]
[<pane_id>...]` subscribes to the server event stream (`WS /ws/events`) and
exits on the first matching condition (`--until` is repeatable, OR semantics);
no screen polling. `approval`/`change`/`idle` need a pane list;
`worker_done` needs `--run` or a pane list; `--idle-for` needs `--until idle`;
`--after-seq` needs `--run`; `--interval` is deprecated and ignored.

- `approval`: the pane's visible tail matched an approval prompt or the
  queued-message editor (`PaneAttention` event, last 20 lines, trailing empty
  rows ignored).
- `change`: the pane's visible screen changed (`PaneChanged`).
- `idle`: a watched pane had no `PaneChanged` for `--idle-for`.
- `worker_done`: a worker signalled `done`/`blocked`/`failed`/`question`
  through the reserved OSC sequence (`OSC 777 notifysend;dinotty:worker;done:
  <text>` or OSC 9 prefix `dinotty:worker:`) or `dinotty signal`.
- Any watched pane closing exits with `pane_closed`.

Startup and every reconnect reconcile once with `GET /api/attention`
(`approval`, needs Open API) and the workflow run (`--run`/`--after-seq`), so an
edge that fired before the subscription is still caught. A timeout still exits
0, so use `--json` to tell an event from a timeout; `--json` includes `kind`,
`marker`, `text`, `run_id`, `worker_id`, `seq` as applicable. This replaces
ad-hoc watcher scripts for multi-tab dispatch; it does not observe git state.

## Worker signals

Workers report completion without needing the CLI or a token by writing the
reserved OSC notification to their terminal (`printf
'\033]777;notifysend;dinotty:worker;done: <summary>\007' > /dev/<tty>`); see
`references/dispatch.md` for the ancestor-tty snippet. `dinotty signal <kind>
[--note <text>] [--pane <id>]` is the HTTP fallback (same `done|blocked|failed
|question|working` kinds). A matching workflow worker gets `worker.state`
updated and a `run.sequence` event appended; the event is delivered regardless
of notification settings, while the UI notification is gated by them.

## Safety boundaries

- Do not kill or restart the instance the user is using (8999 by default). Test
  instances use port 589xx with an isolated `DINOTTY_CONFIG_SUFFIX`.
- Do not push or modify user data. The CLI only reads and writes explicitly.
- Send input only to panes you created or that the user delegated to you.
  Reading the user's own tabs is fine; sending input is not.
- Ask before destructive actions: `rm -rf`, `git reset --hard`, `git push`,
  deployments, killing processes you did not start.
- Do not answer questions on the user's behalf; relay them.
- Automated `input` writes are refused with `pane_needs_attention` while the
  target shows an approval prompt or the queued-message editor. Read the screen
  first, choose the option by text, then resend with `--force`.
- When approving agent prompts, choose by text, not by option number; option
  counts vary. Never approve blanket rules such as `git add *`.
- Do not launch a local browser (`open`, `xdg-open`, `start`) when the user is
  working through Dinotty; use `viewer open`.
- `settings get` redacts passwords/keys/tokens by default. Do not pass
  `--reveal` unless the user explicitly needs the secrets, and never paste the
  output into chat, logs, commits, or reports.

## Scripts

Only two scripts remain, both bundled in `scripts/` next to this `SKILL.md`,
and both cover cases outside the CLI's control plane:

- `scripts/open_in_dinotty.py` — legacy fallback when `dinotty` is not
  installed (see `references/viewer.md`).
- `scripts/watch_prs.sh` — watches GitHub CI checks, which Dinotty does not
  expose (see `references/supervisor.md`).

Do not add new helper scripts; extend the CLI and its references instead.

## Optional source checkout

If the Dinotty source is available, `docs/dinotty-cli.md` and
`docs/en/internals/` have deeper design notes. They are **not** required to use
this skill, and nothing in `references/` depends on them.