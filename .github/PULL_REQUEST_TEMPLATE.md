## Summary

-

## Changes

-

## Test Plan

- [ ] Tested locally
- [ ] Frontend checks pass (`cd frontend && pnpm lint && pnpm exec vue-tsc --noEmit && pnpm test`)
- [ ] Rust checks pass (`cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace --all-targets`)
- [ ] No regressions on desktop browser
- [ ] No regressions on mobile browser (if applicable)

## Review Checklist

- [ ] **Contracts / generated artifacts**: cross-end contract changes (Rust serialization types ↔ `frontend/src/api/` TypeScript types) are updated on both sides; `scripts/gen-types.sh` was run and the result committed; `docs/openapi.yaml` is updated when routes change
- [ ] **Tests**: new behavior has a test, existing tests were updated instead of deleted, and the relevant checks pass (see Test Plan)
- [ ] **Docs**: documentation is updated with `docs/zh/` and `docs/en/` kept in sync; architecture decisions have an ADR under `docs/adr/`; the module owner table is updated if ownership changed
- [ ] **Second reader**: a core-module change was reviewed by someone other than the author (see the core-module list in `CONTRIBUTING.md`); if no second reviewer is available, this is stated above and tracked as a follow-up
- [ ] No new whole-file `#![allow(...)]`; if unavoidable, the reason is explained above
- [ ] Does not touch a running Dinotty instance; manual testing used an isolated instance on port 589xx and cleaned it up

## Visual Checklist

See the Visual Style section in `CLAUDE.md`:

- [ ] New colors use `var(--color-*)` / design tokens, no hardcoded hex in components
- [ ] No high-saturation candy colors that clash with the main palette
- [ ] Icons use `lucide-vue-next` (no emoji / hand-drawn SVG glyph icons)
- [ ] Workspace palette changes are synced between frontend `WORKSPACE_COLORS` and backend `WORKSPACE_PALETTE`
- [ ] Visually consistent under the dark theme
