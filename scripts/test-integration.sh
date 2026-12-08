#!/usr/bin/env bash
# Integration layer (F7): cargo integration targets plus the frontend suite.
# Slower than `scripts/test-fast.sh` because it binds sockets, spawns PTYs and
# boots the Vue test environment.
set -euo pipefail

cd "$(dirname "$0")/.."
cargo test --workspace --tests "$@"
pnpm --dir frontend test
