# ADR 0003: Do not adopt SQLite until its triggers are met

- Status: Proposed
- Date: 2026-12-08

## Context

Dinotty persists everything as JSON files (settings, session snapshot, tokens, workspaces, audit log as JSONL, templates, themes and locale packs). Roadmap item H2 asked whether a small database should replace some of that. The question is worth recording now, because the answer is "not yet" and future readers should know which observations were considered and which facts would change the answer.

The current files are small in practice, written by a single process, and read once at startup. The `persistence-inventory.md` page lists every file, its writer and its corruption behaviour.

## Decision

Do not introduce SQLite (or another database dependency) now. Reopen this decision when **any** of the following is observed:

1. **Cross-dimensional queries**: history/audit consumers need queries that a single linear scan cannot answer cheaply (for example, audit events filtered by user *and* pane *and* time window across months).
2. **Size or startup cost**: a single file exceeds ~100 MB, or loading it at startup takes more than ~500 ms on the slowest supported device.
3. **Transactional consistency**: an update must atomically touch more than one of the files above, and the current write-then-rename pattern cannot express it without a recovery path.

Candidate options if a trigger is met, in the order they should be evaluated:

- **SQLite via `rusqlite`**: transactional, one file, queryable, but a new native dependency and a migration story of its own.
- **Keep JSON, add an index** rebuilt at startup or on write: no new dependency; trades disk space and startup scan for simplicity.
- **Append-only log with periodic compaction** (the audit log already is one): good for histories, poor for ad-hoc queries.

## Consequences

- No new database dependency, no migration tooling, no schema beyond the JSON versions already documented.
- Queries over history/audit stay linear; if they become the bottleneck, trigger 1 applies.
- The persistence inventory stays the single place that must be updated when a new file is added.

## Alternatives considered

- **Adopt SQLite now for everything**: rejected — the data does not need it yet, and it would replace a readable, greppable format with a binary one for every file at once.
- **Adopt SQLite only for the audit log**: deferred — the audit log is append-only and already suited to JSONL; revisit together with trigger 1 or 3.
