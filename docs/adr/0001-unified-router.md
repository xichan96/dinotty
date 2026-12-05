# 0001 - Unify the server and desktop HTTP route tables

- **Status:** Accepted
- **Date:** 2026-12-04
- **Deciders:** Dinotty maintainers
- **Related:** B1/B3 in [`docs/zh/internals/architecture-optimization-roadmap.md`](../zh/internals/architecture-optimization-roadmap.md); `tests/router_parity.rs`; A1 (AppState consolidation, explicitly out of scope)

## Context

Dinotty ships two HTTP composition roots:

- `src/main.rs` builds the standalone server's `Router` (`src/main.rs:475` before this change).
- `src-tauri/src/embedded_server/router.rs:45` builds the Tauri desktop app's embedded server.

Until this decision each file carried a hand-maintained, flat table. On
2026-12-04 both tables mounted **143 paths with an identical path set**, but the
handler *wiring* differed: the server authenticates with
`auth::handlers::login`, the desktop with its own `check_auth`, and the
settings/auth/static groups each resolve to host-local implementations. The
desktop file still said "Keep in sync with `src/main.rs`", and
`tests/router_parity.rs` only pinned a small hand-picked subset, so nothing
failed when the next route was added to one side only. The comment claiming
128 vs 121 routes had already gone stale.

Two constraints shape the decision:

1. **The states are different.** `src/app_state.rs` and
   `src-tauri/src/embedded_server/state.rs` define distinct `AppState`
   structs. Merging them is A1; this decision must work with both as-is.
2. **Shared handlers already live in the library.** Most handlers are
   `dinotty_server` modules (`tabs`, `workspace`, `settings`, ...), so the
   duplication is in route assembly, not in business logic.

Out of scope: changing any route path, HTTP method, handler behavior, body
limit, middleware order, or authentication semantics. This is a structural
refactor with zero behavior change.

## Decision

We will make `dinotty_server` own the route table for domains whose handler
wiring is identical on both hosts, and keep only host-specific routes in the
two composition roots.

### 1. Per-domain, state-generic builders

Each migrated domain exposes a function in its module, e.g.
`src/tabs/router.rs:32`:

```rust
pub fn router<S>() -> Router<S>
where
    S: Clone + Send + Sync + 'static,
    Arc<SessionManager>: FromRef<S>,
    SettingsState: FromRef<S>,
    Arc<ShellProbeService>: FromRef<S>,
    WorkspacesState: FromRef<S>,
    (Arc<SessionManager>, SettingsState): FromRef<S>,
    (WorkspacesState, Arc<SessionManager>): FromRef<S>,
```

The builder contains the path, method router, handler, and any route-scoped
`DefaultBodyLimit`. Hosts merge it with `.merge(tabs::router())`
(`src/main.rs:490`, `src-tauri/src/embedded_server/router.rs:52`). Axum infers
`S` from the surrounding composition root, so neither host names its state.

The `FromRef` bounds are the adapter layer between the two `AppState` types:
each host already implements them, and the compiler enforces that every host
which mounts the builder can satisfy every extractor its handlers use. Tuple
extractors such as `(Arc<SessionManager>, SettingsState)` need their own
bounds because axum has no blanket tuple `FromRef`.

### 2. What stays in the composition root

- Cross-cutting middleware (auth, CORS, compression) remains in each root and
  is applied as an outer layer. Builders never install host middleware.
- Host-specific routes remain hand-mounted: authentication/login, token
  management, `/api/info`, embeds and static assets, and the preview/proxy
  relay plumbing that currently carries "keep in sync" comments.
- A domain whose handlers differ on every route (today: auth/token) is not a
  migration candidate until the handlers themselves are unified.

### 3. Override mechanism: group granularity, no handler callbacks

A host that needs different wiring for a route **does not merge the group that
contains it**; it mounts that group's other routes itself or waits for the
group to be split. We deliberately do not parameterize builders with handler
function pointers or trait objects: rustc cannot check that two differently
typed handlers share a signature, and the resulting generic soup would hide
the route map. When a single route inside an otherwise shared group needs an
override, the group is split into two builders (e.g. `tabs::core()` and
`tabs::overridable()`) so the host merges the first and re-mounts the second.

Every host-only path and every same-path/different-handler override must be
listed in `tests/router_parity.rs` (`HOST_ONLY`,
`HANDLER_OVERRIDES`). The lists are the executable inventory of asymmetries,
not a whitelist of shared routes.

### 4. Parity contract

`tests/router_parity.rs` asserts:

1. both roots call `.merge(<module>::router())` for every entry in
   `SHARED_BUILDERS`;
2. no route defined by a shared builder is also hand-mounted in either root
   (duplicate mounting would panic at startup);
3. the API path sets are equal except for entries in `HOST_ONLY` (empty today);
4. each `HANDLER_OVERRIDES` row still resolves to the expected host-specific
   expression.

Because methods, handlers, and body limits now have a single definition, the
path-set check plus compile-time merging covers what the old textual whitelist
could not.

### 5. Migration order

Migrate one domain per change, each independently shippable and covered by the
parity test:

1. **tabs** — done in `e15e2789` (16 routes). Depends only on
   `SessionManager`, `SettingsState`, `ShellProbeService`, `WorkspacesState`.
2. **workspace** — **done in this change** (26 routes). The two route-scoped
   body limits (512 MiB upload, 2 GiB uploads) moved into the builder verbatim;
   bounds are `Arc<SessionManager>` plus the
   `(Arc<SessionManager>, SettingsState)` tuple used by the upload handlers.
3. **settings / locales / themes** — **done in this change** (10 routes:
   locales, themes, log, background). `/api/settings` itself stays host-local
   because its PUT handler differs per host; it remains in `HANDLER_OVERRIDES`.
4. **templates** — **done in this change** (3 routes). `apply_template` adds
   `SettingsState`, `Arc<ShellProbeService>` and the
   `(PluginManagerState, Arc<SessionManager>, WorkspacesState)` tuple to the
   builder bounds.
5. **sessions/openapi/input** — **done in this change** (6 routes). Both hosts
   still merge the builder before the outer auth layer, so mount order relative
   to `auth_middleware` is preserved.
6. **plugins** — **done in this change** (30 routes). The 64 MiB install/update
   route group stays nested with its body limit; builder bounds cover
   `PluginManagerState`, `SubscriptionRegistry`, `SettingsState` and the
   `(PluginManagerState, SubscriptionRegistry)`,
   `(PluginManagerState, SettingsState, SubscriptionRegistry)` and
   `(PluginManagerState, Arc<SessionManager>)` tuples.
7. **proxy / preview / relay** — **done in this change** (8 routes). The
   wildcard dispatch comments moved with the routes; the `/__srv/` gate still
   lives inside the relay and both hosts merge the builder before the outer
   auth layer.

Auth, token, `/api/info`, and static assets stay host-local until their
handlers are unified.

## Consequences

### Positive

- One definition per shared route: adding a route is a single edit, and a
  forgotten host is a compile error or a parity-test failure instead of a
  silent capability gap.
- Methods, handlers, and body limits cannot drift independently of paths.
- The route map for each domain sits next to its handlers, reducing the
  ~350-line flat table and making `B2` (per-domain `nest`) mechanical.
- Both `AppState` types keep working; no A1 dependency.

### Negative

- Builders need explicit `FromRef` bounds (including tuples), which must be
  updated when a handler starts extracting new state. This is deliberate:
  the bounds document the state contract.
- `Router<S>` is generic until the host calls `.with_state`, so compiler
  errors from a missing bound can point at the merge site rather than the
  handler.
- Shared builders cannot install host middleware; per-domain middleware
  (`B2`) will need an explicit hook design.
- The parity test is still textual. It catches missing/duplicate paths and
  documented overrides, not handler-semantic drift in routes that are not in
  `HANDLER_OVERRIDES`.

### Follow-up

- The seven domains in the migration order are done. About 24 identical paths
  remain hand-mounted in both hosts (`workspace_mgmt`, `history`, `notify`,
  `events`, sessions-extended, `ws`, and small single-route modules); migrate
  them as follow-up builders. Auth, token, `/api/info`, and static assets stay
  host-local by design until their handlers are unified.
- Delete any remaining "Keep in sync" comments as their groups move.
- When `B3` lands, add a snapshot of the full merged route set (paths +
  methods) generated from a test-only router so method drift is asserted too.
- Revisit the `HOST_ONLY` and `HANDLER_OVERRIDES` lists at every domain
  migration; removing a row is part of the change.
- A1 (single `AppState`) can later collapse the generic bounds, but is not
  required for any remaining domain.

## Alternatives

- **One `build_router(state)` in `dinotty_server` taking a state trait.**
  Rejected: it forces both hosts onto one state abstraction (A1 in disguise),
  and a god builder recreates the flat table inside the library.
- **Move the host `AppState` into the library.** Rejected: that is A1's scope,
  which the roadmap explicitly defers; it would also drag Tauri-only fields
  and server-only fields together.
- **Builder parameterized by handler functions / trait objects.** Rejected:
  handlers have distinct extractor types; type-erasing them loses
  compile-time checking and makes the route map unreadable.
- **Code generation from a route manifest.** Rejected for now: extra
  toolchain and a new source of truth for a ~143-route surface; revisit if
  domains exceed what a builder can express.
- **Do nothing.** Rejected: the path sets happened to match on 2026-12-04,
  but nothing prevented the next divergence, and the parity test only covered
  a dozen routes.

## References

- `docs/zh/internals/architecture-optimization-roadmap.md` — B1, B2, B3, A1
- `src/tabs/router.rs` — first shared builder
- `src/main.rs:490`, `src-tauri/src/embedded_server/router.rs:52` — merge sites
- `tests/router_parity.rs` — executable parity contract
