#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Runs an integration test of the app on a device or simulator in
# mobile-build, with `flutter test --verbose` into a log file:
#
#   tools/ci/device-test.sh <device> <test file> <log file>     (in app/)
#
# The flutter tool finds the app's VM service in the device's log. On the
# iOS simulator it sometimes misses the address and waits for ever
# (flutter/flutter#181771; it happened in one of the first two runs here).
# When it has waited $DEVICE_TEST_VM_SERVICE_WAIT seconds (default 180) the
# test is stopped and started again, at most three attempts in all. The log
# file keeps every attempt.

set -euo pipefail

device="$1"
test_file="$2"
log="$3"
limit="${DEVICE_TEST_VM_SERVICE_WAIT:-180}"
attempts=3

# Stops the app the tool left running on the iOS simulator; on Android the
# next attempt force-stops it itself.
stop_app() {
  local plist=build/ios/iphonesimulator/Runner.app/Info.plist
  if [ -f "$plist" ] && command -v xcrun >/dev/null; then
    xcrun simctl terminate "$device" "$(/usr/libexec/PlistBuddy -c 'Print CFBundleIdentifier' "$plist")" \
      >/dev/null 2>&1 || true
  fi
}

: >"$log"
for attempt in $(seq "$attempts"); do
  echo "== attempt $attempt of $attempts" >>"$log"
  first=$(($(wc -l <"$log") + 1))
  # Its own process group, so that stopping it also stops the processes the
  # tool started.
  set -m
  flutter test "$test_file" -d "$device" --reporter expanded --verbose >>"$log" 2>&1 &
  pid=$!
  set +m

  waited=0
  while kill -0 "$pid" 2>/dev/null; do
    sleep 5
    this=$(tail -n "+$first" "$log")
    if grep -q 'Waiting for VM Service port' <<<"$this" && ! grep -q 'VM Service URL on device' <<<"$this"; then
      waited=$((waited + 5))
      [ "$waited" -lt "$limit" ] || break
    fi
  done

  if [ "$waited" -lt "$limit" ]; then
    status=0
    wait "$pid" || status=$?
    exit "$status"
  fi
  kill -TERM -- "-$pid" 2>/dev/null || true
  wait "$pid" 2>/dev/null || true
  stop_app
  echo "== the flutter tool waited ${limit}s for the app's VM service, stopped it" | tee -a "$log"
done
echo "error: the flutter tool did not find the app's VM service in $attempts attempts, see $log" | tee -a "$log" >&2
exit 1
