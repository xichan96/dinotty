# Dinotty session screen reading and input

Use `dinotty sessions/screen/input` to observe and drive terminal sessions in
Dinotty. Typical situations: approving and tracking progress for parallel
agents across multiple tabs, checking whether a tab is stuck on an API error,
and nudging an agent with "continue".

## When to use

- You need to know what a pane currently shows (agent state, approval prompt, error)
- You need to send text or keys to an existing pane
- You are running the approval/progress loop for a multi-tab dispatch

Use `tabs.md` to create/close/split tabs, `workspace.md` to read and
write files, and `viewer.md` to show files to the user.

## Prerequisites (important)

`/api/sessions`, `/screen`, and `/input` all require **Settings → Open API** to
be enabled on the server; otherwise they return `OPEN_API_DISABLED`.
`tabs list` does not need Open API, so use it first to confirm the instance and
tabs.

```bash
dinotty tabs list              # no Open API needed
dinotty sessions list          # requires Open API
```

Inside a Dinotty tab, `DINOTTY_PANE_ID`/`DINOTTY_URL` are already injected; for
external calls pass `--pane` / `--url` / `--token`.

## List sessions

```bash
dinotty sessions list
dinotty sessions list --json
```

Human output includes `PANE ID / TAB ID / STATUS / SIZE / CWD`. Use it to find
the target pane and confirm which tab it belongs to (`/api/sessions` may return
an empty tab_id; the CLI fills it in from `/api/tabs`, while `--json` keeps the
raw payload).

## Read the screen

```bash
dinotty screen <pane_id>
dinotty screen <pane_id> --ansi
dinotty --pane <pane_id> screen        # pane comes from --pane/DINOTTY_PANE_ID
dinotty screen <pane_id> --json        # {"pane_id","content","size"}
```

Plain text by default; `--ansi` preserves escape sequences. The screen content
is in the JSON `content` field. Reading a screen is read-only: read first, then
decide whether to send input.

Reading hints: approval prompts often contain `to proceed?` or `Do you want to…`;
a working agent often shows `Bash(`/`Read(`/`Edit(`; an idle one often shows
`✻ Churned/Cooked for 0s`. **Idle does not mean done** — also check the task list
and the final summary (see `dispatch.md`).

## Send input

The API writes text into the PTY verbatim and does not append Enter:

```bash
dinotty input send <pane_id> 'ls -la
'
dinotty --pane <pane_id> input send $'ls -la\n'
dinotty input send <pane_id> $'\r'          # Enter
dinotty input send <pane_id> $'\x03'        # Ctrl-C
dinotty input send --force <pane_id> $'1\r' # approve a prompt (after reading the screen)
```

Key points:

- **Prompt guard**: automated writes (`input send`, Open API `/input`,
  `/api/input`, agent `/run` `/send`, MCP tools) are refused with `409
  pane_needs_attention` while the visible screen tail is an approval prompt or
  the queued-message editor. Read the screen first, choose the option by text,
  then resend with `--force` (or `"force": true`). Human typing in the UI is
  not guarded.
- The text must be a single argument; use shell quoting for spaces/newlines (`$'...'` is the clearest)
- Use `\r` for Enter (more reliable than `\n` in interactive TUIs); approval prompts often need another `\r`
- After sending, `sleep` a few seconds and read the screen to confirm (rendering lags)
- Input may be queued (when the composer is not ready the screen shows `Press up to edit queued messages`); send another `\r` to submit

## Safety boundaries (must follow)

1. **Confirm the target pane**: before sending, check pane id, tab title, and cwd with `tabs list` / `sessions list` / `screen` so you do not send to the wrong session
2. **Do not send into someone else's pane**: only observe read-only in tabs the user opened themselves; do not send input without explicit authorization
3. **Ask the user before destructive input**: always ask first for `rm -rf`, `git reset --hard`, `git push`, deployments, killing processes you did not start, restarting 8999, etc.
4. **Do not answer questions on the user's behalf**: when an agent asks the user a question in a tab (not a permission prompt), relay it to the user instead of deciding for them
5. **Choose approvals precisely**: use `don't ask again` only for narrow rules; do not approve blanket rules like `git add *`; use `printf '\r'` / `$'\r'` for Enter, and pass `--force` after reading the prompt (the guard refuses blind writes to prompt screens)

## Error handling

| code | Action |
|---|---|
| `OPEN_API_DISABLED` | Ask the user to enable Settings → Open API; screen reading/input is unavailable |
| `UNKNOWN_PANE` | The pane is closed or the id is stale; relocate with `tabs list` |
| `UNAUTHORIZED` / `FORBIDDEN` | Check `--token`/`DINOTTY_TOKEN` |
| `REQUEST_FAILED` | The instance is not running or `--url` is wrong |

Related: `cli.md` (commands and error codes), `tabs.md` (create/close/split),
`dispatch.md` (multi-tab dispatch and approval flow).