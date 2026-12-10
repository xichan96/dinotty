# Test Layers, Coverage and Flaky Tests

This page records how the test suite is split, where coverage baselines live, and who owns the known flaky tests. The numbers are a local **reporting baseline**, not a gate; the gates are still CI's `cargo test --workspace --all-targets` and `pnpm test`.

## Layers

| Layer | Command | Contents | When |
| --- | --- | --- | --- |
| Fast (unit) | `scripts/test-fast.sh` | `cargo test --workspace --lib`, no integration binaries | edit loop |
| Integration | `scripts/test-integration.sh` | `cargo test --workspace --tests` + `pnpm --dir frontend test` | before committing |
| Full | `cargo test --workspace --all-targets` + `pnpm --dir frontend test` | both layers | CI / before merge |

The frontend suite is component/composable level and runs as part of the integration layer; `pnpm --dir frontend test` stays the single entry point so there is no second config to drift.

## Test file placement

Rust unit tests live next to the code they test, in a sibling file rather than a
large inline `#[cfg(test)] mod tests` block:

- Module-level tests: `src/<module>/tests.rs`.
- Per-file tests: `src/<module>/<file>_tests.rs`, declared from `<file>.rs` with
  `#[cfg(test)] #[path = "<file>_tests.rs"] mod tests;` (or an equivalent
  module path).
- Tests that span a module's public seams (router parity, token scope, SSH
  smoke, OpenAPI parity) stay in `tests/`.

Keeping tests in sibling files keeps the production line count meaningful and
makes a production file's size reviewable. Moving a test module must not change
assertions; run the affected suite before and after. Inline test modules that
are still small may remain until the file is next touched.

## Coverage

Coverage is reported, not gated. Both commands produce a local report; a PR author should note the delta in the description (automation can come once it is wired into CI).

- Rust: `scripts/coverage-rust.sh` (requires `rustup component add llvm-tools-preview` and `cargo install cargo-llvm-cov --locked`).
- Frontend: `pnpm --dir frontend run test:coverage`, configured in `frontend/vitest.config.ts` (v8 provider, excludes `src/test/**` and generated types).

### Baseline (2026-12-08; Rust re-measured 2026-12-10)

| Scope | Metric | Baseline |
| --- | --- | --- |
| Frontend | Statements / Lines | 78.14% |
| Frontend | Branches | 79.45% |
| Frontend | Functions | 63.80% |
| Rust workspace | Line coverage | 52.93% (16819/31773) |
| `session` module | Line coverage | 82.31% (2867/3483) |
| `token.rs` | Line coverage | 48.18% (212/440) |
| `auth` module | Line coverage | 84.32% (925/1097) |
| `workspace` module | Line coverage | 59.62% (2228/3737) |

Rust rows come from `cargo llvm-cov --workspace --all-targets --json --summary-only`;
the frontend rows are unchanged from the 2026-12-08 run. The baseline moves with
the code; when updating the table, paste the before/after command output in the PR.

## Flaky tests

Known unstable tests are registered here with an owner and a review deadline. When one is fixed, delete its row and keep the regression assertion in the normal suite.

There are no known flaky tests.

`ssh_smoke::ssh_shell_takes_input_and_resizes_and_reports_its_exit` was listed here until 2026-12-10. The remote `sshd` occasionally dropped the first resize when it arrived before the session was ready; the SSH session now sends the size again once the session has had time to start, and `ssh_smoke::ssh_shell_ends_at_the_claimed_size_after_the_remote_resets_it` covers it.

`scripts/repro-*.mjs` are historical reproductions; delete a script once its regression assertion is in the suite, and say which test replaces it in the PR.
