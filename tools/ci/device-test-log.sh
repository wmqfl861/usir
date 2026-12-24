#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Shows the logs of tools/ci/device-test.sh in mobile-build: the test's own
# lines, and when the job has not succeeded also why a build failed, and the
# end of each log.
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
    # Gradle writes hundreds of lines after the reason, so the end of the log
    # does not have it. The tool puts the time before each line, rustc and
    # Kotlin use colours, and Dart writes "Error".
    echo "--- why a build failed, if one did ---"
    sed $'s/\x1b\\[[0-9;]*m//g' "$log" |
      grep -E -A 12 '^(\[[^]]*\] )?(FAILURE: |\* What went wrong|e: |error(\[E[0-9]+\])?: |[^ ]+: (fatal )?[Ee]rror: )' |
      head -n 120 || true
    echo "--- the end of $log ---"
    tail -n 150 "$log"
  fi
done
