# Contributing to Dinotty

Thanks for taking the time to contribute. This file is the entry point for
GitHub: it covers the branch model, commit rules, required checks, and the PR
flow. For language-specific notes and platform details, see the full guides:

- [English contributor guide](docs/en/getting-started/contributing.md)
- [中文贡献指南](docs/zh/getting-started/contributing.md)

## Branch model

Dinotty uses a two-branch model:

| Branch | Purpose |
|--------|---------|
| `main` | Always stable and releasable. Never open a feature PR against it. |
| `dev` | Integration branch. **All pull requests target `dev`.** |

Start every change from an up-to-date `dev`:

```bash
git checkout dev
git pull origin dev
git checkout -b feat/your-feature
```

Branch prefixes: `feat/`, `fix/`, `docs/`, `refactor/`, `chore/`, `test/`.
Promotion from `dev` to `main`, version bumps, and tags are maintainer tasks;
see the [releasing guide](docs/en/getting-started/releasing.md).

## Commit messages

Use [Conventional Commits](https://www.conventionalcommits.org/):

```
<type>(optional scope): <short summary>

[optional body]

[optional footer]
```

Common types: `feat` / `fix` / `docs` / `refactor` / `chore` / `style` / `test`.
Keep the summary imperative and under ~72 characters, and keep each commit to
one logical change.

**Do not add assistant attribution to commits.** Contributions made with AI
assistance are welcome, but commit messages must not contain `Co-Authored-By`
trailers naming an assistant, or "Generated with Claude"/similar attribution.
Commit as the human contributor responsible for the change.

## Required checks

Run the relevant checks before opening a PR. CI uses Node.js 20 and stable Rust.

### Frontend

Use **pnpm**, not `npx`:

```bash
cd frontend
pnpm install --frozen-lockfile
pnpm lint
pnpm exec vue-tsc --noEmit
pnpm test
```

If you run on a newer local Node.js than CI's Node 20, a few vitest files may
fail for environment reasons. Report them in the PR instead of skipping or
deleting tests.

### Rust

```bash
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets
```

`tests/ssh_smoke.rs` runs SSH sessions against a real `sshd`. It needs an
`sshd` binary (`openssh-server` on Debian and Ubuntu) and skips itself, with a
note, where there is none.

If your change adds or updates a dependency, also run the advisory check that CI runs:

```bash
cargo deny check advisories
```

It fails for any crate in `Cargo.lock` that has a RustSec advisory. Fix the dependency when a compatible version exists (`cargo update -p <crate>`). An advisory with no fix inside the current version requirements goes into the `ignore` list in `deny.toml`, with the upgrade that removes it.

### Wire types

The messages that cross the terminal and sync sockets are typed once, in Rust,
and generated into `frontend/src/types/generated/` with ts-rs. After changing a
type that carries a `typegen` attribute, regenerate and commit the result:

```bash
scripts/gen-types.sh
```

CI regenerates and fails on any difference, including a new file that was
never committed. A new type also needs a line in the hand-written barrel,
`frontend/src/types/generated/index.ts`; a test keeps the two lists equal.
`frontend/src/types/protocol.ts` derives its exports from the generated
unions, so a contract change surfaces there as a type error.

Two ts-rs defaults are wrong for this code base. `#[serde(default)]` does not
make a field optional in the output; write `#[ts(optional = nullable)]` for a
field clients may omit. `u64` becomes `bigint`; a field that is a JSON number
on the wire needs `#[ts(type = "number")]`.

### State ownership

Before adding state, decide who owns it and write that down in the PR. The
short rule:

- **Server data goes through the API layer.** `frontend/src/api/` is the
  normal `fetch` boundary; components and composables do not call `fetch`
  directly except the documented CSV-preview raw URL. A client-side copy is a
  projection or cache, never a second authority.
- **Cross-component, long-lived client state uses a Pinia store.** A store has
  one write path and no resources with a teardown hook (sockets, timers, DOM
  listeners).
- **Behavior and resources scoped to a component stay in a composable.** Do
  not create an implicit module-level singleton for shared state.

Every new piece of state must answer: who is authoritative, who persists it,
and how it recovers after a disconnect or reload. See
[ADR 0004](docs/adr/0004-state-ownership.md).

### Docs

If you change documentation, make sure the site still builds:

```bash
pnpm install --frozen-lockfile
pnpm docs:build
```

Keep `docs/zh/` and `docs/en/` paired pages in sync. Architecture decisions go
through an [ADR](docs/adr/README.md).

## Isolated local instances (worktrees and ports)

Never start, stop, restart, or send requests to a Dinotty instance you did not
start. In particular, do **not** touch the maintainer/user instance on port
**8999**.

- Use a dedicated port in the **589xx** range for manual testing.
- Isolate settings, tokens, and session state with `DINOTTY_CONFIG_SUFFIX`.
- Give every parallel task its own port and config suffix; do not reuse another
  contributor's or agent's instance.
- Clean up the tab/process you created when you are done.

```bash
DINOTTY_CONFIG_SUFFIX=-my-test DINOTTY_TOKEN=<random> \
  ./target/debug/dinotty-server --port 58901
```

When working in parallel, use `git worktree` instead of checking out multiple
branches in one directory.

## Pull request flow

1. Branch from `dev` and keep the change focused; avoid unrelated refactors.
2. Open the PR against `dev` and fill in the PR template checklist.
3. Ensure CI passes: frontend build/type-check, Rust `fmt`/`clippy`/`test`.
4. Address review from the owners listed in [`.github/CODEOWNERS`](.github/CODEOWNERS).
5. Use a Conventional Commit-style PR title; the maintainer squash-merges.

If a change touches request/response shapes, update the Rust and TypeScript
sides together, including contract tests. Do not introduce file-wide
`#![allow(...)]` attributes without explaining why in the PR.

## Second-reader review

Dinotty is reducing its bus factor. A PR that changes a **core module** must be
approved by at least one reviewer who is not the author; self-approval does not
count. Reviewers should check the parts that are easiest to miss: cross-end
contracts, lock order and concurrency, platform-specific code, migration paths,
and whether tests cover the new behavior.

Core modules:

| Module | Paths |
| --- | --- |
| Session lifecycle, layout, snapshots | `src/session/` |
| Terminal and sync WebSockets | `src/ws/` |
| Plugins | `src/plugin/` |
| Settings, themes, locales | `src/settings/` |
| Workspace and workspace management | `src/workspace/`, `src/workspace_mgmt/` |
| Auth and tokens | `src/auth/`, `src/token.rs` |
| Desktop shell and Tauri commands | `src-tauri/src/` |
| Terminal frontend | `frontend/src/composables/terminal/`, `frontend/src/components/terminal/` |
| Frontend app shell and composables | `frontend/src/composables/`, `frontend/src/App.vue`, `frontend/src/stores/` |

The module owner and the suggested second reader for each module are listed in
[`docs/en/internals/dev-map.md`](docs/en/internals/dev-map.md) (owner table in
Chinese: [`docs/zh/internals/dev-map.md`](docs/zh/internals/dev-map.md)) and
mirrored in [`.github/CODEOWNERS`](.github/CODEOWNERS).

If no second reviewer is available yet, say so in the PR, keep the change
visible for a follow-up review, and update the owner table rather than
silently treating self-review as a second read. When a contributor
independently changes and reviews a core module, add them as that module's
second reader in the same PR. This is tracked as roadmap item I5.

## Questions

Bug reports and feature requests are welcome via
[GitHub Issues](https://github.com/xichan96/dinotty/issues), in Chinese or
English.
