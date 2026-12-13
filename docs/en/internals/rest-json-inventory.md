# REST `json!` Inventory

This page records where `serde_json::json!` is still used under `src/**`, what
each call site actually is, and which REST response domains are safe to type
next. It is the baseline for the long-tail convergence that follows the main
contract work in roadmap D1/D4.

The inventory is deliberately conservative: a call is only counted as a REST
response body when the value is handed to `Json(...)` by an HTTP handler. A
`json!` that happens to be JSON, travels over a socket, or is stored as
internal state is not a response body and is excluded from the migration
candidates.

## Status

The baseline scan found 396 occurrences and 8 REST response bodies. All eight
are now typed:

- `POST /api/workspace/upload` (local and SSH backends) answers with
  `WorkspaceUploadResponse` (4 calls, one type).
- `GET /healthz` and `GET /readyz` answer with `HealthResponse` (3 calls, one
  type).
- `GET /api/info` answers with `InfoResponse` (1 call).

No production `json!` call is an HTTP response body any more. What remains is
protocol frames, test fixtures, and internal state; none of it should be typed
as part of this effort.

## Method

- Scan: `grep -rn 'json!' src --include='*.rs'`.
- Count: 390 matching lines, **392 occurrences** (two lines each contain two
  calls).
- Split: occurrences in test files (`tests.rs`, `*_tests.rs`, `*/tests/*.rs`)
  and occurrences after the first `#[cfg(test)]` marker are test code.
  Everything else is production code.
- Every production file in the per-file appendix below was opened and the
  call sites were read in context; the classification is not derived from the
  grep count alone.

Production/test split:

| Bucket | Occurrences |
| --- | ---: |
| Production code | 137 |
| Test code and fixtures | 255 |
| **Total** | **392** |

## Classification

| Category | Occurrences | Production? |
| --- | ---: | --- |
| HTTP REST response bodies (typed) | 0 | yes |
| WebSocket / JSON-RPC / stream protocol frames | 85 | yes |
| Request bodies and test fixtures | 255 | no (tests) |
| Other (internal layout/state, audit, webhook, error details) | 52 | yes |
| **Total** | **392** | |

The eight REST bodies that the baseline scan found are no longer part of this
count; the second column above is what is left to migrate, not the baseline.

The "Other" bucket breaks down as:

- 39 calls construct internal pane-layout or tab-entry state that is passed to
  `SessionManager` (and later re-serialized on the sync/WS path), not an HTTP
  response.
- 13 calls build audit metadata, outbound webhook payloads, or `AppError`
  `details` objects.

### Excluded: protocol frames

These are wire protocols with their own compatibility rules. Typing them is a
different project from typing REST responses, and a shape change would break
clients even if the Rust code became cleaner.

- `src/agent.rs` — WebSocket control frames (`run`/`result`/`error`/
  `subscribed`/`event`).
- `src/lsp/ws.rs` — JSON-RPC frames and initialization parameters.
- `src/mcp/server.rs`, `src/mcp/tools.rs`, `src/mcp/resources.rs` — MCP
  JSON-RPC methods, tool schemas, and tool results.
- `src/events/bridge.rs` — `BusEvent` → `SyncMsg::Event` frames delivered to
  plugin subscribers.
- `src/plugin/exec/mod.rs`, `src/plugin/exec/managed.rs` — the plugin exec
  stream protocol (`stdout`/`stderr`/`done`/`shutdown` frames).

### Excluded: tests and fixtures

255 occurrences live in unit/integration tests or are hand-built request
bodies. They are not part of the production wire surface and are left as-is.

## REST response bodies (typed)

The baseline had only these eight production calls. All of them now serialize a
named type; the wire shape was kept byte-for-byte, including field order and
the omission of optional keys, and each type has a test that pins it.

| File | Calls | Endpoint | Type |
| --- | ---: | --- | --- |
| `src/workspace/upload.rs` | 2 | `POST /api/workspace/upload` (local backend) | `WorkspaceUploadResponse` |
| `src/workspace/remote/mod.rs` | 2 | `POST /api/workspace/upload` (SSH/SFTP backend) | `WorkspaceUploadResponse` |
| `src/health.rs` | 3 | `GET /healthz`, `GET /readyz` | `HealthResponse` |
| `src/api/info.rs` | 1 | `GET /api/info` | `InfoResponse` |

`WorkspaceUploadResponse` and `InfoResponse` are exported to TypeScript and
consumed by the SPA from `frontend/src/types/generated/`. `HealthResponse` has
no frontend consumer and stays Rust-only.

## Candidate domains and priority

### 1. Workspace upload — done

Both backends answer with the same object:

```json
{ "saved": ["a.txt"], "errors": ["write b.txt: denied"] }
```

`errors` is omitted entirely when every file succeeded. The frontend consumes
this body in `useFileOperations.ts` from the generated type.

### 2. `GET /api/info` — done

A fixed six-key payload (`lan_ip`, `port`, `version`, `repo_url`,
`settings_version`, `capabilities`). It is consumed by the frontend and by
remote-server probes. Because it is a cross-version probe contract, the wire
shape is pinned by a byte-level serialization test; the frontend reads
`settings_version` and `capabilities` as optional, since a server older than
either field omits it.

### 3. Health probes — done

Three tiny payloads (`{"status":"ok"}`, `{"status":"ready"}`,
`{"status":"not_ready","reason":"settings_unavailable"}`). No frontend
consumer. `HealthResponse` keeps `reason` optional so the two healthy answers
still carry a single key.

### No REST candidate remains

Every remaining production `json!` is a protocol frame, internal layout/state,
audit metadata, a webhook body, or an error detail. None is handed to
`Json(...)` by an HTTP handler.

### Tabs is not a candidate

Tabs were the suggested starting domain, but the inventory shows the opposite:
the tab REST handlers are **already typed**. Responses are
`SplitPaneResponse`, `MovePaneResponse`, `ExtractPaneResponse`,
`CreatePaneResponse`, `CreatePluginTabResponse`, `ClosePaneResponse`, and
`OkResponse`. The remaining tab-domain `json!` calls
(`handlers/*.rs`, `service.rs`, `ssh.rs`) construct internal layout values
passed to `SessionManager`, not response bodies. Typing those means typing the
pane-layout language itself, which is a separate contract and not part of this
response-typing batch.

## Per-file appendix (production calls)

| File | Calls | Classification |
| --- | ---: | --- |
| `src/mcp/tools.rs` | 32 | MCP protocol |
| `src/lsp/ws.rs` | 18 | 17 JSON-RPC frames, 1 error-detail body |
| `src/events/bridge.rs` | 12 | WS event frames |
| `src/mcp/server.rs` | 10 | MCP protocol |
| `src/session/layout.rs` | 10 | internal layout construction |
| `src/auth/handlers.rs` | 8 | audit metadata |
| `src/agent.rs` | 7 | 5 WS frames, 2 audit metadata |
| `src/tabs/handlers/panes.rs` | 7 | internal layout storage |
| `src/plugin/exec/mod.rs` | 7 | plugin exec stream frames |
| `src/tabs/handlers/non_terminal.rs` | 6 | internal layout storage |
| `src/tabs/ssh.rs` | 4 | internal layout construction |
| `src/tabs/service.rs` | 3 | internal layout storage |
| `src/ws/sync.rs` | 2 | internal layout storage |
| `src/session/restore.rs` | 2 | internal tab state |
| `src/session/tab_entry.rs` | 2 | internal tab-entry serialization |
| `src/session/manager/tabs.rs` | 2 | internal tab state |
| `src/events/webhook.rs` | 1 | outbound webhook payload |
| `src/mcp/resources.rs` | 1 | MCP protocol |
| `src/plugin/exec/managed.rs` | 1 | plugin stream frame |
| `src/plugin/helpers/mod.rs` | 1 | `AppError` details |
| `src/templates/apply.rs` | 1 | internal layout storage |

The numbered rows above sum to 137 production occurrences.