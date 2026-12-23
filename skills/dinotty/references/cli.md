# dinotty CLI base reference

All Dinotty operations go through the `dinotty` command; do not write a
one-off Python/bash script for each task. This reference is the single entry
point for commands, arguments, authentication, and error codes. It assumes a
running Dinotty instance and the `dinotty` binary; no source checkout is
required.

## When to use

- You need to confirm whether a Dinotty operation has a command and how its arguments are written
- You need to troubleshoot token, port, or connection issues
- A command in another reference (viewer/sessions/tabs/workspace) failed and you need to look up its error code

Prefer the dedicated reference for concrete tasks: `viewer.md` to open files,
`tabs.md` to manage tabs, `sessions.md` to read screens and send input,
`workspace.md` to read and write files.

## Install and self-check

The Dinotty desktop installer bundles the CLI with the app:

| Platform | Bundled location | PATH |
|---|---|---|
| macOS (DMG) | `/Applications/Dinotty.app/Contents/MacOS/dinotty` | First launch offers a `/usr/local/bin/dinotty` symlink when the app is in `/Applications` or `~/Applications`; retry from Settings → Advanced |
| Windows (NSIS) | `%LOCALAPPDATA%\Dinotty\dinotty.exe` (next to `Dinotty.exe`) | The installer adds the install directory to the user PATH |
| Linux (deb) | `/usr/bin/dinotty` | Already on PATH |
| Linux (AppImage) | copied to `~/.local/bin/dinotty` (or another writable PATH directory) | Settings → Advanced → Command line tool |

Older installations may not have been wired into PATH yet. Resolve the command
before running it, falling back to the bundled path:

```bash
DINOTTY_BIN="$(command -v dinotty || true)"
for candidate in \
  /Applications/Dinotty.app/Contents/MacOS/dinotty \
  "$HOME/Applications/Dinotty.app/Contents/MacOS/dinotty" \
  "${LOCALAPPDATA:-}/Dinotty/dinotty.exe"; do
  if [ -z "$DINOTTY_BIN" ] && [ -x "$candidate" ]; then
    DINOTTY_BIN="$candidate"
  fi
done
```

Use `"$DINOTTY_BIN"` in place of `dinotty` in every command when PATH resolution
fails. If no bundled binary exists either, install one from a release artifact
or build it from the repository:

```bash
cargo install --path <dinotty-repo>/cli   # installs to ~/.cargo/bin/dinotty
```

Verify the client:

```bash
"$DINOTTY_BIN" --version
"$DINOTTY_BIN" --help
```

The same binary can install or update this skill package for local agents
(the files are embedded in it):

```bash
"$DINOTTY_BIN" skill status
"$DINOTTY_BIN" skill install --agent agents --agent claude
```

If the CLI is unavailable, finish the user's task first when possible (the
bundled legacy script `scripts/open_in_dinotty.py`, documented in `viewer.md`,
covers HTML), then tell the user to install the CLI.

## Runtime environment

Inside a Dinotty terminal tab, Dinotty injects:

- `DINOTTY_URL`: address of the current instance; the desktop default is `http://127.0.0.1:8999`
- `DINOTTY_PANE_ID`: the current pane; `viewer`/`workspace`/`screen` can omit `--pane`

Outside a Dinotty tab, pass `--url` and `--pane` explicitly (or set the
environment variables of the same name).

## Global options

| Option | Environment variable | Default | Notes |
|---|---|---|---|
| `--url <URL>` | `DINOTTY_URL` | `http://127.0.0.1:8999` | A missing scheme gets `http://` prepended |
| `--pane <ID>` | `DINOTTY_PANE_ID` | — | Default pane id |
| `--token <TOKEN>` | `DINOTTY_TOKEN` | — | Auth token |
| `--json` | — | off | Machine-readable JSON output; errors go to stderr |
| `--ansi` | — | off | `screen` preserves ANSI escapes |
| `-h/--help` | — | — | Put it after a command to see that subcommand's help |
| `-V/--version` | — | — | Version |

Global options may appear before or after the command. Anything after `--` is no
longer parsed as an option (used by `tabs create -- <argv...>`).

### Token resolution order

1. `--token`
2. `DINOTTY_TOKEN`
3. `GET /api/auto-token` (loopback addresses only)
4. The token file written by the desktop app: macOS `~/Library/Application Support/dinotty/token`, Linux `~/.local/share/dinotty/token` (or `$XDG_DATA_HOME`), Windows `%APPDATA%\dinotty\token`
5. When `DINOTTY_CONFIG_SUFFIX` is set (e.g. `-skills`), look for `dinotty<suffix>/token` first

If none exist, requests are sent without `Authorization`; they still work when
the server has no token or allows loopback access.

## Command table

| Command | Purpose | Needs Open API |
|---|---|---|
| `viewer open <file>` | Open a file in the main UI's file viewer (auto-staged when outside the workspace) | No |
| `sessions list` | List terminal sessions | Yes |
| `screen [pane_id]` | Print a pane's current screen | Yes |
| `input send <pane_id> <text>` | Write text into a pane | Yes |
| `wait --until <condition>... [pane_id...]` | Wait for approval, change, or idle on panes | Yes |
| `tabs list` | List tabs (id/pane/title/cwd) | No |
| `tabs create [--cwd --title --env] [-- argv...]` | Create a tab | No |
| `tabs close <tab_id>` | Close a tab (ends its panes) | No |
| `tabs rename <tab_id> <title>` | Rename a tab | No |
| `tabs split <tab_id> --direction h\|v` | Split a pane | No |
| `tabs activate <tab_id> [pane_id]` | Activate a tab/pane | No |
| `workspace list [path]` | List a workspace directory | No |
| `workspace read <path>` | Output a file's raw bytes | No |
| `workspace write <path> -` | Write a file from stdin | No |
| `workspace git status` | Overview of workspace git changes | No |
| `workspace git diff <path>` | HEAD vs working-tree content of one file | No |
| `settings get [<path>]` | Print all settings or one path (secrets redacted) | No |
| `settings set <path> <value>` | Change one setting | No |
| `settings patch <json\|->` | Merge-patch several settings | No |
| `notify <body>` | Send an in-app notification | No |
| `workflow attach [pane] [--agent <id>]` | Attach a workflow run to a manager pane and open/focus the sequence-diagram pane | No |
| `workflow worker add <run_id> --title <title> [--agent <id|default>] [--background] [-- <argv>...]` | Open a worker tab (or run with `--background`, no tab) and register it in the run | No |
| `workflow seq add <run_id> --from <a> --to <b> --kind <k> --text <t>` | Append a collaboration sequence event | No |
| `skill status` / `skill install` | Install the embedded Agent Skills package into local agent directories; no server needed | No |

Run `dinotty <group> --help` for the full argument list of any command.

### Workflow actors and worker argv

- `workflow worker add` uses the built-in bare agent command (`claude`,
  `codex`, `opencode`) unless an explicit argv is given after `--`. Pass
  `-- /absolute/path/to/agent [args...]` when the server's PATH resolves to a
  broken shim or misses the real binary (for example a working binary under
  `~/.npm-global/bin`). Everything after `--` goes verbatim to the worker argv,
  so put `--json` before `--`; `--json` returns the registered `worker.id`.
- `workflow seq add --from/--to` accepts only `user`, `manager`, or a worker id
  registered in the run (`w1`, `w2`, …). Unknown actors fail with
  `unknown_actor`; the error lists the valid ids.
- Create workers with `worker add` rather than `tabs create`: only registered
  workers appear as sequence-diagram participants.

## Waiting for pane events

`dinotty wait --until approval|change|idle [--until ...] [--timeout 30m]
[--interval 3s] <pane...>` polls the panes and exits on the first matching
condition. `--until` is repeatable (OR semantics); `--until idle` uses
`--idle-for` (default 15m). `approval` only inspects the last 20 lines of the
screen, so a prompt that scrolled into history does not re-trigger. A timeout
still exits 0, so use `--json` to tell it apart from an event. This is the
event-driven watcher behind multi-tab dispatch; see `dispatch.md`. It does not
observe git state.

## Settings and notifications

`settings get/set/patch` read and write the whole server settings object;
`notify` sends an in-app notification. Paths are dot-separated
(`notification.enabled`, `notification.keyword_match.0.pattern`). `settings get`
redacts passwords/keys/tokens unless `--reveal` is passed. See `settings.md`
for the schema, the UI-tab mapping, and the per-device notification presentation
settings that the API cannot change.

## Output and errors

- Human output prints tables/content directly; `--json` prints the server payload or `{"ok":false,...}`
- Exit codes: `0` success, `1` API/runtime error, `2` usage error
- Error format: `CODE: message` plus an optional `hint:`

Common codes: `REQUEST_FAILED` (cannot connect or wrong URL), `UNAUTHORIZED`/`FORBIDDEN`
(token), `OPEN_API_DISABLED` (enable Open API in settings), `UNKNOWN_PANE`
(pane expired; rerun `sessions list`), `TAB_NOT_FOUND`/`NOT_FOUND` (tab or path
does not exist), `FILE_TOO_LARGE`, `PATH_NOT_FOUND`, `SCOPE_DENIED`.

## Boundaries

- Do not kill or restart the instance the user is using (8999 by default). Use a temporary instance on port 589xx for end-to-end tests; see the port isolation section in `tabs.md`.
- Do not push and do not modify user data; the CLI only reads and writes explicitly.
- On a remote instance, `viewer open` cannot stage a local file on the server; it can only open files that already exist in the server's workspace.

Related: `viewer.md` (including the legacy HTML fallback), `sessions.md`,
`tabs.md`, `workspace.md`, `dispatch.md`, `supervisor.md`.