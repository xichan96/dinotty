# Dinotty skill

Reusable Claude Code skill for driving a running Dinotty instance. The skill is
**self-contained**: everything needed to use it is in this directory. It does
not require the Dinotty source tree; only developing the CLI does.

`SKILL.md` is a short router with the core command table and safety rules; the
detailed playbooks live in `references/` and are read only when a task needs
them (progressive disclosure):

| File | Contents |
| --- | --- |
| `SKILL.md` | Router, prerequisites, core commands, safety boundaries |
| `references/cli.md` | Install/binary check, token resolution, global options, command table, error codes |
| `references/viewer.md` | Open HTML/Markdown/PDF/office/images; staging; legacy HTML fallback |
| `references/sessions.md` | List sessions, read a screen, send text/keys, approval safety |
| `references/tabs.md` | List/create/close/rename/split/activate tabs; argv/env; port isolation |
| `references/workspace.md` | List/read/write workspace files, path jail, git status/diff |
| `references/dispatch.md` | Parallel task dispatch to worktrees + tabs, approval loop |
| `references/supervisor.md` | Long-running agent supervision, CI/PR, cron fallback, Dependabot |
| `references/settings.md` | All server settings, notification config, per-device limits, test notifications |

Everything shells out to the `dinotty` CLI. The operational contract is in
`references/`; the repository's `docs/dinotty-cli.md` is the development source
of truth when a checkout is available.

Two scripts remain under `scripts/`, both outside the CLI's control plane:

- `open_in_dinotty.py` — fallback for machines without the CLI.
- `watch_prs.sh` — watches GitHub CI checks, which Dinotty does not expose.

## Requirements

- A running Dinotty instance.
- The `dinotty` binary. The desktop installer bundles it next to the app
  (macOS `Dinotty.app/Contents/MacOS/dinotty`, Windows
  `%LOCALAPPDATA%\Dinotty\dinotty.exe`, Linux deb `/usr/bin/dinotty`). It is
  not always on PATH; `references/cli.md` shows how to resolve the bundled
  path. A release artifact or `cargo install --path cli` also works.
- For `sessions`, `screen`, `input send`, and `wait`: enable
  **Settings → Open API** in Dinotty.

## Install

### From a copied skill directory

Copy the `dinotty/` directory into the Claude Code skills directory; no
repository is needed:

```bash
cp -R /path/to/copied/dinotty "$HOME/.claude/skills/dinotty"
```

Start a new Claude session so the skill is loaded.

### From a source checkout (maintainers)

Use a **stable checkout or clone**, not a `.claude/worktrees/...` path:
worktrees are temporary and removing one would leave broken symlinks.

```bash
REPO=/path/to/dinotty          # stable clone
mkdir -p "$HOME/.claude/skills/dinotty"
rsync -a --delete "$REPO/skills/dinotty/" "$HOME/.claude/skills/dinotty/"
```

A symlink is acceptable when the clone is long-lived:

```bash
ln -sfn "$REPO/skills/dinotty" "$HOME/.claude/skills/dinotty"
```

Do not symlink to a worktree under `.claude/worktrees/`.

### Updating an older install

The skill used to be split into `dinotty-cli`, `dinotty-viewer`,
`dinotty-sessions`, `dinotty-tabs`, `dinotty-workspace`,
`dinotty-dispatch-tabs`, `dinotty-agent-supervisor`, and
`dinotty-html-viewer`. Remove those directories so only `dinotty/` remains:

```bash
for name in dinotty-cli dinotty-viewer dinotty-sessions dinotty-tabs \
            dinotty-workspace dinotty-dispatch-tabs dinotty-agent-supervisor \
            dinotty-html-viewer; do
  rm -rf "$HOME/.claude/skills/$name"
done
```

## Editing

1. Edit the skill here in the repository. Keep `SKILL.md` short; put detailed
   playbooks in `references/`.
2. Keep the skill self-contained: do not make `references/` depend on repository
   paths or on the maintainer's machine.
3. Update `docs/dinotty-cli.md` if the skill depends on a new CLI command.
4. Run `cargo test -p dinotty-cli` and `cargo clippy -p dinotty-cli --all-targets`.
5. Re-copy to `~/.claude/skills/` and start a new Claude session to pick up the
   change (skills are loaded at session start).