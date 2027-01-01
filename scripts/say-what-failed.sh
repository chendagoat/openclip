#!/usr/bin/env bash
# Runs tests on a build server, and has GitHub show what failed next to the step, also to people who
# can't open the log:
#
#   scripts/say-what-failed.sh cargo test --workspace
set -uo pipefail
log=$(mktemp)
"$@" 2>&1 | tee "$log"
status=$?
if [ "$status" != 0 ]; then
  # From the first failure on: its name, what it said and where.
  grep -nE 'FAILED|panicked at|^error' -A 4 "$log" | head -n 60 | sed 's/%/%25/g; s/\r//g' |
    awk '{ printf "%s%%0A", $0 }' | sed 's/^/::error::/'
  echo
fi
exit "$status"
