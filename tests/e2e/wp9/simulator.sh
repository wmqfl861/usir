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
