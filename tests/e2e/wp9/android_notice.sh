#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Android gets a push while the app is not running:
#
#   tests/e2e/wp9/android_notice.sh <device> <debug apk>
#
# Installs the app, opens it once and ends it. Then a push arrives for this
# phone, encrypted like those of the push gateway (PushStandIn.kt, in debug
# builds). It starts the app's process anew, without its window and without
# Flutter: the core library reads the push and then the message, and a
# notification comes up, which opens the app. At the end the app is gone
# again.

set -euo pipefail

if [ $# -ne 2 ]; then
  echo "usage: $0 <device> <debug apk>" >&2
  exit 2
fi
serial="$1"
apk="$2"
# shellcheck source=tests/e2e/wp9/emulator.sh
. "$(dirname "$0")/emulator.sh"
# Nobody is logged in.
expected='a message: not_set_up'

cleanup() { timeout 10 "$adb" -s "$serial" uninstall "$package" </dev/null >/dev/null || true; }
trap cleanup EXIT

outcome() { shell 'logcat -d -v raw -s usir-push:I' | grep -v '^-' || true; }
has_outcome() { [ -n "$(outcome)" ]; }
# Ends the app like a system that is short of memory.
has_ended() { shell "am kill --user 0 $package" && [ -z "$(shell "pidof $package")" ]; }

# With every permission that a user could give it: to show notifications.
timeout 120 "$adb" -s "$serial" install -r -t -g "$apk" </dev/null >/dev/null || fail 'the app is not installed'
shell "am start -W -n $package/.MainActivity" >/dev/null
shell 'input keyevent HOME'
until_true 20 not_in_front "$package/" || fail 'the home screen does not open'
until_true 20 has_ended || fail 'the app does not end'

shell 'logcat -c' || true
push '!room:a.usir.test' event
until_true 20 has_outcome || fail 'nothing has read the push'
echo "the outcome: $(outcome)"
[ "$(outcome)" = "$expected" ] || fail "expected: $expected"
until_true 20 has_notice || fail 'no notification'

tap_notice
until_true 30 in_front "$package/" || fail 'the notification does not open the app'
until_true 20 has_no_notice || fail 'the notification is still there'
echo 'the notification opened the app'
