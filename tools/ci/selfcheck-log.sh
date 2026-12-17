#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Shows the self-check's log in mobile-build: $RUNNER_TEMP/selfcheck.log,
# written by `flutter test --verbose`. Prints the test's own lines, and when
# the job has not succeeded also the end of the log.
#
#   tools/ci/selfcheck-log.sh <job status>

set -euo pipefail

LOG="${RUNNER_TEMP:-/tmp}/selfcheck.log"
if [ ! -f "$LOG" ]; then
  echo "no self-check log: the self-check did not run"
  exit 0
fi
# The reporter's progress lines ("00:12 +1: ...", "00:30 +1 -1: ...") and
# the report line of the self-check.
grep -E '[0-9]+:[0-9]{2} \+[0-9]+( ~[0-9]+)?( -[0-9]+)?: |USIR_SELFCHECK' "$LOG" || true
if [ "${1:-}" != "success" ]; then
  echo "--- the end of $LOG ---"
  tail -n 150 "$LOG"
fi
