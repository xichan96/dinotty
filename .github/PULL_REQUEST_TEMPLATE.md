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

- [ ] Cross-end contract changes (Rust serialization types ↔ `frontend/src/api/` TypeScript types) are updated on both sides, and generated artifacts were regenerated if applicable
- [ ] No new whole-file `#![allow(...)]`; if unavoidable, the reason is explained above
- [ ] Documentation is updated (zh/en kept in sync); architecture decisions have an ADR under `docs/adr/`
- [ ] Does not touch a running Dinotty instance; manual testing used an isolated instance on port 589xx and cleaned it up

## Visual Checklist

See the Visual Style section in `CLAUDE.md`:

- [ ] New colors use `var(--color-*)` / design tokens, no hardcoded hex in components
- [ ] No high-saturation candy colors that clash with the main palette
- [ ] Icons use `lucide-vue-next` (no emoji / hand-drawn SVG glyph icons)
- [ ] Workspace palette changes are synced between frontend `WORKSPACE_COLORS` and backend `WORKSPACE_PALETTE`
- [ ] Visually consistent under the dark theme
