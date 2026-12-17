#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# A headless Android emulator on a GitHub Linux runner (x86_64 with KVM):
#
#   tools/ci/android-emulator.sh start   install the system image, create the AVD, boot it
#   tools/ci/android-emulator.sh stop
#
# The emulator is emulator-5554. Its log goes to $EMULATOR_LOG (default
# $RUNNER_TEMP/emulator.log); when it exits or does not boot in 10 minutes,
# start prints the end of the log and fails.

set -euo pipefail

API="${ANDROID_EMULATOR_API:-35}"
IMAGE="system-images;android-$API;google_apis;x86_64"
SDK="${ANDROID_HOME:-${ANDROID_SDK_ROOT:?neither ANDROID_HOME nor ANDROID_SDK_ROOT is set}}"
SDKMANAGER="$SDK/cmdline-tools/latest/bin/sdkmanager"
AVDMANAGER="$SDK/cmdline-tools/latest/bin/avdmanager"
EMULATOR="$SDK/emulator/emulator"
ADB="$SDK/platform-tools/adb"
LOG="${EMULATOR_LOG:-${RUNNER_TEMP:-/tmp}/emulator.log}"
PORT=5554
SERIAL="emulator-$PORT"

fail() {
  echo "error: $1, the end of $LOG:" >&2
  tail -n 60 "$LOG" >&2 || true
  exit 1
}

start() {
  # GitHub's documented rule that gives the runner user access to KVM.
  echo 'KERNEL=="kvm", GROUP="kvm", MODE="0666", OPTIONS+="static_node=kvm"' |
    sudo tee /etc/udev/rules.d/99-kvm4all.rules >/dev/null
  sudo udevadm control --reload-rules
  sudo udevadm trigger --name-match=kvm

  yes | "$SDKMANAGER" --licenses >/dev/null || true
  "$SDKMANAGER" --install emulator platform-tools "$IMAGE" >/dev/null
  echo no | "$AVDMANAGER" create avd --force --name usir --package "$IMAGE" --device pixel_6 >/dev/null

  "$EMULATOR" -version 2>&1 | sed -n 1p || true
  # Prints whether KVM is usable; the x86_64 image does not run without it.
  "$EMULATOR" -accel-check || true
  "$ADB" start-server

  nohup "$EMULATOR" -avd usir -port "$PORT" -no-window -no-audio -no-boot-anim -no-snapshot -no-metrics \
    -gpu swiftshader_indirect -memory 4096 -cores 2 >"$LOG" 2>&1 &
  local pid=$!

  # Polls instead of `adb wait-for-device`, which waits for ever when the
  # emulator has already exited.
  local waited=0
  until [ "$("$ADB" -s "$SERIAL" shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" = "1" ]; do
    kill -0 "$pid" 2>/dev/null || fail "the emulator exited"
    [ "$waited" -lt 600 ] || fail "the emulator did not boot in 10 minutes"
    sleep 5
    waited=$((waited + 5))
  done
  # Animations only slow the tests down.
  for setting in window_animation_scale transition_animation_scale animator_duration_scale; do
    "$ADB" -s "$SERIAL" shell settings put global "$setting" 0
  done
  echo "$SERIAL booted in about ${waited}s: Android $("$ADB" -s "$SERIAL" shell getprop ro.build.version.release | tr -d '\r') (API $API)"
}

stop() {
  "$ADB" -s "$SERIAL" emu kill >/dev/null 2>&1 || true
}

case "${1:-}" in
  start) start ;;
  stop) stop ;;
  *)
    echo "usage: $0 start|stop" >&2
    exit 2
    ;;
esac
