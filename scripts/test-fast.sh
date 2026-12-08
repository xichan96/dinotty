#!/usr/bin/env bash
# Unit layer (F7): library tests, no integration binaries, no SSH fixtures.
# This is the loop to run while editing; `scripts/test-all.sh` adds the
# integration targets and the frontend suite.
set -euo pipefail

cd "$(dirname "$0")/.."
cargo test --workspace --lib "$@"
