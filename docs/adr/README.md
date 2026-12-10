# Architecture Decision Records

This directory records significant architecture decisions for Dinotty: the
context that forced a choice, the decision itself, and its consequences. The
goal is that future maintainers can reconstruct *why* something is the way it
is without relying on memory or chat history.

## When to write an ADR

Write an ADR when a change:

- introduces or removes a cross-module boundary;
- selects a technology (database, protocol, code generation, state ownership)
  that is expensive to reverse;
- deliberately accepts a trade-off that future readers would otherwise question;
- supersedes an earlier accepted decision.

Routine bug fixes, refactors with no behavior/architecture change, and small
feature work do not need an ADR. If unsure, open a draft PR and ask.

## Format

We use a trimmed [MADR](https://adr.github.io/madr/) layout. Every ADR has:

- **Status** — `Proposed`, `Accepted`, `Rejected`, or `Superseded by ADR-NNNN`
- **Context** — forces at play, constraints, evidence (`file:line` where useful)
- **Decision** — what we will do, stated in the active voice
- **Consequences** — positive, negative, and follow-up work
- **Alternatives** — options considered and why they were not chosen

Start from [`0000-template.md`](0000-template.md).

## Numbering and filenames

- Files are `NNNN-short-title.md`, zero-padded to four digits, e.g.
  `0001-unify-router-tables.md`.
- `0000` is reserved for the template and is never a real decision.
- Numbers are never reused. The next ADR takes the highest existing number + 1.

## Process

1. Copy `0000-template.md` to the next free number.
2. Set `Status: Proposed` and open a PR targeting `dev`.
3. Discuss in the PR. Revise the ADR until consensus or a maintainer decision.
4. On acceptance, set `Status: Accepted`, add the date, merge the PR, and add a
   row to the index below.
5. If a later decision changes it, write a new ADR and mark the old one
   `Superseded by ADR-NNNN`. Never delete or silently rewrite an accepted ADR.

## Index

| ADR | Title | Status | Date |
|-----|-------|--------|------|
| [0000](0000-template.md) | Template (not a decision) | — | — |
| [0001](0001-unified-router.md) | Unify the server and desktop HTTP route tables | Accepted | 2026-12-04 |
| [0002](0002-generate-typescript-wire-types.md) | Generate the TypeScript wire types from Rust with ts-rs | Accepted | 2026-12-06 |
| [0003](0003-no-sqlite-yet.md) | Do not adopt SQLite until its triggers are met | Proposed | 2026-12-08 |
| [0004](0004-state-ownership.md) | State ownership across the server, Pinia, and composables | Proposed | 2026-12-10 |
