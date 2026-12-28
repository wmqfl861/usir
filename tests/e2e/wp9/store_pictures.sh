#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Takes the pictures of the app for the two stores (docs/stores/README.md):
#
#   tests/e2e/wp9/store_pictures.sh android <device> <directory>
#   tests/e2e/wp9/store_pictures.sh ios <simulator> <directory>
#
# Builds and installs app/integration_test/stores/pictures.dart, which shows
# one page after the other, with people and messages that are invented. The
# pictures show the whole screen, with a status bar as Google wants it: the
# time and the signs of a full battery and a good network, and nothing else.
# They are <directory>/<language>/<number>-<name>.png, in the order in which a
# store shows them. At the end the app is gone again.

set -euo pipefail

if [ $# -ne 3 ]; then
  echo "usage: $0 <android|ios> <device> <directory>" >&2
  exit 2
fi
pictures="$3"
here="$(cd "$(dirname "$0")" && pwd)"
entry=integration_test/stores/pictures.dart
mkdir -p "$pictures"

case "$1" in
  android)
    serial="$2"
    # shellcheck source=tests/e2e/wp9/emulator.sh
    . "$here/emulator.sh"
    bar() { shell "am broadcast -a com.android.systemui.demo -e command $1" >/dev/null; }
    cleanup() {
      bar exit || true
      shell 'settings delete global sysui_demo_allowed' >/dev/null || true
      timeout 10 "$adb" -s "$serial" uninstall "$package" </dev/null >/dev/null || true
    }
    prepare() {
      (cd "$here/../../../app" && flutter build apk --debug --target-platform "$platform" -t "$entry")
      "$adb" -s "$serial" uninstall "$package" >/dev/null 2>&1 || true
      "$adb" -s "$serial" install "$here/../../../app/build/app/outputs/flutter-apk/app-debug.apk" >/dev/null
      shell 'settings put global sysui_demo_allowed 1'
      bar enter
      bar 'clock -e hhmm 0941'
      bar 'battery -e level 100 -e plugged false'
      bar 'network -e wifi show -e level 4 -e fully true'
      bar 'network -e mobile hide'
      bar 'notifications -e visible false'
      shell "am start -W -n $package/.MainActivity" >/dev/null
    }
    shown() { shell "run-as $package cat cache/shown" 2>/dev/null; }
    go_on() { shell "run-as $package rm cache/shown"; }
    # A PNG file from the emulator has an alpha channel, and Google Play takes none.
    take() { "$adb" -s "$serial" exec-out screencap | "$here/pictures.py" screen >"$1"; }
    ;;
  ios)
    simulator="$2"
    # shellcheck source=tests/e2e/wp9/simulator.sh
    . "$here/simulator.sh"
    app=org.usir.app
    file=
    cleanup() {
      xcrun simctl status_bar "$simulator" clear || true
      xcrun simctl uninstall "$simulator" "$app" >/dev/null 2>&1 || true
    }
    prepare() {
      (cd "$here/../../../app" && flutter build ios --simulator --debug -t "$entry")
      xcrun simctl uninstall "$simulator" "$app" >/dev/null 2>&1 || true
      xcrun simctl install "$simulator" "$here/../../../app/build/ios/iphonesimulator/Runner.app"
      xcrun simctl status_bar "$simulator" override --time 9:41 --batteryState discharging --batteryLevel 100 \
        --dataNetwork wifi --wifiMode active --wifiBars 3 --cellularMode active --cellularBars 4
      xcrun simctl launch "$simulator" "$app" >/dev/null
      file="$(xcrun simctl get_app_container "$simulator" "$app" data)/Library/Caches/shown"
    }
    shown() { cat "$file" 2>/dev/null; }
    go_on() { rm "$file"; }
    # A PNG file from the simulator has an alpha channel, and Apple takes none either.
    take() {
      xcrun simctl io "$simulator" screenshot --type=png --mask=ignored "$1" 2>/dev/null
      "$here/pictures.py" opaque "$1"
    }
    ;;
  *)
    echo "error: neither android nor ios: $1" >&2
    exit 2
    ;;
esac
trap cleanup EXIT

# Whether the app shows a page, or has shown all. What it is goes into $name.
name=
is_ready() { name="$(shown)" && [ -n "$name" ]; }

prepare
last="the start"
while true; do
  until_true 120 is_ready || fail "no picture after $last"
  [ "$name" != end ] || break
  # The keyboard and the marks of a touch go away.
  sleep 2
  mkdir -p "$pictures/$(dirname "$name")"
  take "$pictures/$name.png"
  "$here/pictures.py" check "$pictures/$name.png"
  last="$name"
  go_on
done
