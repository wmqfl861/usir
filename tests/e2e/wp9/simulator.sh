# shellcheck shell=bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# For the scripts that work on an iOS simulator. They set `simulator` to its
# UDID and source this file.
#
# With `start_robot` they get someone who taps on what the system shows
# (ios_robot/Robot.swift): `robot button Allow`, `robot notice 'New message'`.
# `stop_robot` belongs into the script's cleanup.

: "${simulator:?}"
# shellcheck source=tests/e2e/wp9/names.sh
. "$(dirname "${BASH_SOURCE[0]}")/names.sh"
robot_project="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/ios_robot/Robot.xcodeproj"
app_source="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../app" && pwd)"
robot=
desk=
orders=0

fail() {
  echo "error: $1" >&2
  exit 1
}

# until_true <seconds> <command...>
until_true() {
  local end=$((SECONDS + $1))
  shift
  until "$@"; do
    [ "$SECONDS" -lt "$end" ] || return 1
    sleep 0.5
  done
}

# The app's process, nothing when it has none.
process() {
  xcrun simctl spawn "$simulator" launchctl list |
    awk -v job="UIKitApplication:$app_id" 'index($3, job) == 1 && $1 > 0 { print $1 }'
}

# What the system has written of late about how long the app may live. Also the
# simulator ends an app that has the system wait and does not say within half a
# minute that it is done. When the computer is too busy for the app to do
# anything, that is not the app's fault.
fate() {
  xcrun simctl spawn "$simulator" log show --last 2m --style compact \
    --predicate "process == 'runningboardd' AND eventMessage CONTAINS '$app_id'" |
    grep -i -E 'terminat|timeout|timed-out|permitted|expir' | tail -n 20 || true
}

# stay_away: the user goes to another app and comes back. Between that is longer
# than the half minute that the system gives the app: it tells the app after about 26
# seconds that the time is over, and ends one that is not done five seconds later. On
# a busy computer that takes longer, and an app that is away gets no time for seconds
# on end. Fails when the system has ended the app, and says in `ended` what it has
# written about it.
stay_away() {
  xcrun simctl launch "$simulator" com.apple.Preferences
  sleep 33
  if [ -n "$(process)" ]; then
    xcrun simctl launch "$simulator" "$app_id"
    return
  fi
  [ -z "$(find ~/Library/Logs/DiagnosticReports -name 'Runner-*' -mmin -3)" ] || fail 'the app has crashed'
  ended="$(fate)"
  echo "the system has ended the app: ${ended:=it does not say why}"
  [ ! -e "$(temporary_files)/usir-had-time" ] || fail 'the app had time enough to say that it was done'
  return 1
}

# The app's directory for temporary files, also when it is not running.
temporary_files() { echo "$(xcrun simctl get_app_container "$simulator" "$app_id" data)/tmp"; }

# run_with_steps <test file> <log file>: runs an integration test of the app through
# tools/ci/device-test.sh. Each time it prints
#
#   USIR_STEP <number> <what happens>
#
# this has `do_step <what happens>` do that, and then puts a file called
# usir-step-<number> into the app's directory for temporary files. The script has
# `prepare` for what comes before the test, and `allow`, which is called over and
# over until the app is installed. When the system has ended the app on a computer
# that was too busy, all of it goes again, four times at most. It was not the
# computer's fault when the test has left a file called usir-had-time next to these.
# Fails when the test does.
# `stop_test` belongs into the script's cleanup.
test=
ended=
run_with_steps() {
  local log="$2" number step status
  for _ in 1 2 3 4; do
    ended=
    # No steps from an earlier run, neither in the log nor among the app's files.
    : >"$log"
    xcrun simctl uninstall "$simulator" "$app_id" 2>/dev/null || true
    prepare
    (cd "$app_source" && exec ../tools/ci/device-test.sh "$simulator" "$1" "$log") &
    test=$!
    number=1
    while kill -0 "$test" 2>/dev/null; do
      # The test before this one took its app off the simulator, and what the user
      # had allowed that app goes too, now and then only a while later. So until
      # this app is there, again and again; afterwards it could end the app.
      if ! grep -q 'simctl install' "$log"; then
        allow
        sleep 5
        continue
      fi
      step="$(grep -o "USIR_STEP $number [a-z-]*" "$log" 2>/dev/null | head -n 1 | cut -d ' ' -f 3 || true)"
      if [ -z "$step" ]; then
        sleep 0.5
        continue
      fi
      echo "step $number: $step"
      do_step "$step"
      [ -n "$ended" ] || touch "$(temporary_files)/usir-step-$number"
      number=$((number + 1))
    done
    status=0
    wait "$test" || status=$?
    test=
    # The system can also end the app just when it comes back.
    if [ "$status" -ne 0 ] && [ -z "$ended" ]; then
      ended="$(fate | grep -i 'timed-out' || true)"
      [ -z "$ended" ] || echo "the system has ended the app: $ended"
    fi
    [ -n "$ended" ] || break
  done
  if [ "$status" -ne 0 ]; then
    echo "error: the test failed, see $log" >&2
    return 1
  fi
  [ "$number" -gt 1 ] || fail 'the test had no steps'
  echo "$((number - 1)) steps"
}

stop_test() { [ -z "$test" ] || kill "$test" 2>/dev/null || true; }

# Builds the robot and has it wait for orders, which takes a minute or two.
# Its own app is in front then.
start_robot() {
  desk="$(mktemp -d)"
  # xcodebuild hands TEST_RUNNER_DESK to the robot, as DESK.
  TEST_RUNNER_DESK="$desk" xcodebuild test -project "$robot_project" -scheme Robot \
    -destination "id=$simulator" -derivedDataPath "$desk/build" >"$desk/log" 2>&1 &
  robot=$!
  robot home || fail 'the robot does not press the home button'
}

# robot <order...>: fails when there is nothing of the kind.
robot() {
  orders=$((orders + 1))
  # It must not see an order that is only half written.
  echo "$*" >"$desk/order"
  mv "$desk/order" "$desk/$orders"
  until [ -f "$desk/$orders.done" ]; do
    if ! kill -0 "$robot" 2>/dev/null; then
      tail -n 60 "$desk/log" >&2
      fail 'the robot has ended'
    fi
    sleep 0.1
  done
  [ "$(cat "$desk/$orders.done")" = yes ]
}

stop_robot() {
  [ -n "$desk" ] || return 0
  if kill "$robot" 2>/dev/null; then wait "$robot" 2>/dev/null || true; fi
  rm -rf "${desk:?}"
  desk=
}
