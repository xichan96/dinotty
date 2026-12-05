#!/usr/bin/env bash
# Fail if frontend/src/types/generated/ is stale relative to the Rust types.
#
# A fresh generation is written to a scratch directory and compared with the
# committed files; the working tree is not touched. Comparing two trees rather
# than asking `git diff` catches all three kinds of staleness:
#
#   - a type whose shape changed;
#   - a type that is exported but was never committed (an untracked file,
#     which `git diff` does not see);
#   - a type that is no longer exported (its file is not regenerated, so it
#     would linger in the repository as an orphan).
#
# `index.ts` is the hand-written barrel and is not compared.
set -euo pipefail

cd "$(dirname "$0")/.."
generated="frontend/src/types/generated"

scratch="$(mktemp -d)"
trap 'rm -rf "$scratch"' EXIT

# Generate into the scratch area instead of the repository.
bash scripts/gen-types.sh "$scratch/fresh"

# -x keeps the barrel out of the comparison; diff exits 1 when the trees differ.
if ! diff -r -x 'index.ts' "$generated" "$scratch/fresh" >&2; then
  {
    echo
    echo "Generated TypeScript bindings are stale (< committed, > fresh generation)."
    echo "Run scripts/gen-types.sh, then commit the directory:"
    echo "  git add -A $generated"
  } >&2
  exit 1
fi
