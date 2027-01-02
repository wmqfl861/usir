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
# test is stopped and started again, at most three attempts in all. It is also
# started again when it has not begun because Xcode had no time to tell the tool
# how it builds: that may take a minute, and a Mac on which a simulator has just
# started is slow. The log file keeps every attempt.
#
# A test that has failed is printed at once. GitHub writes the time before it,
# with which tools/ci/failed_steps.py finds it in the phone's own log.
#
# With DEVICE_TEST_RELEASE=android-arm64 or android-x64, on an Android emulator
# only, the app is built for this platform as its packages for users are, see
# in_release.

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

# The tests of this attempt that have failed since it was last asked.
tell_failed() {
  local failed
  failed=$(tail -n "+$first" "$log" | grep ' \[E\]$' || true)
  if [ -n "$failed" ]; then
    tail -n "+$((told + 1))" <<<"$failed"
    told=$(wc -l <<<"$failed")
  fi
}

# In a release build R8 takes out and renames code, Dart is compiled ahead of
# time, and what is in android/app/src/debug is missing. The flutter tool runs
# no tests there: it needs the VM service, which such an app does not have. So
# the app is opened like any other, and the phone's log says how the test goes.
# Not for tests that type: Flutter takes what `enterText` sends only with its
# asserts on, so the text fields stay empty here.
in_release() {
  local adb="${ANDROID_HOME:+$ANDROID_HOME/platform-tools/}adb" limit="${DEVICE_TEST_RELEASE_LIMIT:-600}"
  local package since follow end is_open_by result=
  package="$(sed -n "s/.* appId = '\(.*\)';/\1/p" lib/generated/usir_constants.g.dart)"
  echo '== a release build' >"$log"
  flutter build apk --release --target-platform "$DEVICE_TEST_RELEASE" --target "$test_file" >>"$log" 2>&1
  "$adb" -s "$device" uninstall "$package" >/dev/null 2>&1 || true
  "$adb" -s "$device" install build/app/outputs/flutter-apk/app-release.apk >>"$log" 2>&1

  # Only what the phone says from now on counts.
  since="$("$adb" -s "$device" shell "date '+%m-%d %H:%M:%S.000'" | tr -d '\r')"
  "$adb" -s "$device" logcat -T "$since" -s flutter AndroidRuntime:E libc:F DEBUG:F >>"$log" 2>&1 &
  follow=$!
  "$adb" -s "$device" shell am start -n "$package/org.usir.app.MainActivity" >>"$log" 2>&1
  end=$((SECONDS + limit))
  # A slow phone has not opened it at once.
  is_open_by=$((SECONDS + 60))
  while [ -z "$result" ]; do
    sleep 5
    if grep -q ': All tests passed!' "$log"; then
      result=passed
    elif grep -q ': Some tests failed\.' "$log"; then
      result='some tests failed'
    elif [ -n "$("$adb" -s "$device" shell pidof "$package" </dev/null | tr -d '\r')" ]; then
      is_open_by=0
    elif [ "$SECONDS" -ge "$is_open_by" ]; then
      result='the app is not running any more'
    fi
    if [ -z "$result" ] && [ "$SECONDS" -ge "$end" ]; then
      result="the test did not end within ${limit}s"
    fi
  done
  kill "$follow" 2>/dev/null || true
  "$adb" -s "$device" uninstall "$package" >/dev/null 2>&1 || true
  echo "== $result" >>"$log"
  [ "$result" = passed ] || { echo "error: $result, see $log" >&2; return 1; }
}

if [ -n "${DEVICE_TEST_RELEASE:-}" ]; then
  in_release
  exit
fi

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
  told=0
  while kill -0 "$pid" 2>/dev/null; do
    sleep 5
    tell_failed
    this=$(tail -n "+$first" "$log")
    if grep -q 'Waiting for VM Service port' <<<"$this" && ! grep -q 'VM Service URL on device' <<<"$this"; then
      waited=$((waited + 5))
      [ "$waited" -lt "$limit" ] || break
    fi
  done

  if [ "$waited" -lt "$limit" ]; then
    status=0
    wait "$pid" || status=$?
    tell_failed
    # The tool goes on without an answer in places, and the test may run all the same.
    this=$(tail -n "+$first" "$log")
    if [ "$status" -ne 0 ] && ! grep -q 'VM Service URL on device' <<<"$this" &&
      grep -q 'Unexpected failure to get Xcode build settings' <<<"$this"; then
      echo "== Xcode did not tell the flutter tool in time how it builds" | tee -a "$log"
      continue
    fi
    exit "$status"
  fi
  kill -TERM -- "-$pid" 2>/dev/null || true
  wait "$pid" 2>/dev/null || true
  stop_app
  echo "== the flutter tool waited ${limit}s for the app's VM service, stopped it" | tee -a "$log"
done
echo "error: the test has not begun in $attempts attempts, see $log" | tee -a "$log" >&2
exit 1
