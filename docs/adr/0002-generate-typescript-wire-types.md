# 0002 - Generate the TypeScript wire types from Rust with ts-rs

- **Status:** Accepted
- **Date:** 2026-12-06
- **Deciders:** Dinotty maintainers
- **Related:** D1/D4 in [`docs/zh/internals/architecture-optimization-roadmap.md`](../zh/internals/architecture-optimization-roadmap.md); the design study [`docs/zh/internals/type-generation-design.md`](../zh/internals/type-generation-design.md); `scripts/gen-types.sh`; `scripts/check-generated-types.sh`; `frontend/src/types/protocol.ts`; ADR 0001 (the same "define once" rule applied to routes)

## Context

Every message that crosses the terminal socket, the sync socket, or a REST
endpoint is typed twice: once in Rust with serde, once in the frontend. Until
2026-12-04 nothing connected the two sides.

The hand-written `frontend/src/types/protocol.ts` (540 lines) had drifted from
the Rust types in ways nothing detected:

- Variants the server broadcasts were missing from the TypeScript unions:
  `process_exited`, `command_finished`, and `ssh_auth_prompt` on the terminal
  socket.
- `session_exit` required a `pane_id` that the Rust unit variant never sent.
- Fields the server always sends, as `null` when empty, were typed optional
  (`mission_control_toggled.selected_*`, `tab_created.cwd`,
  `open_file_viewer.title`).
- Layouts were `any`, hiding that the server stores them as unvalidated JSON.

The design study for this decision lists the same drift for the mirrors in
`useTabApi.ts`, `attentionReconcile.ts`, and `useNotification.ts`. No check
compared the two sides, so each fix was found by reading both files.

Constraints:

- Wire shapes must not change; this is about types, not protocol.
- The frontend's build and type-check cannot depend on a Rust toolchain. CI's
  frontend job has only Node.
- The terminal output path must not gain copies: `ServerMsg<'a>` borrows its
  payload, and that stays.

Out of scope: runtime validation of incoming JSON (zod, JSON Schema), the
settings types (they have their own versioning), the plugin API's `index.d.ts`,
an OpenAPI spec (roadmap D3).

## Decision

We will generate the TypeScript bindings for the wire types from the Rust types
with ts-rs, commit the output, and have the frontend derive from it.

### 1. Rust is the only place a wire type is defined

A type that crosses a boundary is defined once, in Rust. The `ts_rs::TS` derive
sits behind the `typegen` cargo feature, so production builds never contain the
export code.

### 2. Output is committed, and CI proves it is current

ts-rs writes one file per type to `frontend/src/types/generated/` during
`cargo test --lib --features typegen export_bindings`. The files are committed,
so the frontend builds with Node alone.

`scripts/check-generated-types.sh` generates into a scratch directory and
compares the two trees with `diff -r`, leaving the working tree untouched. That
catches all three ways the committed directory can be stale: a changed shape, a
newly exported type that was never committed (an untracked file, invisible to
`git diff`), and a type removed from Rust (its file is not regenerated and would
linger as an orphan).

### 3. The frontend derives; it does not restate

`frontend/src/types/protocol.ts` keeps the names the code imports and derives
them from the generated unions, selecting a variant by its `type` tag. The
same goes for the remaining mirrors. A new hand-written copy of a generated
shape is what this decision removes; a new wire type gets the annotations and a
line in the barrel.

### 4. `unknown` at the boundary, one checked way in

Where Rust carries `serde_json::Value`, the binding is `unknown`. A server
layout is handed to the tree helpers only through `parsePaneLayout`
(`frontend/src/types/pane.ts`), which checks the fields those helpers read and
returns `null` for anything they could not walk. Callers fall back the way they
already do for an absent layout.

### 5. Annotations state what ts-rs cannot read

- `#[serde(default)]` does not make a field optional in the output. ts-rs parses
  it only to stay silent, so a field clients may omit carries
  `#[ts(optional = nullable)]`.
- `u64` becomes `bigint`. A field that is a JSON number on the wire carries
  `#[ts(type = "number")]`.
- `#[serde(skip_serializing_if = "Option::is_none")]` is likewise invisible to
  ts-rs 10; pair it with `#[ts(optional)]`.

### 6. The barrel is hand-written and tested

ts-rs does not emit an index. `frontend/src/types/generated/index.ts` is written
by hand and re-exports every file; a unit test fails when the two lists differ.

## Consequences

### Positive

- A contract change is a type error in the frontend, or a CI failure when the
  bindings are stale, instead of a silent drift.
- Switching the frontend to the generated types found real differences (the four
  kinds listed in the context) without a runtime change.
- `ServerMsg<'a>` needed no change: a spike on 2026-12-06 showed ts-rs 10.1
  accepts the lifetime and maps the borrowed strings to `string`.

### Negative

- Changing a wire type is now two steps: edit the Rust type, run
  `scripts/gen-types.sh`, commit the result. Forgetting is caught, but only on
  Linux: the Windows job and the release workflow do not run the check yet.
- The generated files are not in the repository's TypeScript style and are
  excluded from ESLint and Prettier.
- ts-rs must be upgraded on its own, since a new version can rewrite every
  generated file.

### Follow-up

- REST request and response bodies. Many handlers build their JSON with
  `json!`, so there is no Rust type to export yet; type them as they are
  touched. `GET /api/tabs` is done.
- Run `scripts/check-generated-types.sh` in the Windows job and the release
  workflow.
- `frontend/src/types/pane.ts` holds the frontend's own, stricter layout model.
  Decide whether it stays a hand-written client model or becomes a checked view
  of the wire type (roadmap C2).

## Alternatives

- **typeshare.** Rejected: a separate CLI to install and pin, and incomplete
  support for `#[serde(flatten)]`, which `SyncMsg` relies on.
- **schemars + json-schema-to-typescript.** Rejected: two sets of derives per
  type, a Node tool inside the generation step, and more verbose unions.
- **utoipa.** Rejected for this purpose: it covers HTTP only, not the sockets or
  the persisted layout. It remains a candidate for an OpenAPI spec (D3).
- **Keep the hand-written mirrors.** Rejected: they had already drifted in the
  ways listed above, and nothing could detect the next one.
- **Make `ServerMsg<'a>` owned to simplify generation.** Rejected: the spike
  made it unnecessary, and it would add a copy per output chunk.

## References

- `docs/zh/internals/type-generation-design.md` — the comparison behind this
  decision and the spike results
- `docs/zh/internals/architecture-optimization-roadmap.md` — D1, D4, and the
  2026-12-06 entry in section 8
- `scripts/gen-types.sh`, `scripts/check-generated-types.sh`
- `frontend/src/types/protocol.ts`, `frontend/src/types/generated/index.ts`
- `frontend/src/test/generatedTypesBarrel.test.ts`,
  `frontend/src/test/useSyncWebSocketServerLayout.test.ts`, `src/ws/tests.rs`
