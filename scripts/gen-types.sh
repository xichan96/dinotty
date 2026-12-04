#!/usr/bin/env bash
# Regenerate TypeScript bindings for Rust-exported wire types.
#
# The `typegen` feature is not part of production builds; ts-rs writes the
# files during `cargo test --lib export_bindings`.
set -euo pipefail

cd "$(dirname "$0")/.."
cargo test --lib --features typegen export_bindings
