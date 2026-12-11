# Open files with Dinotty

Users often operate Dinotty through the web client or remotely: a window opened
locally with `open file.html` is invisible to them. Push every file meant for
the user into Dinotty's file viewer; the web client shows it as a full-screen
overlay, and the desktop app opens it in the main window.

## When to use

- The deliverable is HTML / Markdown / PDF / an office document / an image and the user should see it directly
- The user says "open / preview / show this file", or asks to open it in the file browser
- The file is outside the current workspace (e.g. `/tmp`) and Dinotty should copy it in automatically

Use `tabs.md` / `sessions.md` / `workspace.md` when you only need to manage
tabs, read screens, or write files. This reference is the general entry point
for every file type, including HTML; the legacy Python fallback for machines
without the CLI is documented at the end.

## Prerequisites

1. `command -v dinotty` succeeds; otherwise install it per `cli.md`
2. Inside a Dinotty tab, `DINOTTY_PANE_ID`/`DINOTTY_URL` are already injected, so no extra arguments are needed
3. The main Dinotty UI (desktop window or web client) is connected; otherwise it returns `NO_UI_CLIENT`

```bash
dinotty tabs list          # confirm the instance and pane are available (read-only)
dinotty --help             # confirm the CLI is installed
```

## Commands

```bash
dinotty viewer open /path/to/report.pdf
dinotty viewer open ./docs/mockups/layout.html
dinotty viewer open --json ./chart.png
```

Specify the instance / pane / token (when not inside a Dinotty tab):

```bash
dinotty --url http://127.0.0.1:8999 --pane <pane_id> viewer open /tmp/page.html
```

On success:

```
Opened .claude/artifacts/page.html
request_id: 2ce0f5b3-...
delivered_clients: 2
```

`delivered_clients: 0` means no UI is connected (usually `NO_UI_CLIENT`).

## Paths and staging

| Case | Handling |
|---|---|
| File inside the workspace | Opened directly by its workspace-relative path |
| File outside the workspace (`/tmp`, `~/Downloads`, etc.) | Copied to `<workspace>/.claude/artifacts/` first; same name and content is reused, same name with different content gets `-1`, `-2` |
| Relative path | Resolved against the CLI's current directory, then canonicalized |
| Directory / special file | `NOT_A_FILE` |
| Above the viewer's size limit | `FILE_TOO_LARGE` |

The path jail matches the workspace file browser: `GET /api/workspace/cwd?pane_id=...`
determines the workspace root; files from other workspaces enter through
`.claude/artifacts/`.

## File types

The viewer is read-only and picks a renderer by extension:

- `.html`: preview iframe (`allow-scripts`, no same-origin); self-contained pages are interactive
- `.md` / `.markdown`: Markdown rendering
- `.pdf`: embedded PDF
- `.docx` / `.xlsx` / `.pptx` and other office formats: converted to a preview
- `.png` / `.jpg` / `.webp` / `.gif` and other images: displayed directly
- Other text: syntax-highlighted read-only text

When HTML references CSS/JS/images in the same directory, Dinotty resolves the
relative paths with a preview-token; put the assets next to the HTML file.

## Error handling

| code | Action |
|---|---|
| `NO_UI_CLIENT` | Ask the user to open the Dinotty desktop window or web client first |
| `UNKNOWN_PANE` | `DINOTTY_PANE_ID` is stale (the tab was closed); rerun in the current tab, or run `tabs list` first |
| `PATH_NOT_FOUND` | The path does not exist or is unreadable; retry with an absolute path |
| `OUTSIDE_WORKSPACE` | Staging failed; check that the workspace is writable |
| `CWD_UNAVAILABLE` / `SSH_UNSUPPORTED` | SSH/remote panes have no local workspace; the viewer is unavailable |
| `REQUEST_FAILED` | Dinotty is not running or `--url` is wrong |

## Safety boundaries

- **Do not** run `open`, `xdg-open`, `start`, or launch a local browser
- The viewer is read-only and never modifies user files; staging only writes to `<workspace>/.claude/artifacts/`
- Put temporary artifacts in `.claude/artifacts/` (already gitignored); keep long-lived ones in `docs/mockups/` and commit them with the code
- On a remote instance you can only open files that already exist in the server's workspace; local staging is invisible to the server

## Legacy HTML fallback

If the `dinotty` binary is not installed, open HTML through the legacy script
instead of launching a browser:

```bash
python3 <skill-dir>/scripts/open_in_dinotty.py /path/to/page.html
```

`<skill-dir>` is the directory containing `SKILL.md`.

It implements the same resolve → stage → `POST /api/sessions/:pane_id/viewer`
flow as `dinotty viewer open`. Keep the script; new flows should use the CLI.

Related: `cli.md` (token/error codes), `workspace.md` (view/write workspace
files), `tabs.md` (tab management), `sessions.md` (screen reading and input).