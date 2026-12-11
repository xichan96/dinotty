# Dinotty tab and split management

All operations go through `dinotty tabs ...`; the HTTP layer is
`GET/POST /api/tabs`, `DELETE /api/tabs/:id`, `/rename`, `/pane` (split), and
`/pane/:pane/activate`. None of these require Open API, only the server token.

## When to use

- See which tabs exist, which pane they belong to, and which directory they are in
- Create a dedicated tab for a parallel task with a working directory, title, and startup command
- Close tabs you created, rename, split, or bring a tab to the foreground
- Multi-tab dispatch (together with `sessions.md` for screen reading/input)

Use `sessions.md` just to observe pane content; use `viewer.md` to open
files.

## Prerequisites

1. `dinotty --version` works; the instance is usually `DINOTTY_URL` or `http://127.0.0.1:8999`
2. `dinotty tabs list` returns results (confirms the token and instance)
3. Before creating a tab, confirm `cwd` exists; otherwise the server returns 400 `cwd must exist and be a directory`

```bash
dinotty tabs list
dinotty tabs list --json
```

## List tabs

Human output columns: `TAB ID / PANE ID / TITLE / CWD`. The title comes from
`layout.title` or the title of each leaf, joined with ` | ` for multiple leaves.
Remember the `tab_id` — close, rename, and split all use it.

## Create a tab

```bash
# Default shell with a working directory and title
dinotty tabs create --cwd /path/to/worktree --title "agent-1"

# Start a command directly; everything after -- is passed verbatim as the server argv
dinotty tabs create --cwd /path/to/repo --title "build" -- \
  /bin/bash -lc 'cargo test && cargo clippy'

# Start an agent with environment variables (POSIX)
dinotty tabs create --cwd /path/to/repo --title "claude" \
  --env ANTHROPIC_BASE_URL=https://api.example.com \
  --env ANTHROPIC_AUTH_TOKEN=sk-... \
  -- /opt/homebrew/bin/claude --permission-mode acceptEdits "Proofread the README"
```

Conventions:

- Pass an absolute path for `cwd`; without one the server uses the default workspace
- Use a short `title` (readable in the tab bar); it defaults to `Terminal`
- `argv` is passed verbatim to `POST /api/tabs` and **does not go through a shell**; when you need shell features, use `/bin/bash -lc '...'` explicitly
- Use **absolute paths** for agents/tools: Dinotty's PATH injection only covers `/opt/homebrew/bin` and `/usr/local/bin`, so bare names in nvm directories may fail to spawn
- `--env KEY=VALUE` prepends `/usr/bin/env KEY=VALUE ...` to argv (the HTTP API has no env field; this is the existing convention); argv is required and this is POSIX-only. Provider env cannot change without restarting the process on the server; recreate the tab to switch providers
- Everything after `--` belongs to argv, **including `--json`**; put global options before `--`:
  `dinotty --json tabs create --cwd /tmp -- /bin/sh -c 'sleep 60'`

On success:

```
Created tab <tab_id>
pane_id: <pane_id>
cwd: <resolved cwd>
```

## Close / rename / activate

```bash
dinotty tabs close <tab_id>
dinotty tabs rename <tab_id> "new title"
dinotty tabs activate <tab_id>          # activates the tab's first pane
dinotty tabs activate <tab_id> <pane_id>
```

`tabs close` ends every process in that tab. Only close tabs **you created**;
get the user's consent before closing tabs they already had (especially on 8999).

Known server behavior: rename writes the tab-level title, and later layout updates
(such as split) may overwrite it; if the title must survive, split first and
rename last.

## Split

```bash
dinotty tabs split <tab_id> --direction horizontal          # new pane on the right
dinotty tabs split <tab_id> --direction vertical --cwd /tmp  # new pane below
```

- `--direction`: `horizontal` (left/right) or `vertical` (up/down); `h`/`v` also work
- `--pane` (global option) specifies which pane to split; defaults to the tab's first pane
- `--cwd` only takes effect for local PTY splits; otherwise the source pane's cwd is inherited
- Success prints `Created pane <new_pane_id> in tab <tab_id>.`; observe the new pane with `dinotty screen <new_pane_id>` (Open API)

## Test instance port isolation (important)

End-to-end tests must not touch the user's 8999 instance:

```bash
DINOTTY_CONFIG_SUFFIX=-skills DINOTTY_TOKEN=<random> \
  ./target/debug/dinotty-server --port 589xx &

dinotty --url http://127.0.0.1:589xx --token <random> tabs list
dinotty --url http://127.0.0.1:589xx --token <random> tabs create --cwd "$PWD" --title test
# When done: close the tabs you created, then kill the 589xx process you started
```

- Each task owns a distinct 589xx port; `DINOTTY_CONFIG_SUFFIX` isolates the config and token files
- Only kill processes you started yourself; **never** kill or restart 8999
- Always `tabs close` test tabs when done, so the user's UI is not polluted

## Error handling

| code / symptom | Action |
|---|---|
| 400 `cwd must exist and be a directory` | `cwd` does not exist or is not a directory; use an absolute path |
| 400 `argv must be a non-empty array` | `--env` was given without a command after `--`, or argv[0] is empty |
| 404 `tab not found` | The tab is closed; run `tabs list` again |
| `TAB_NOT_FOUND` | The CLI cannot find that tab in `/api/tabs` (while resolving the pane for `split`/`activate`) |
| `UNKNOWN_PANE` | The target pane is not a live session |
| `REQUEST_FAILED` | The instance is not running or `--url` is wrong |

Related: `cli.md` (global options/error codes), `sessions.md` (screen reading and input),
`dispatch.md` (the complete workflow for dispatching tasks to multiple tabs).