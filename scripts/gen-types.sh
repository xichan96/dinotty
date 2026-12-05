#!/usr/bin/env bash
# Regenerate TypeScript bindings for Rust-exported wire types.
#
# The `typegen` feature is not part of production builds; ts-rs writes the
# files during `cargo test --lib export_bindings`.
#
# The output directory is rebuilt from scratch: files left over from an
# earlier run are removed first, so a type that is no longer exported does not
# linger. The result is always exactly one fresh generation. `index.ts` is
# hand-written (the barrel) and is kept.
set -euo pipefail

cd "$(dirname "$0")/.."

# ts-rs writes each type to <base>/<export_to>, where <base> is
# TS_RS_EXPORT_DIR or ./bindings by default. Keep the suffix in step with the
# `export_to` attributes on the Rust types.
out="${TS_RS_EXPORT_DIR:-./bindings}/../frontend/src/types/generated"

mkdir -p "$out"
find "$out" -type f -name '*.ts' ! -name 'index.ts' -delete

cargo test --lib --features typegen export_bindings
