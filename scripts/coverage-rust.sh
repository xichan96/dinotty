#!/usr/bin/env bash
# Report Rust line coverage (F6). Not gated: this prints a summary and writes
# an HTML report so a PR author can see the delta before asking for review.
#
# Requires cargo-llvm-cov and the llvm-tools component:
#   rustup component add llvm-tools-preview
#   cargo install cargo-llvm-cov --locked
set -euo pipefail

cd "$(dirname "$0")/.."

if ! cargo llvm-cov --version >/dev/null 2>&1; then
  echo "cargo-llvm-cov is required: cargo install cargo-llvm-cov --locked" >&2
  exit 1
fi

cargo llvm-cov --workspace --all-targets --summary-only "$@"
