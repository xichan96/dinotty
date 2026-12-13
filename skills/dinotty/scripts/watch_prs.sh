#!/usr/bin/env bash
# Watch a repo's open PRs and one Dinotty pane; exiting wakes the manager.
#
# Usage:
#   watch_prs.sh <owner/repo> <pane_id> [timeout_minutes] [interval_seconds]
#
# Environment:
#   DINOTTY_BIN   dinotty executable (defaults to `dinotty` on PATH)
#   GH_BIN        gh executable (defaults to `gh`; use an absolute path if absent from PATH)
#
# Exit conditions:
#   1) any open PR has a FAILURE/CANCELLED/ERROR check (may be a stale result from an old base; check head and run time after waking)
#   2) the pane has gone 3 ticks without "esc to interrupt" and every open PR's checks are terminal (may be idle, may be stalled)
#   3) there are no open PRs
#   4) timeout
#
# Key points: when a gh call fails, treat the checks as "not finished" (unknown != terminal) to avoid
#             false positives from transient failures; "no esc to interrupt" alone is not an idle signal
#             (long commands hide it too).
set -u

REPO=${1:?usage: watch_prs.sh <owner/repo> <pane_id> [timeout_minutes] [interval_seconds]}
PANE=${2:?pane_id required}
TIMEOUT_MIN=${3:-120}
INTERVAL=${4:-300}
DINOTTY_BIN=${DINOTTY_BIN:-dinotty}
GH_BIN=${GH_BIN:-gh}

deadline=$(( $(date +%s) + TIMEOUT_MIN * 60 ))
idle=0
nums=""

while [ "$(date +%s)" -lt "$deadline" ]; do
  nums=$("$GH_BIN" -R "$REPO" pr list --state open --json number --jq '.[].number' 2>/dev/null)
  if [ -z "$nums" ]; then
    echo "NO OPEN PRS at $(date +%H:%M:%S)"
    exit 0
  fi

  running=0
  failed=0
  for n in $nums; do
    # Unknown/failed lookups count as "not finished".
    c=$("$GH_BIN" -R "$REPO" pr checks "$n" --json state --jq \
      '[.[] | select(.state != "SUCCESS" and .state != "FAILURE" and .state != "SKIPPED" and .state != "CANCELLED" and .state != "ERROR")] | length' 2>/dev/null)
    [ "${c:-1}" -gt 0 ] && running=1

    f=$("$GH_BIN" -R "$REPO" pr checks "$n" --json state --jq \
      '[.[] | select(.state == "FAILURE" or .state == "CANCELLED" or .state == "ERROR")] | length' 2>/dev/null)
    [ "${f:-0}" -gt 0 ] && failed=1
  done

  if [ "$failed" -eq 1 ]; then
    echo "CI FAILURE at $(date +%H:%M:%S) open=[$nums]"
    "$DINOTTY_BIN" screen "$PANE" 2>/dev/null | tail -15
    exit 0
  fi

  txt=$("$DINOTTY_BIN" screen "$PANE" 2>/dev/null | tail -3)
  if printf '%s' "$txt" | grep -q 'esc to interrupt'; then
    idle=0
  else
    idle=$((idle + 1))
  fi

  if [ "$idle" -ge 3 ] && [ "$running" -eq 0 ]; then
    echo "IDLE, CHECKS TERMINAL at $(date +%H:%M:%S) open=[$nums]"
    "$DINOTTY_BIN" screen "$PANE" 2>/dev/null | tail -15
    exit 0
  fi

  sleep "$INTERVAL"
done

echo "TIMEOUT ${TIMEOUT_MIN}m at $(date +%H:%M:%S) open=[$nums] running=$running"