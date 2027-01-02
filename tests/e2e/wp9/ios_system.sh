#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# What the phone does for the app's pages (app/lib/platform/phone_services.dart),
# on an iOS simulator, as far as that goes without a user:
#
#   tests/e2e/wp9/ios_system.sh <simulator> <log file>
#
# Runs app/integration_test/system_ios_test.dart through tools/ci/device-test.sh.
# The app may use the microphone, add to the photos and open its links. Each
# time the test prints a step, this does what comes from outside the app, or
# looks at what has become of it. The Mac gets more addresses meanwhile, for
# which this uses sudo.

set -euo pipefail

if [ $# -ne 2 ]; then
  echo "usage: $0 <simulator> <log file>" >&2
  exit 2
fi
simulator="$1"
log="$(cd "$(dirname "$2")" && pwd)/$(basename "$2")"
root="$(cd "$(dirname "$0")/../../.." && pwd)"
# shellcheck source=tests/e2e/wp9/names.sh
. "$root/tests/e2e/wp9/names.sh"
app="$app_id"
# More that the phone has: one that it loses on the way, and two in one local network. The test
# knows them, too.
address=10.9.8.7
near=(10.9.7.7 10.9.7.8)
screen="$(mktemp)"
test=

cleanup() {
  rm -f "$screen"
  if [ -n "$test" ]; then kill "$test" 2>/dev/null || true; fi
  for one in "$address" "${near[@]}"; do sudo ifconfig lo0 -alias "$one" 2>/dev/null || true; done
}
trap cleanup EXIT

fail() {
  echo "error: $1" >&2
  exit 1
}

# The color in the middle of the screen: how red, green and blue it is, from 0
# to 255 each.
middle() {
  xcrun simctl io "$simulator" screenshot --type=bmp "$screen" >/dev/null 2>&1
  python3 - "$screen" <<'PY'
import struct, sys
data = open(sys.argv[1], "rb").read()
start, = struct.unpack_from("<I", data, 10)
width, height, _, bits = struct.unpack_from("<2i2H", data, 18)
row = (width * bits + 31) // 32 * 4
at = start + abs(height) // 2 * row + width // 2 * (bits // 8)
print(*reversed(data[at:at + 3]))
PY
}

# The PNG files among the photos: those that come with the simulator have
# other formats.
photos() { find "$(xcrun simctl getenv "$simulator" SIMULATOR_SHARED_RESOURCES_DIRECTORY)/Media/DCIM" -iname '*.png' | wc -l; }

# The app's process, nothing when it has none.
process() {
  xcrun simctl spawn "$simulator" launchctl list |
    awk -v job="UIKitApplication:$app" 'index($3, job) == 1 && $1 > 0 { print $1 }'
}

# What the system has written of late about how long the app may live.
fate() {
  xcrun simctl spawn "$simulator" log show --last 2m --style compact \
    --predicate "process == 'runningboardd' AND eventMessage CONTAINS '$app'" |
    grep -i -E 'terminat|timeout|timed-out|permitted|expir' | tail -n 20 || true
}

# As if the user had allowed the app what it asks for.
allow() {
  xcrun simctl privacy "$simulator" grant microphone "$app"
  xcrun simctl privacy "$simulator" grant photos-add "$app"
}

do_step() {
  local red green blue
  case "$1" in
    open-link) xcrun simctl openurl "$simulator" 'usir://u#%E4%B8%80' ;;
    leave-app)
      xcrun simctl launch "$simulator" com.apple.Preferences
      sleep 2
      xcrun simctl launch "$simulator" "$app"
      ;;
    stay-away)
      xcrun simctl launch "$simulator" com.apple.Preferences
      # Longer than the half minute that the system gives the app. An app that is still not done
      # is ended about 50 seconds after it has left the screen. So one that was given no time on a
      # busy computer is back before that, and the test sends it away again.
      sleep 33
      if [ -z "$(process)" ]; then
        [ -z "$(find ~/Library/Logs/DiagnosticReports -name 'Runner-*' -mmin -3)" ] || fail 'the app has crashed'
        ended="$(fate)"
        echo "the system has ended the app: ${ended:=it does not say why}"
        return
      fi
      xcrun simctl launch "$simulator" "$app"
      ;;
    lose-address) sudo ifconfig lo0 -alias "$address" ;;
    see-photo)
      [ "$(photos)" -eq $((photos + 1)) ] || fail 'the picture is not among the photos'
      ;;
    see-green)
      for _ in $(seq 20); do
        read -r red green blue <<<"$(middle)"
        # The screenshot has it in the colors of the phone's screen.
        [ "$green" -gt 200 ] && [ "$red" -lt 150 ] && [ "$blue" -lt 150 ] && return
        sleep 0.5
      done
      fail "the middle of the screen is $red $green $blue"
      ;;
    *) fail 'the test wants what this script does not know' ;;
  esac
}

# As if the user had answered "Open in U社?" for links from simctl before.
xcrun simctl spawn "$simulator" defaults write com.apple.launchservices.schemeapproval \
  'com.apple.CoreSimulator.CoreSimulatorBridge-->usir' "$app"
# Also the simulator ends an app that has the system wait and does not say within
# half a minute that it is done. When the computer is too busy for the app to do
# anything, that is not the app's fault: then all of it once more.
for _ in 1 2; do
  ended=
  # No steps from an earlier run, neither in the log nor among the app's files.
  : >"$log"
  xcrun simctl uninstall "$simulator" "$app" 2>/dev/null || true
  photos="$(photos)"
  sudo ifconfig lo0 alias "$address" netmask 255.255.255.255
  for one in "${near[@]}"; do sudo ifconfig lo0 alias "$one" netmask 255.255.255.0; done
  (cd "$root/app" && exec ../tools/ci/device-test.sh "$simulator" integration_test/system_ios_test.dart "$log") &
  test=$!
  done=0
  while kill -0 "$test" 2>/dev/null; do
    # The test before this one took its app off the simulator, and what the user
    # had allowed that app goes too, now and then only a while later. So until
    # this app is there, again and again; afterwards it could end the app.
    if ! grep -q 'simctl install' "$log"; then
      allow
      sleep 5
      continue
    fi
    step="$(grep -o "USIR_STEP $((done + 1)) [a-z-]*" "$log" 2>/dev/null | head -n 1 | cut -d ' ' -f 3 || true)"
    if [ -z "$step" ]; then
      sleep 0.5
      continue
    fi
    done=$((done + 1))
    echo "step $done: $step"
    do_step "$step"
    [ -z "$ended" ] || continue
    touch "$(xcrun simctl get_app_container "$simulator" "$app" data)/tmp/usir-step-$done"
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
  exit "$status"
fi
[ "$done" -gt 0 ] || fail 'the test had no steps'
echo "$done steps"
