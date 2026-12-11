# Dinotty workspace file operations

`dinotty workspace ...` accesses **a pane's workspace** (the pane's cwd) through
`/api/workspace/{list,raw,meta,file,git-changes,git-file-diff}`. The path jail
matches Dinotty's file browser.

## When to use

- You need to see what is in a user's Dinotty tab workspace (directories, sizes, links)
- You need to read workspace file content (especially remote or someone else's pane, or when the local path is uncertain)
- You need to write a file into the user's workspace (land it from stdin)
- You need an overview of workspace git changes, or one file's HEAD vs working-tree content
- You need to show HTML/images/PDF to the user: use `viewer.md` instead

If you are only developing in your own worktree, plain `cat`/`rg`/`git` is
faster; use the CLI when the target is **the pane the user is using** or
a remote instance.

## Prerequisites

1. `dinotty tabs list` to find the target `tab_id`/`pane_id`
2. The pane must be a local or supported remote session; git commands over SSH return 409
3. Inside a Dinotty tab `DINOTTY_PANE_ID` is already injected; otherwise pass `--pane`

## Path rules (important)

- Paths are relative to the pane workspace, **not** the current directory where the CLI runs
- The server strips leading `/` and rejects any `..` segment: `/tmp/a` means `<workspace>/tmp/a`, not local `/tmp/a`
- Symlinks are jail-checked by their canonical path; escaping the workspace returns 403 `outside workspace`
- To open a local file outside the workspace, use `viewer.md` (it stages it into `.claude/artifacts/`); do not try to bypass the jail with workspace commands

## List directories

```bash
dinotty workspace list              # workspace root
dinotty workspace list src          # relative subdirectory
dinotty workspace list src --json   # {cwd, path, entries:[{name,is_dir,size,is_symlink,is_cycle}]}
```

Human output is `NAME / TYPE / SIZE`; `dir`, `file`, `link`, and `link (cycle)`
distinguish directories, files, and symlinks. Do not recurse into links marked
`is_cycle`.

## Read

```bash
dinotty workspace read Cargo.toml
dinotty workspace read assets/logo.png | file -
dinotty workspace read Cargo.toml --json       # text preview (/meta)
```

- Plain output uses `/api/workspace/raw` and writes the bytes to stdout verbatim, so it can be piped and used for binary data
- The server caps single-file downloads at 500 MiB; beyond that is `FILE_TOO_LARGE`
- `--json` switches to `/api/workspace/meta`: it returns `kind`, `language`, `content`, `truncated`, and `mime`. Text previews are capped at 512 KiB; use plain output for the full content
- Binary files are `kind: "unsupported"` under `--json`; use plain output to read the raw bytes

## Write

```bash
printf '# Notes\n' | dinotty workspace write notes.md -
dinotty workspace write src/generated.rs - < /tmp/generated.rs
```

- The trailing `-` is required; content is read from stdin
- Content is a UTF-8 string (the `content` field of `PUT /api/workspace/file`); the server cap is 500 MiB
- The target parent directory must already exist; paths outside the workspace are rejected
- This overwrites existing files — run `workspace read <path>` first or confirm the user's intent; do not overwrite files the user did not mention

## git

```bash
dinotty workspace git status            # changed files + added/removed lines + repo/HEAD
dinotty workspace git status --json     # full /git-changes payload
dinotty workspace git diff src/a.rs      # whole-file HEAD vs working-tree content
dinotty workspace git diff src/a.rs --json
```

- `git status` maps to `/api/workspace/git-changes`: `is_git_repo`, `repo_root`, `head`, summary, and per-file `status/additions/deletions/binary/conflicted`
- `git diff` maps to `/api/workspace/git-file-diff` and returns the **whole file** as it is at HEAD plus its current content, not a unified patch; for hunks run `git diff` directly in your local worktree
- git endpoints on SSH panes return 409 `git_unavailable_for_backend`

## Error handling

| code / symptom | Action |
|---|---|
| `INVALID_PATH` | The path contains `..`; use a workspace-relative path |
| `OUTSIDE_WORKSPACE` / `SCOPE_DENIED` | Outside the workspace or a sensitive directory; use staging via `viewer.md` |
| `NOT_FOUND` / `NOT_A_FILE` / `NOT_A_DIRECTORY` | Wrong path or type; run `workspace list` first |
| `CWD_UNAVAILABLE` | The remote pane has no local workspace |
| `GIT_UNAVAILABLE` | SSH/remote panes do not provide git data |
| `UNKNOWN_PANE` | The pane is closed; relocate it |
| `FILE_TOO_LARGE` | Exceeds the 500 MiB download cap |

## Extend rather than script

Capabilities the CLI does not cover yet (create/delete/rename/move, search
outside `.claude`, a full `free` listing):

- If you have the Dinotty source checkout, prefer adding a subcommand under
  `cli/` (reuse `api.rs`/`error.rs`, add `--json`, `--help`, and unit tests),
  then update the CLI docs in the same change.
- Without the source, report the missing capability to the user instead of
  writing a one-off script. Do not put temporary Python/bash scripts in skill
  directories, and do not commit troubleshooting scripts.

## Safety boundaries

- Write operations only land inside the target pane's workspace; do not use workspace commands for deletion or cleanup
- Confirm the target path and the user's intent before writing; overwriting an existing file is destructive
- Do not touch system directories outside the main repository, and do not modify `/Applications` or user data
- Use port 589xx with isolated config for test instances; see `tabs.md`

Related: `cli.md` (global options/error codes), `viewer.md` (show files to the user),
`tabs.md` (locate panes/tabs), `sessions.md` (screen reading and input).