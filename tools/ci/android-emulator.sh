#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# A headless Android emulator on a GitHub Linux runner (x86_64 with KVM):
#
#   tools/ci/android-emulator.sh start   install the system image, create the AVD, boot it
#   tools/ci/android-emulator.sh stop
#
# The emulator's log goes to $EMULATOR_LOG (default $RUNNER_TEMP/emulator.log).

set -euo pipefail

API="${ANDROID_EMULATOR_API:-35}"
IMAGE="system-images;android-$API;google_apis;x86_64"
SDK="${ANDROID_HOME:-${ANDROID_SDK_ROOT:?neither ANDROID_HOME nor ANDROID_SDK_ROOT is set}}"
SDKMANAGER="$SDK/cmdline-tools/latest/bin/sdkmanager"
AVDMANAGER="$SDK/cmdline-tools/latest/bin/avdmanager"
EMULATOR="$SDK/emulator/emulator"
ADB="$SDK/platform-tools/adb"
LOG="${EMULATOR_LOG:-${RUNNER_TEMP:-/tmp}/emulator.log}"

start() {
  # GitHub's documented rule that gives the runner user access to KVM.
  echo 'KERNEL=="kvm", GROUP="kvm", MODE="0666", OPTIONS+="static_node=kvm"' |
    sudo tee /etc/udev/rules.d/99-kvm4all.rules >/dev/null
  sudo udevadm control --reload-rules
  sudo udevadm trigger --name-match=kvm

  yes | "$SDKMANAGER" --licenses >/dev/null || true
  "$SDKMANAGER" --install emulator platform-tools "$IMAGE" >/dev/null
  echo no | "$AVDMANAGER" create avd --force --name usir --package "$IMAGE" --device pixel_6 >/dev/null

  nohup "$EMULATOR" -avd usir -no-window -no-audio -no-boot-anim -no-snapshot \
    -gpu swiftshader_indirect -memory 4096 -cores 2 >"$LOG" 2>&1 &

  "$ADB" wait-for-device
  local waited=0
  until [ "$("$ADB" shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" = "1" ]; do
    if [ "$waited" -ge 600 ]; then
      echo "error: the emulator did not boot in 10 minutes, see $LOG" >&2
      exit 1
    fi
    sleep 5
    waited=$((waited + 5))
  done
  # Animations only slow the tests down.
  for setting in window_animation_scale transition_animation_scale animator_duration_scale; do
    "$ADB" shell settings put global "$setting" 0
  done
  echo "emulator booted in about ${waited}s: $("$ADB" shell getprop ro.build.version.release | tr -d '\r') (API $API)"
}

stop() {
  "$ADB" emu kill >/dev/null 2>&1 || true
}

case "${1:-}" in
  start) start ;;
  stop) stop ;;
  *)
    echo "usage: $0 start|stop" >&2
    exit 2
    ;;
esac
