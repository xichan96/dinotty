#!/usr/bin/env bash
# Fail if frontend/src/types/generated/ is stale relative to the Rust types.
set -euo pipefail

cd "$(dirname "$0")/.."
bash scripts/gen-types.sh

if ! git diff --quiet -- frontend/src/types/generated; then
  echo "Generated TypeScript bindings are stale. Re-run scripts/gen-types.sh and commit the result." >&2
  git diff -- frontend/src/types/generated >&2
  exit 1
fi
