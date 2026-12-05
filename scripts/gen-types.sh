#!/usr/bin/env bash
# Regenerate TypeScript bindings for Rust-exported wire types.
#
# The `typegen` feature is not part of production builds; ts-rs writes the
# files during `cargo test --lib export_bindings`.
#
# Usage: gen-types.sh [OUTPUT_DIR]
#
# The output directory ends up holding exactly one fresh generation: files
# left over from an earlier run are removed, so a type that is no longer
# exported does not linger. The hand-written barrel, index.ts, is kept.
#
# The generation runs in a scratch directory first and is copied over only
# when it succeeds, so a failed build leaves the previous files untouched.
set -euo pipefail

cd "$(dirname "$0")/.."
out="${1:-frontend/src/types/generated}"

scratch="$(mktemp -d)"
trap 'rm -rf "$scratch"' EXIT

# ts-rs writes each type to <base>/<export_to>, where <base> is
# TS_RS_EXPORT_DIR or ./bindings by default. Keep the suffix in step with the
# `export_to` attributes on the Rust types.
TS_RS_EXPORT_DIR="$scratch/bindings" cargo test --lib --features typegen export_bindings
fresh="$scratch/frontend/src/types/generated"

mkdir -p "$out"
find "$out" -type f -name '*.ts' ! -name 'index.ts' -delete
cp "$fresh"/*.ts "$out"/
