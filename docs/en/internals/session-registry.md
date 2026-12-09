# Session Registry: Private Map Design

Status: agreed design, implemented in two batches. Wire format and behaviour do not change.

## Current state

`SessionManager.sessions` is a public `DashMap<String, Arc<Session>>` with about 119 direct uses (mostly `src/`, a few in `src-tauri/`, `cli/` and `tests/`):

- reads: `get` / `contains_key` / `iter` / `len` / `is_empty` (~60 sites);
- writes: `insert` (publishing and tests), `entry` (publishing a spawn reservation), `remove` (close).

The problem is not thread safety — DashMap is fine — but that the invariants cannot be enforced: any holder of `&SessionManager` can insert or remove and bypass `lifecycle`, `session_reservations`, `unowned_since` and layout cleanup. C3 made "never hold a per-session lock with lifecycle" executable; membership had only a convention.

## Invariants

1. Membership changes only through reservation/publish/removal: `reserve_session` → `SessionReservation::publish` → `insert_session`; removal only through `remove_session_locked` with an expected `Arc` identity.
2. `lifecycle` serializes composite mutations: membership, tab layouts, `active_pane_id`, reservations and `unowned_since`. No I/O or broadcast while held.
3. Reads do not take lifecycle: probe `get` is lock-free. Paths that need "the member I read is still current" use the existing `session_for_attach` / `is_current_session`, which re-check under lifecycle.
4. No DashMap guard across an await: `get` returns a cloned `Arc`, not a guard.
5. Removal is identity-checked, so a close from an old generation cannot delete a newer session.

## Target structure

```rust
pub struct SessionRegistry {
    sessions: DashMap<String, Arc<Session>>, // private
}

impl SessionRegistry {
    pub fn get(&self, pane_id: &str) -> Option<SessionRef>; // Arc wrapper, Deref to Session
    pub fn contains(&self, pane_id: &str) -> bool;
    pub fn len(&self) -> usize;
    pub fn is_empty(&self) -> bool;
    pub fn ids(&self) -> Vec<String>;            // snapshot, replaces key scans over iter
    pub fn snapshot(&self) -> Vec<Arc<Session>>; // snapshot, replaces value scans over iter

    pub(crate) fn insert_vacant(&self, pane_id: String, session: Arc<Session>) -> bool;
    pub(crate) fn remove_if(&self, pane_id: &str, expected: Option<&Arc<Session>>) -> Option<Arc<Session>>;
}
```

- Mutators are `pub(crate)` and `debug_assert!(lifecycle_is_held())`; other crates cannot insert or remove.
- `SessionManager` exposes read methods: `session`, `session_exists`, `session_count`, `session_ids`, `sessions_snapshot`. The doc comment distinguishes the lock-free probe from `session_for_attach`, which revalidates under lifecycle.
- No `Deref<Target = DashMap<..>>` and no exposed map field.

### Lock order

```
lifecycle → SessionRegistry shard → session_reservations / unowned_since → per-session locks
```

- Nothing that holds a registry guard may take lifecycle (`get` returns a clone, so no guard survives).
- Per-session locks never coexist with lifecycle (C3 assertion).
- `ids()`/`snapshot()` hold a shard only for their own call; callers can do I/O or broadcast afterwards.

## Migration order

### Batch 1: type + core readers

- Add `session/registry.rs`; change `SessionManager.sessions` to `SessionRegistry` (field stays `pub` for now, but its type has no mutators).
- Adapt the manager: `entry` → `insert_vacant`, `remove` → `remove_if`, keep `get().map(|r| Arc::clone(r.value()))` working via `SessionRef::value()`.
- Migrate core consumers: `restore`, `snapshot`, `file_watcher`, `notification`, `ws/sync`, and every `iter()` key scan to `ids()` (`src-tauri/shutdown.rs`, `mcp/tools.rs`, `ws/openapi.rs`, `agent.rs`).
- Test call sites use `#[doc(hidden)] insert_for_test` (no lifecycle assertion; test builds only).
- Characterization tests: publish idempotence, identity-checked removal, `ids()` snapshot under concurrent insert, reservation blocking a duplicate publish. Existing manager/session tests stay green.

### Batch 2: remaining readers + closure

- Replace `manager.sessions.get(...)` with `manager.session(...)` and `iter` with `session_ids()` in `openapi`, `agent`, `mcp`, `tabs`, `workspace`, `src-tauri`, `cli` and tests.
- Make the field private, drop the map-shaped compatibility (`get` returns `Option<Arc<Session>>`), remove `insert_for_test` in favour of a test-only constructor/manager helper.
- Acceptance: `rg '\.sessions\b' src src-tauri cli` only hits `SessionManager` internals, auth's `SessionStore` (a different type), and in-file test helpers; wire and behaviour unchanged.

## Non-goals

- Splitting `sessions` away from `active_pane_id`/reservations/layouts (the aggregate root stays in `SessionManager`).
- Changing the DashMap choice or concurrency model; changing close/reap semantics.
- A `Deref` wrapper (it would not prevent insert/remove and buys nothing).

## Risks

- Batch 1's `iter` migration can miss `.next()` semantics ("any session"); replace each with `ids().into_iter().next()` and keep the existing no-ordering guarantee.
- Many tests build `SessionManager` directly; `insert_for_test` is temporary and replaced during batch 2.
- The read API rename makes a wide diff, but every step compiles and no external JSON/WS shape changes between the batches.