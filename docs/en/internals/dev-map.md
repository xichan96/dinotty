# Developer Map and Module Owners

This page is the long-term architecture guide for contributors and coding
agents. It lists where the main responsibilities live, who owns each core
module, and who should give the second review. Keep it free of machine-specific
paths and transient line numbers; update the owner table in the same PR when a
core module moves or changes hands.

The bus-factor work is roadmap item I5. The companion rule — every core-module
PR needs a non-author review — is in the root
[CONTRIBUTING.md](https://github.com/xichan96/dinotty/blob/dev/CONTRIBUTING.md).

## Runtime shape

Dinotty is a terminal and workspace app:

- **Server** (`src/`, crate `dinotty-server`): axum HTTP/WS, PTY and SSH
  sessions, terminal and sync sockets, plugins, settings, workspace files, auth
  and tokens.
- **Desktop shell** (`src-tauri/`): Tauri commands, the embedded server
  composition root, windows, tray, autostart, and platform-specific code.
- **CLI** (`cli/`): the `dinotty` command-line client.
- **Frontend** (`frontend/src/`): Vue 3 + TypeScript + Pinia. A tab holds a
  recursive split layout of leaves; each leaf is a pane of kind
  `terminal | plugin | files | web`.

Both HTTP hosts mount the same domain route builders from `src/`. The desktop
host adds only its own routes (static assets, native handlers) and explicit
overrides; `tests/router_parity.rs` and `tests/openapi_parity.rs` keep the two
hosts and `docs/openapi.yaml` in agreement.

## Repository layout

| Path | Responsibility |
| --- | --- |
| `src/` | Server library and binary: routes, sessions, WebSockets, plugins, settings, workspace, auth, tokens, persistence |
| `src-tauri/` | Desktop shell: Tauri commands, embedded server composition root, windows/tray/autostart |
| `cli/` | CLI client |
| `frontend/src/` | Vue UI, composables, stores, generated wire types |
| `tests/` | Integration and contract tests (router/OpenAPI parity, token scope, SSH smoke, terminal socket) |
| `docs/` | Chinese (`docs/zh/`) and English (`docs/en/`) documentation; ADRs in `docs/adr/` |
| `scripts/` | Type generation, generated-artifact checks, test layers, coverage |

## Core modules and owners

Owners are responsible for direction and final review. The second reader is the
person expected to review (and eventually be able to change) that module
independently. `TBD` means no second reader has been assigned yet — do not
invent names; fill the cell when a contributor actually takes the role.

| Module | Main paths | Responsibility | Owner | Second reader |
| --- | --- | --- | --- | --- |
| Session lifecycle | `src/session/` | `SessionManager` composition, `SessionRegistry`, `LayoutRegistry`, `SyncFanout`, snapshots, restore, lock order | @xichan96 | TBD |
| WebSockets | `src/ws/` | Terminal socket, sync socket, message types and dispatch, Mission Control fan-out | @xichan96 | TBD |
| Plugins | `src/plugin/` | Install/update, exec, storage, managed processes, plugin workspace API | @xichan96 | TBD |
| Settings | `src/settings/` | Settings IO and migrations, themes, locales, remote servers | @xichan96 | TBD |
| Workspace | `src/workspace/`, `src/workspace_mgmt/` | File browser/editor API, upload, git, remote mirror, workspace registry | @xichan96 | TBD |
| Auth and tokens | `src/auth/`, `src/token.rs` | Login and session auth, token capabilities and path scope, middleware | @xichan96 | TBD |
| Desktop / Tauri | `src-tauri/src/` | Tauri commands, embedded server router, autostart, windows, tray, platform code | @xichan96 | TBD |
| Frontend terminal | `frontend/src/composables/terminal/`, `frontend/src/components/terminal/` | xterm assembly, input/IME, grid ownership, write pump, touch selection | @xichan96 | TBD |
| Frontend app shell | `frontend/src/composables/`, `frontend/src/App.vue`, `frontend/src/stores/` | Tab/pane orchestration, previews, settings and plugin UI wiring | @xichan96 | TBD |

[`.github/CODEOWNERS`](https://github.com/xichan96/dinotty/blob/dev/.github/CODEOWNERS)
mirrors these paths. When a module gains a second reader, update both this table
and `CODEOWNERS` in the same PR.

## Where a change usually goes

| Change | Start here | Also update |
| --- | --- | --- |
| New HTTP route | Domain router under `src/<domain>/router.rs` | Both composition roots merge it automatically; add `tests/router_parity.rs` and `docs/openapi.yaml` coverage |
| New WS message | `src/ws/types.rs` and the socket handler | Run `scripts/gen-types.sh`; update `frontend/src/types/generated/` and consumers |
| New setting | Rust settings types plus a migration/version bump | `frontend/src/composables/settings/useSettings.ts`; regenerate types if exported |
| New pane kind | `src/session/pane_layout.rs` | `frontend/src/types/pane.ts`, `components/split/PaneContent.vue`, `useSplitPane` |
| Desktop-only command | `src-tauri/src/commands/` | Keep host-local route/handler lists explicit so parity tests stay exact |
| Session or lock behavior | `src/session/` and [session registry design](./session-registry.md) | Add or extend concurrency and lock-order tests before changing behavior |

## Conventions and traps

- **Tests**: `cargo test --workspace --all-targets` and
  `pnpm --dir frontend test`. Use pnpm, not npx. CI uses Node.js 20; a newer
  local Node may show environment-specific vitest failures.
- **Test placement**: integration tests live in `tests/`; unit tests live next
  to the code they test as `*_tests.rs` (or `tests.rs` for a module), not as
  large inline `#[cfg(test)] mod tests` blocks.
- **Generated types**: commit the output of `scripts/gen-types.sh`. CI fails on
  any regeneration diff, including a new uncommitted file.
- **Contracts**: a route or message change is not complete until the parity
  test, generated types, and `docs/openapi.yaml` agree.
- **Lint**: no new whole-file `#![allow(...)]`; use item-level `#[expect]` with
  a reason. Platform-specific code is verified by CI, not only by a local
  macOS build.
- **Isolated instances**: never touch a running Dinotty instance (including
  port 8999). Use a `589xx` port with `DINOTTY_CONFIG_SUFFIX`; see
  [CONTRIBUTING.md](https://github.com/xichan96/dinotty/blob/dev/CONTRIBUTING.md).
- **Docs**: keep `docs/zh/` and `docs/en/` page sets in sync; run
  `node docs/scripts/check-bilingual-docs.mjs` and `pnpm docs:build`.
- **State ownership**: before adding state, decide whether the server, a Pinia
  store, or a composable owns it, and how it recovers after a reconnect; see
  [ADR 0004](../../adr/0004-state-ownership.md).
- **Commits**: Conventional Commits, English, no assistant attribution.

## Related docs

- [Session registry design](./session-registry.md)
- [Event bus](./event-bus.md)
- [Token permission system](./token-system.md)
- [Testing, coverage, and flaky tests](./testing.md)
- [Persistence inventory](./persistence-inventory.md)
- [Architecture optimization roadmap](../../zh/internals/architecture-optimization-roadmap.md)