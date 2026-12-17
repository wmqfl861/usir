#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Shows the logs of tools/ci/device-test.sh in mobile-build: the test's own
# lines, and when the job has not succeeded also the end of each log.
#
#   tools/ci/device-test-log.sh <job status> <log file>...

set -euo pipefail

status="$1"
shift
for log in "$@"; do
  echo "=== $(basename "$log")"
  if [ ! -f "$log" ]; then
    echo "no log: the test did not run"
    continue
  fi
  # The reporter's progress lines ("00:12 +1: ...", "00:30 +1 -1: ..."), the
  # report line of the self-check and the notes of device-test.sh.
  grep -E '[0-9]+:[0-9]{2} \+[0-9]+( ~[0-9]+)?( -[0-9]+)?: |USIR_SELFCHECK|^== ' "$log" || true
  if [ "$status" != "success" ]; then
    echo "--- the end of $log ---"
    tail -n 150 "$log"
  fi
done
