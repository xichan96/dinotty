#!/usr/bin/env python3
"""Ratchet the size of hand-written source files.

Every checkout re-checks the current tree; there is no stored baseline. The
rules are:

* Rust (`src/`, `src-tauri/src/`, `cli/src/`)
  - production code is everything before the first inline
    `#[cfg(test)] mod tests`; files without one are counted whole
  - production code above the limit fails
  - files that only contain tests (`tests.rs`, `*_tests.rs`, `tests/**`)
    fail when the whole file is above the limit
  - a file whose total is above the limit only because of inline tests is a
    warning, not a failure
* Frontend (`frontend/src/`)
  - generated and translation data (`composables/i18n/**`,
    `types/generated/**`) are excluded
  - all hand-written sources, test files included, fail above the limit

The limit is deliberately a single number rather than a per-directory table so
that new rules do not need a data file.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]

LIMIT = 800

RUST_ROOTS = ("src", "src-tauri/src", "cli/src")
FRONTEND_ROOT = Path("frontend/src")

# Whole-file test units. These have no production half to measure.
RUST_TEST_FILE = re.compile(r"(^|/)(tests\.rs|[^/]+_tests\.rs)$|(^|/)tests/")
RUST_CFG_TEST = re.compile(r"^[ \t]*#\[cfg\(test\)\][ \t]*$")
RUST_CFG_TEST_MOD = re.compile(r"^[ \t]*#\[cfg\(test\)\][ \t]*mod[ \t]+tests\b")
RUST_MOD_TESTS = re.compile(r"^[ \t]*(?:pub(?:\([^)]*\))?[ \t]+)?mod[ \t]+tests\b")

FRONTEND_SUFFIXES = {".ts", ".tsx", ".vue", ".js", ".mjs", ".cjs"}
# Not hand-written: generated protocol types and the translation catalogues.
FRONTEND_EXCLUDED = ("composables/i18n/", "types/generated/")
FRONTEND_TEST = re.compile(r"(^|/)(__tests__/|test/)|\.(test|spec)\.[jt]sx?$")


def read_lines(path: Path) -> list[str]:
    return path.read_text(encoding="utf-8").splitlines()


def rust_production_lines(lines: list[str]) -> int:
    """Line count before the first inline `#[cfg(test)] mod tests`."""
    for index, line in enumerate(lines):
        if RUST_CFG_TEST_MOD.match(line):
            return index
        if not RUST_CFG_TEST.match(line):
            continue
        # The attribute and `mod tests` are normally on separate lines, and
        # other attributes may sit between them. A `#[cfg(test)]` used inside
        # a function is followed by code, so it does not terminate production.
        for later in lines[index + 1 : index + 6]:
            stripped = later.strip()
            if not stripped or stripped.startswith("#["):
                continue
            if RUST_MOD_TESTS.match(later):
                return index
            break
    return len(lines)


def relative(path: Path) -> str:
    return path.relative_to(ROOT).as_posix()


def check_rust(failures: list[str], warnings: list[str]) -> int:
    checked = 0
    for root_name in RUST_ROOTS:
        for path in sorted((ROOT / root_name).rglob("*.rs")):
            checked += 1
            lines = read_lines(path)
            total = len(lines)
            name = relative(path)

            if RUST_TEST_FILE.search(name):
                if total > LIMIT:
                    failures.append(
                        f"{name}: test file has {total} lines (limit {LIMIT})"
                    )
                continue

            production = rust_production_lines(lines)
            if production > LIMIT:
                failures.append(
                    f"{name}: production code has {production} lines "
                    f"({total} total, limit {LIMIT})"
                )
            elif total > LIMIT:
                warnings.append(
                    f"{name}: {total} lines total, but production is {production} "
                    f"(limit {LIMIT}); move the inline tests to their own file"
                )
    return checked


def check_frontend(failures: list[str]) -> int:
    checked = 0
    source_root = ROOT / FRONTEND_ROOT
    for path in sorted(source_root.rglob("*")):
        if not path.is_file() or path.suffix not in FRONTEND_SUFFIXES:
            continue

        name = path.relative_to(source_root).as_posix()
        if any(name.startswith(prefix) for prefix in FRONTEND_EXCLUDED):
            continue

        checked += 1
        total = len(read_lines(path))
        if total > LIMIT:
            kind = "test file" if FRONTEND_TEST.search(name) else "source file"
            displayed = relative(path)
            failures.append(f"{displayed}: {kind} has {total} lines (limit {LIMIT})")
    return checked


def main() -> int:
    failures: list[str] = []
    warnings: list[str] = []

    rust_files = check_rust(failures, warnings)
    frontend_files = check_frontend(failures)

    for warning in warnings:
        print(f"warning: {warning}")

    if failures:
        for failure in failures:
            print(f"FAIL: {failure}", file=sys.stderr)
        print(
            f"file size check failed: {len(failures)} file(s) over {LIMIT} lines",
            file=sys.stderr,
        )
        return 1

    print(
        f"file size check passed ({rust_files} Rust files, "
        f"{frontend_files} frontend files)"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())