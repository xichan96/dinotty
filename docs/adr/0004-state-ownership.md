# 0004 - State ownership across the server, Pinia, and composables

- **Status:** Proposed
- **Date:** 2026-12-10
- **Deciders:** Dinotty maintainers
- **Related:** E4 in [`docs/zh/internals/architecture-optimization-roadmap.md`](../zh/internals/architecture-optimization-roadmap.md); the existing frontend rule in [`docs/zh/getting-started/contributing.md`](../zh/getting-started/contributing.md); ADR 0001 (two HTTP composition roots), ADR 0002 (generated wire types); [`docs/en/internals/persistence-inventory.md`](../en/internals/persistence-inventory.md); [`docs/zh/internals/detached-terminal-window.md`](../zh/internals/detached-terminal-window.md); [`docs/en/internals/session-registry.md`](../en/internals/session-registry.md)

## Context

Dinotty keeps state in three places, and nothing written down says which one
owns a new piece of state:

- **Server truth** in Rust (`src/session/`, `src/settings/`, `src/workspace*/`,
  `src/plugin/`, `src/token.rs`), persisted as the files listed in the
  persistence inventory.
- **Pinia stores** in `frontend/src/stores/`.
- **Composables** in `frontend/src/composables/`, which also hold reactive
  state and resources for components.

The localized contributor guide already states "Pinia for cross-component
persistent state, composable for component-scoped behavior, server data
through the API layer" (roadmap item E4). That rule is necessary but not
sufficient: it does not say who wins when a client also has a server-backed
copy, what a second window may own, or how state is rebuilt after a
disconnect. Recent work made the gap concrete:

- The server is already the authority for tabs, layouts, order, the active
  pane, workspaces, settings, tokens, plugins and Mission Control state. Every
  sync client receives a full catalogue on connect. Yet `sessionStore` also
  holds a tab array, `useWorkspaces` holds a module-level workspace array, and
  `useSettings` holds a module-level settings object; without a rule, each
  looks like it could be a second source of truth.
- A detached window is a second view of one tab. It reads the tab over REST,
  mirrors changes through the sync socket in `detached` mode, and must not
  write the main window's `dinotty_tabs` snapshot or move the server-global
  active pane (`frontend/src/composables/layout/useDetachedTab.ts`).
- `localStorage` still holds a tab/layout payload (`dinotty_tabs`) that is read
  before `tab_list` arrives. It is useful as a boot cache, but it is not a
  third authority: `applyTabList` reconciles against the server catalogue and
  prunes terminal tabs the server no longer lists
  (`frontend/src/composables/sync/syncTabMessages.ts`).
- Pane MRU is neither server state nor a store: it is a per-window recency
  list attached to a `TerminalTab` (`frontend/src/types/paneMru.ts`) and is
  not written by `useTabPersistence`. The server separately synchronizes
  `active_pane_id`; the two must not be confused.

Baseline at the time of this decision (2026-12-10, measured with `grep`/`find`,
not estimated):

- **9 Pinia stores**: `session`, `ui`, `settings`, `fileViewer`,
  `detachedWindows`, `pluginOverlays`, `pluginFloatWindows`, `pluginMonitor`,
  `statusBarItems`.
- **198 TypeScript files at the root of `frontend/src/composables/`** (165 of
  them named `use*.ts`), plus **23 under `composables/terminal/`** after the
  terminal group was split out.

These counts are a baseline, not a target; the rule below is what should keep
the boundary stable as the numbers grow.

Out of scope: splitting per-client active tab/workspace state away from the
server (the detached-window design lists it as a non-goal), offline editing or
conflict-free merge, replacing Pinia, and migrating every existing
module-level composable singleton in this change.

## Decision

We will give every piece of state exactly one owner tier, and require a new
piece of state to answer three questions before review: **who is the
authority, who persists it, and how is it recovered after a disconnect or
reload.**

### 1. Server truth is the only authority for shared state

The server owns the state that all clients must agree on:

- terminal and SSH sessions, PTY identity and lifecycle (`src/session/`);
- tab layouts, tab order, the active pane and workspace assignment
  (`src/session/layout_registry.rs`, restored from `session.json`);
- workspaces, settings, agent tokens, plugin installations, plugin storage and
  managed processes;
- Mission Control open/selection state broadcast on the sync socket.

Mutations travel through REST (`frontend/src/api/*`) or the sync/terminal
sockets. The server applies the mutation, persists it where the persistence
inventory says, and broadcasts the result. Clients **render** the result; they
do not author it. A client copy is a cache, not a second authority.

On every sync connect and reconnect the server sends the full catalogues
(`SyncHello`, `TabList`, `WorkspaceList`, `McSnapshot` and others in
`src/ws/sync.rs`). The client applies them and prunes terminal tabs the server
no longer lists. The terminal socket has its own recovery transaction:
`Reconnected` → `SnapshotRequest` → `ReplayBegin` → scrollback plus snapshot
chunks → `ReplayEnd` (`src/ws/types.rs`, `src/ws/terminal.rs`). A stalled sync
client is disconnected instead of being given an unbounded backlog, so the
next thing it sees is a fresh snapshot.

### 2. Windows and devices are projections, never peers

Every browser tab, mobile client, desktop main window and detached window is a
separate sync client with its own JavaScript realm.

- No mutable object is shared between windows. Windows communicate through the
  server broadcast, or by copying values across a serialization boundary.
- A detached window is a projection of exactly one server tab. It must not
  write the main window's tab snapshot, create tabs, or move the
  server-global active pane; its layout updates carry `activate: false`
  (`useDetachedTab.ts`, `syncContext.ts`).
- Which tabs are detached, and the native window registry, are desktop-local
  display state (`detachedWindowsStore`, `src-tauri/src/detached_windows.rs`).
  They are never synced and never sent to the server.
- A feature must be correct with N clients connected. If a local change should
  be visible elsewhere, it is a server mutation; if it is a local view choice,
  it stays local and must not be broadcast.

### 3. Pinia owns cross-component, long-lived client state

Use a store when a second component needs to write the state, or when it must
outlive any single component. A store may hold:

- a **projection** of server truth, such as `sessionStore`'s tab array;
- **device-local UI state**, such as `uiStore`'s modal/auth flags,
  `detachedWindowsStore`'s detached set, or the plugin UI registries
  (`pluginOverlays`, `pluginFloatWindows`, `statusBarItems`, `pluginMonitor`).

Rules for stores:

- **One write path.** An action calls the API layer or sends a socket
  message, then applies the server's broadcast. An optimistic update is
  temporary and is reconciled by the later snapshot/broadcast; it does not
  become a second independent truth.
- **No resources with teardown.** WebSocket handles, timers, DOM listeners and
  xterm instances stay in composables. A store has no mount/unmount hook, so
  cleanup there depends on a caller remembering to do it.
- **Persistence is explicit.** Only device-local data goes to `localStorage`,
  namespaced with `scopedKey` (`frontend/src/composables/remote/serverScope.ts`).
  Server-derived data stored locally is a boot cache and must be reconciled
  with the server snapshot on connect.

`settingsStore` is the current facade over the module-level `useSettings`
singleton; it deliberately does not duplicate settings state
(`frontend/src/stores/settingsStore.ts`). It stays the import path for
components while the underlying singleton remains an acknowledged exception
(see Follow-up).

### 4. Composables own behavior and resources for a component's lifetime

Use a composable for state that belongs to a component (or a component tree)
and should die with it:

- xterm instances, input/IME state and terminal ownership (`composables/terminal/`);
- editor buffers, drag state, keyboard handlers, timers, subscriptions;
- request/response orchestration that a component consumes directly.

Rules for composables:

- Release resources on scope disposal (`onScopeDispose`/`onUnmounted`).
- **Do not create a module-level mutable singleton for cross-component data.**
  If the state is shared and long-lived, it is a store (or an explicit service
  with a documented lifecycle), not an implicit global hidden in a composable.
  `useSettings` and `useWorkspaces` are existing exceptions, not a pattern to
  copy.
- Call the server through `frontend/src/api/*`. `frontend/src/api/client.ts`
  is the normal `fetch` boundary; components and composables do not call
  `fetch` directly. The CSV preview's raw file URL is the one documented
  exception (`frontend/src/composables/useCsvEncoding.ts`).

### 5. Where specific kinds of state belong

| State | Owner | Persistence | Recovery after disconnect/reload |
| --- | --- | --- | --- |
| Pane MRU (`TerminalTab.paneMru`, `types/paneMru.ts`) | Client window, per tab | Memory only; not in `useTabPersistence`, not in the server snapshot | Re-initialized from the server layout and `active_pane_id` on `tab_list`; the server's active pane remains authoritative |
| Transient UI (modals, prompts, drag, open panel, hover, toasts) | Component-local ref; `uiStore` only when several components share it | None | Resets naturally; nothing to restore |
| Server data cache (tabs, workspaces, settings, plugins, tokens) | Server; client projection (`sessionStore`, `useWorkspaces`, `useSettings`) | Server files per the persistence inventory; client may keep a boot cache in `localStorage` | Full catalogue on sync connect, terminal replay for pane contents; stale tabs are pruned |
| Device preferences (theme selection, keyboard layout, outline width, notification presentation, active server) | Client | `localStorage`, scoped by server where the value is server-specific | Read at boot; never pushed as server truth |
| Detached-window set and native window registry | Desktop client | Rust window registry; not the server | Rebuilt by the desktop process; not synced to other devices (current non-goal) |

The pane MRU row is the useful test case: `active_pane_id` is synchronized and
authoritative, while MRU is client-local history used to choose a successor
when a pane closes. The MRU is allowed to be provisional, but it must be
rebuilt from server ids rather than used to override them.

### 6. Anti-patterns and review questions

Reject a change that:

- copies server data into a Pinia store and then writes both copies
  independently (bidirectional writes with no reconciliation);
- creates a cross-component singleton with module-level `ref`/`Map` state
  inside a composable, with no dispose path;
- shares a mutable object directly between windows or clients;
- treats `localStorage` as authoritative and never reconciles it with the
  server snapshot;
- stores a socket, timer or DOM listener in Pinia and relies on an ad-hoc
  caller to clean it up;
- puts a per-client view choice (focus, scroll, hover, which tab a window
  shows) on the server when no other client should see it.

Reviewers should ask:

1. **Who is authoritative?** Server, store, or component? Is there a second
   writer?
2. **Who persists it, and in what format/version?** If it is a new file or a
   new `localStorage` key, is the persistence inventory updated and is the key
   scoped?
3. **How does it recover after a disconnect, reload, or window close?** Does it
   come back from a server snapshot, from `localStorage`, or is losing it
   acceptable?
4. **Which clients see it?** All devices, the desktop only, or this window
   only?
5. **What is the cleanup path?** Which lifecycle hook releases the resource?
6. **Is the server broadcast applied as the source of truth, or is the client
   fighting it with an optimistic copy?**

## Consequences

### Positive

- "Where does this state live?" has a written answer, and PR review can ask
  the three ownership questions instead of rediscovering the model.
- Reconnect behavior becomes reviewable: server truth has a snapshot path;
  local state must accept being reset.
- New multi-window or multi-device features have a default: mutate on the
  server and render the broadcast, or keep it explicitly local.
- The Pinia/composable split already stated in the contributor guide is
  extended with the missing server/multi-client dimension.

### Negative

- Every shared mutation costs a round trip. Local latency must come from
  optimistic UI that is later reconciled, not from a locally authoritative
  copy.
- The code base still contains exceptions (`useSettings`, `useWorkspaces`
  module-level state, `sessionStore` as a projection), so the rule is not
  uniformly enforced by tooling yet.
- There is no offline editing or merge. A client that cannot reach the server
  can display its cache but cannot author shared state.
- Reviewers must recognize the difference between a projection and a second
  authority; documenting it does not by itself prevent a subtle double write.

### Follow-up

- Link this ADR from the localized contributor guides' state-boundary section
  (`docs/zh/getting-started/contributing.md` and the English counterpart) so
  the short rule and the full decision point at each other.
- Audit module-level mutable state in `frontend/src/composables/` and classify
  each as (a) migrate to a store, (b) encapsulate in an explicit service with
  a disposal path, or (c) document as a deliberate app-wide singleton.
- Extend the persistence inventory (or add a companion client-persistence
  table) when a new `localStorage` key is introduced.
- Consider a PR-template checkbox for the three ownership questions, and a
  lint rule or review checklist that flags module-level `ref`/`reactive` in a
  composable.

## Alternatives

- **Put all client state in Pinia.** Rejected: sockets, timers, DOM listeners
  and xterm instances have a lifecycle and must not be owned by a store with
  no teardown hook. It would also turn every transient UI flag into a global.
- **Keep all UI state on the server.** Rejected: focus, hover, open dialogs and
  which tab a window displays are per-client; synchronizing them makes every
  click chatty and lets one window steal another's view.
- **Client-authoritative replicas with merge/CRDT.** Rejected for now: Dinotty
  has no offline-editing requirement, and snapshot-plus-broadcast already
  gives a simple, testable recovery story. Revisit only if offline mutation
  becomes a product requirement.
- **Do nothing.** Rejected: the three layers already coexist, and without a
  rule the next feature can add a second authority or a socket in a store
  without anyone noticing until reconnect or multi-window behavior breaks.

## References

- `docs/zh/internals/architecture-optimization-roadmap.md` — E4 (and E2 for the
  API-layer boundary)
- `docs/zh/internals/detached-terminal-window.md` — global layer vs local
  display layer
- `docs/en/internals/persistence-inventory.md` — every server file, writer and
  corruption behavior
- `docs/en/internals/session-registry.md` — server-side membership and lock
  order
- `src/ws/sync.rs`, `src/ws/terminal.rs`, `src/ws/types.rs` — snapshot,
  reconnect and replay
- `frontend/src/stores/`, `frontend/src/composables/sync/useSyncWebSocket.ts`,
  `frontend/src/composables/sync/syncTabMessages.ts`,
  `frontend/src/composables/layout/useDetachedTab.ts`,
  `frontend/src/composables/layout/useTabPersistence.ts`,
  `frontend/src/composables/layout/tabsStorage.ts`, `frontend/src/types/paneMru.ts`
- `frontend/src/api/` — the API layer and its single `fetch` boundary