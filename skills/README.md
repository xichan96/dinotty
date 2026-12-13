# Dinotty agent skill

A reusable **Agent Skills** package (`SKILL.md` plus references) for driving a
running Dinotty instance. The skill is **self-contained**: everything
needed to use it is in this directory. It does not require the Dinotty source
tree; only developing the CLI does.

It is not tied to one agent. The package uses the portable core of the format —
a folder with `SKILL.md`, on-demand references, and scripts — so Claude Code,
Codex, Gemini CLI, Copilot, Cursor, OpenCode, and other tools that read
`SKILL.md` can use the same files. Host-specific capabilities (scheduled tasks,
subagents, todo tools) are optional; the references give shell fallbacks.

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
| `references/supervisor.md` | Long-running agent supervision, CI/PR, scheduled fallback, Dependabot |
| `references/settings.md` | All server settings, notification config, per-device limits, test notifications |

Everything shells out to the `dinotty` CLI. The operational contract is in
`references/`; the repository's `docs/dinotty-cli.md` is the development source
of truth when a checkout is available.

Two scripts remain under `scripts/`, both outside the CLI's control plane:

- `open_in_dinotty.py` — fallback for machines without the CLI.
- `watch_prs.sh` — watches GitHub CI checks, which Dinotty does not expose.

## Requirements

- A running Dinotty instance.
- The `dinotty` binary. The desktop app can put it on PATH (macOS offers a
  `/usr/local/bin/dinotty` symlink when the app is in `/Applications` or
  `~/Applications`; the Windows installer adds the install directory; the deb
  installs `/usr/bin/dinotty`). AppImage users can install it from Settings.
  Older installs may still need the bundled path; `references/cli.md`
  shows how to resolve it. A release artifact or `cargo install --path cli`
  also works.
- For `sessions`, `screen`, `input send`, and `wait`: enable
  **Settings → Open API** in Dinotty.

## Install

### From the `dinotty` CLI (recommended)

The CLI embeds this package, so it can install the same files offline:

```bash
dinotty skill status
dinotty skill install --agent agents --agent claude
```

`agents` is the interoperable `~/.agents/skills/dinotty` target; the other agent
ids are listed by `dinotty skill --help`. Use `--dir <absolute-path>` for a
project-scoped or non-standard directory, and `--force` only when you intend to
overwrite locally modified files. **Settings → Advanced → Agent skill** in the
desktop app runs the same command and lists only detected agents.

### Manual copy

The interoperable location is the `.agents/skills/` alias, which several
current agents read directly (Codex, Gemini CLI, Zed, Antigravity, and others):

```bash
mkdir -p "$HOME/.agents/skills"
cp -R /path/to/copied/dinotty "$HOME/.agents/skills/dinotty"
```

Project-scoped skills can go in `<repo>/.agents/skills/dinotty` (or one of the
agent-specific project directories below), so they travel with the repository.

Agent-specific user directories also work:

| Agent | User directory | Project directory |
| --- | --- | --- |
| Claude Code | `~/.claude/skills/` | `.claude/skills/` |
| Codex | `~/.agents/skills/` (older builds: `~/.codex/skills/`) | `.agents/skills/` |
| Gemini CLI | `~/.gemini/skills/` or `~/.agents/skills/` | `.gemini/skills/` or `.agents/skills/` |
| GitHub Copilot | `~/.copilot/skills/` | `.github/skills/` |
| Cursor | `~/.cursor/skills/` | `.cursor/skills/` |
| OpenCode | `~/.config/opencode/skills/` | `.opencode/skills/` |
| Windsurf | `~/.codeium/windsurf/skills/` | `.windsurf/skills/` |
| Cline | `~/.cline/skills/` | `.cline/skills/` |
| Kiro | `~/.kiro/skills/` | `.kiro/skills/` |

Some of these paths are version-dependent; if your agent looks elsewhere, use
its current documentation. Installing once under `~/.agents/skills/dinotty`
and copying or linking it into an agent-specific directory is enough for the
rest.

Start a new agent session after installing; skills are loaded at startup.

### From a source checkout (maintainers)

Use a **stable checkout or clone**, not a temporary worktree; removing the
worktree would leave broken links.

```bash
REPO=/path/to/dinotty          # stable clone
mkdir -p "$HOME/.agents/skills/dinotty"
rsync -a --delete "$REPO/skills/dinotty/" "$HOME/.agents/skills/dinotty/"
```

A symlink is acceptable when the clone is long-lived:

```bash
mkdir -p "$HOME/.agents/skills"
ln -sfn "$REPO/skills/dinotty" "$HOME/.agents/skills/dinotty"
```

If your agent only reads its own directory, copy or link the same folder there
(for example `~/.claude/skills/dinotty`).

`dinotty skill install` refuses to write through a symlinked skill directory
(that would edit the checkout). Maintainers who use the symlink flow update the
skill with `git pull`; everyone else should use a managed copy.

### Updating an older install

The skill used to be split into `dinotty-cli`, `dinotty-viewer`,
`dinotty-sessions`, `dinotty-tabs`, `dinotty-workspace`,
`dinotty-dispatch-tabs`, `dinotty-agent-supervisor`, and
`dinotty-html-viewer`. Remove those directories so only `dinotty/` remains, in
each skill directory you use:

```bash
for name in dinotty-cli dinotty-viewer dinotty-sessions dinotty-tabs \
            dinotty-workspace dinotty-dispatch-tabs dinotty-agent-supervisor \
            dinotty-html-viewer; do
  rm -rf "$HOME/.agents/skills/$name" "$HOME/.claude/skills/$name"
done
```

## Editing

1. Edit the skill here in the repository. Keep `SKILL.md` short; put detailed
   playbooks in `references/`.
2. Keep the skill self-contained: do not make `references/` depend on repository
   paths or on the maintainer's machine.
3. Prefer portable instructions. When a workflow needs a host feature (todo
   list, scheduled task, subagent), describe the capability and give a shell
   fallback instead of assuming one agent's tool names.
4. Update `docs/dinotty-cli.md` if the skill depends on a new CLI command.
5. Run `cargo test -p dinotty-cli` and `cargo clippy -p dinotty-cli --all-targets`.
6. Re-copy to the skill directory your agent reads and start a new session to
   pick up the change (skills are loaded at session start).