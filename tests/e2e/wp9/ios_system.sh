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
# shellcheck source=tests/e2e/wp9/simulator.sh
. "$root/tests/e2e/wp9/simulator.sh"
# More that the phone has: one that it loses on the way, and two in one local network. The test
# knows them, too.
address=10.9.8.7
near=(10.9.7.7 10.9.7.8)
screen="$(mktemp)"

cleanup() {
  rm -f "$screen"
  stop_test
  for one in "$address" "${near[@]}"; do sudo ifconfig lo0 -alias "$one" 2>/dev/null || true; done
}
trap cleanup EXIT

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

# As if the user had allowed the app what it asks for.
allow() {
  xcrun simctl privacy "$simulator" grant microphone "$app_id"
  xcrun simctl privacy "$simulator" grant photos-add "$app_id"
}

do_step() {
  local red green blue
  case "$1" in
    open-link) xcrun simctl openurl "$simulator" 'usir://u#%E4%B8%80' ;;
    leave-app)
      xcrun simctl launch "$simulator" com.apple.Preferences
      sleep 2
      xcrun simctl launch "$simulator" "$app_id"
      ;;
    # When the system ends the app, the test ends with it.
    stay-away) stay_away || true ;;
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

prepare() {
  photos="$(photos)"
  sudo ifconfig lo0 alias "$address" netmask 255.255.255.255
  for one in "${near[@]}"; do sudo ifconfig lo0 alias "$one" netmask 255.255.255.0; done
}

# As if the user had answered "Open in U社?" for links from simctl before.
xcrun simctl spawn "$simulator" defaults write com.apple.launchservices.schemeapproval \
  'com.apple.CoreSimulator.CoreSimulatorBridge-->usir' "$app_id"
run_with_steps integration_test/system_ios_test.dart "$log"
