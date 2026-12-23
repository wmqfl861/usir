#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Android reads the message of a push without the app and without Flutter:
#
#   tests/e2e/wp9/android_notice.sh <device> <debug apk>
#
# Installs the app, opens it once and ends it. Then a broadcast that names a
# message stands in for the push: it starts the app's process anew, only for
# the core library (PushStandIn.kt, in debug builds). At the end the app is
# gone again.

set -euo pipefail

if [ $# -ne 2 ]; then
  echo "usage: $0 <device> <debug apk>" >&2
  exit 2
fi
serial="$1"
apk="$2"
adb="${ANDROID_HOME:+$ANDROID_HOME/platform-tools/}adb"
package=org.usir.app
# Nobody is logged in.
expected=not_set_up

step=
limit=30
on_device() { timeout "$limit" "$adb" -s "$serial" "$@" </dev/null; }
shell() { on_device shell "$@" | tr -d '\r'; }

cleanup() {
  local status=$?
  [ "$status" -eq 0 ] || echo "error: stopped at: $step (status $status)" >&2
  limit=10
  on_device uninstall "$package" >/dev/null || true
}
trap cleanup EXIT

step="installing the app"
limit=120
on_device install -r -t "$apk" >/dev/null
limit=30
step="opening the app"
shell am start -W -n "$package/.MainActivity" >/dev/null
shell input keyevent HOME
step="ending the app"
shell "run-as $package kill -9 \$(pidof $package)"

step="sending the broadcast"
on_device logcat -c
shell "am broadcast -n $package/.PushStandIn --es room_id '!room:a.usir.test' --es event_id '\$event'" >/dev/null
step="waiting for the outcome"
outcome=
for _ in $(seq 20); do
  outcome="$(shell logcat -d -v raw -s usir-notice:I | grep -v '^-' || true)"
  [ -z "$outcome" ] || break
  sleep 1
done
echo "the outcome: ${outcome:-none}"
if [ "$outcome" != "$expected" ]; then
  echo "error: expected $expected" >&2
  shell logcat -d -t 200 "*:W" >&2 || true
  exit 1
fi
