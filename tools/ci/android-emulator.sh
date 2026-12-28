#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# A headless Android emulator on a GitHub Linux runner (x86_64 with KVM):
#
#   tools/ci/android-emulator.sh start   install the system image, create the AVD, boot it
#   tools/ci/android-emulator.sh log     when a test has failed: what the emulator said last, and
#                                        what the phone logged about our apps (phone_log.py)
#   tools/ci/android-emulator.sh stop
#
# The emulator is emulator-5554. Its log goes to $EMULATOR_LOG (default
# $RUNNER_TEMP/emulator.log); when it exits or has not booted after
# $EMULATOR_BOOT_LIMIT seconds (default 600), start prints the end of the log
# and fails.
#
# With $EMULATOR_POSTER, a PNG file, start gives the emulator a camera on the
# back that looks at this picture: it hangs 1.2 metres in front of it, 0.6
# metres wide and high. The emulator draws what the camera sees while an app
# has it on. Without it there is no such camera.
#
# $ANDROID_EMULATOR_API is the version of Android (default 36, the one that
# the app is made for, Flutter's targetSdkVersion: Android has rules that hold
# only for such an app on such a phone), and $ANDROID_EMULATOR_IMAGE the kind
# of its system image: google_apis (default), or default, which has nothing of
# Google's and is much the faster one with Android 7. $EMULATOR_MEMORY is the
# memory of the phone in MB (default 4096): Android 7 does not start with so
# much, and with 2048 it does. For Android 7, start also changes the adb of the
# SDK, see install_from_file, and takes a coarser screen, see fewer_pixels.

set -euo pipefail

API="${ANDROID_EMULATOR_API:-36}"
IMAGE="system-images;android-$API;${ANDROID_EMULATOR_IMAGE:-google_apis};x86_64"
SDK="${ANDROID_HOME:-${ANDROID_SDK_ROOT:?neither ANDROID_HOME nor ANDROID_SDK_ROOT is set}}"
SDKMANAGER="$SDK/cmdline-tools/latest/bin/sdkmanager"
AVDMANAGER="$SDK/cmdline-tools/latest/bin/avdmanager"
EMULATOR="$SDK/emulator/emulator"
ADB="$SDK/platform-tools/adb"
LOG="${EMULATOR_LOG:-${RUNNER_TEMP:-/tmp}/emulator.log}"
BOOT_LIMIT="${EMULATOR_BOOT_LIMIT:-600}" # seconds
PORT=5554
SERIAL="emulator-$PORT"

# on_device <seconds> <command...>: an adb shell hangs at times while the
# emulator starts, so each one has a limit.
on_device() { timeout "$1" "$ADB" -s "$SERIAL" shell "${@:2}" | tr -d '\r'; }

# Puts $EMULATOR_POSTER into the room that the emulator's camera shows. The
# camera stands at 0 0 0 there and looks along -z.
hang_poster() {
  local rooms="$SDK/emulator/resources" posters
  if ! compgen -G "$rooms/*.posters" >/dev/null; then
    echo "error: this emulator has no room for its camera in $rooms" >&2
    exit 1
  fi
  cp "$EMULATOR_POSTER" "$rooms/in-front.png"
  for posters in "$rooms"/*.posters; do
    grep -q '^poster in-front$' "$posters" || cat >>"$posters" <<'POSTER'

poster in-front
size 0.6 0.6
position 0 0 -1.2
rotation 0 0 0
default in-front.png
POSTER
  done
}

# adb streams an app to the phone while the phone installs it. On Android 7 the
# program that takes it there ends at once every now and then, and adb waits for
# ever: 9 of 28 installs. From a file on the phone all 28 went well. The flutter
# tool has no setting for that, so adb itself does it.
install_from_file() {
  [ ! -e "$ADB.real" ] || return 0
  mv "$ADB" "$ADB.real"
  cat >"$ADB" <<'ADB'
#!/usr/bin/env bash
# Put here by tools/ci/android-emulator.sh.
if [ "${1:-}" = -s ] && [ "${3:-}" = install ]; then
  set -- "$1" "$2" install --no-streaming "${@:4}"
fi
exec "$0.real" "$@"
ADB
  chmod +x "$ADB"
}

# The screen of the Pixel 6, with everything in the same place, on less than half
# of its pixels: phones had no more when Android 7 was new. The tests of the
# pages take a fifth less time. With all the pixels the system itself crashed
# once, while it copied a picture of the whole screen.
fewer_pixels() {
  local config="$ANDROID_AVD_HOME/usir.avd/config.ini"
  sed -i -E '/^(hw\.lcd\.(width|height|density) *=|skin\.)/d' "$config"
  printf '%s\n' hw.lcd.width=720 hw.lcd.height=1600 hw.lcd.density=280 >>"$config"
}

fail() {
  echo "error: $1, the end of $LOG:" >&2
  tail -n 60 "$LOG" >&2 || true
  exit 1
}

start() {
  if [ -n "${EMULATOR_POSTER:-}" ] && [ ! -f "$EMULATOR_POSTER" ]; then
    echo "error: there is no picture at $EMULATOR_POSTER" >&2
    exit 1
  fi
  # GitHub's documented rule that gives the runner user access to KVM.
  echo 'KERNEL=="kvm", GROUP="kvm", MODE="0666", OPTIONS+="static_node=kvm"' |
    sudo tee /etc/udev/rules.d/99-kvm4all.rules >/dev/null
  sudo udevadm control --reload-rules
  sudo udevadm trigger --name-match=kvm
  # The emulator's QEMU links PulseAudio's client library even with
  # -no-audio, and the runner image does not have it.
  if [ ! -e /usr/lib/x86_64-linux-gnu/libpulse.so.0 ]; then
    sudo apt-get update -qq
    sudo apt-get install -y -qq --no-install-recommends libpulse0 >/dev/null
  fi
  # On the runner avdmanager put the AVD where the emulator did not look
  # (it searches $ANDROID_AVD_HOME, then $ANDROID_SDK_HOME/avd, then
  # ~/.android/avd): give both the same directory.
  export ANDROID_AVD_HOME="${ANDROID_AVD_HOME:-$HOME/.android/avd}"
  mkdir -p "$ANDROID_AVD_HOME"

  yes | "$SDKMANAGER" --licenses >/dev/null || true
  "$SDKMANAGER" --install emulator platform-tools "$IMAGE" >/dev/null
  echo no | "$AVDMANAGER" create avd --force --name usir --package "$IMAGE" --device pixel_6 >/dev/null

  # Libraries QEMU cannot find, all of them: the loader stops at the first.
  LD_LIBRARY_PATH="$SDK/emulator/lib64:$SDK/emulator/lib64/qt/lib" \
    ldd "$SDK/emulator/qemu/linux-x86_64/qemu-system-x86_64" 2>/dev/null | grep 'not found' || true
  "$EMULATOR" -version 2>&1 | sed -n 1p || true
  # Prints whether KVM is usable; the x86_64 image does not run without it.
  "$EMULATOR" -accel-check || true
  # The newer versions are called 37.0 and the like.
  if [ "${API%%.*}" -lt 26 ]; then
    install_from_file
    fewer_pixels
  fi
  "$ADB" start-server
  local camera=()
  if [ -n "${EMULATOR_POSTER:-}" ]; then
    hang_poster
    camera=(-camera-back virtualscene)
    # Without this the emulator itself ends ("Unknown format: 0x18") as soon as an app on
    # Android 9 reads what the camera sees.
    [ "$API" != 28 ] || camera+=(-feature -YUV420888toNV21)
  fi

  nohup "$EMULATOR" -avd usir -port "$PORT" -no-window -no-audio -no-boot-anim -no-snapshot -no-metrics \
    -gpu swiftshader_indirect -memory "${EMULATOR_MEMORY:-4096}" -cores 2 "${camera[@]}" >"$LOG" 2>&1 &
  local pid=$!

  # Polls instead of `adb wait-for-device`, which waits for ever when the
  # emulator has already exited.
  local begin=$SECONDS
  until [ "$(on_device 10 getprop sys.boot_completed 2>/dev/null)" = "1" ]; do
    kill -0 "$pid" 2>/dev/null || fail "the emulator exited"
    [ $((SECONDS - begin)) -lt "$BOOT_LIMIT" ] || fail "the emulator did not boot in $BOOT_LIMIT seconds"
    sleep 5
  done
  local waited=$((SECONDS - begin))
  # Animations only slow the tests down.
  for setting in window_animation_scale transition_animation_scale animator_duration_scale; do
    on_device 60 settings put global "$setting" 0
  done
  # Android ends an app that hangs or crashes at once, without a window about
  # it. Nobody taps on that window here, and it covers the app that a test
  # looks at: the system UI itself hangs at times when it has just started.
  # Android 7 does not know this setting.
  on_device 60 settings put global hide_error_dialogs 1
  # Holds what log and stop print at the end of a long run.
  on_device 60 logcat -G 16M || true
  on_device 60 logcat -b events -G 8M || true
  echo "$SERIAL booted in about ${waited}s: Android $(on_device 60 getprop ro.build.version.release) (API $API)," \
    "$(on_device 60 wm size | sed 's/.*: //') pixels"
}

# Only members of the repository can download the files that a run keeps. Its log anybody reads.
log() {
  local here app
  here="$(cd "$(dirname "$0")" && pwd)"
  app="$(sed -n "s/.* appId = '\(.*\)';/\1/p" "$here/../../app/lib/generated/usir_constants.g.dart")"
  tail -n 200 "$LOG" || true
  on_device 120 logcat -d -v threadtime | "$here/phone_log.py" "$app" || true
}

# Prints which apps hung or crashed since the start, a line each.
stop() {
  echo "hung (am_anr) or crashed (am_crash) meanwhile:"
  on_device 30 logcat -b events -d -v time -s am_anr:V am_crash:V | grep -v '^-' | cut -c1-300 || true
  "$ADB" -s "$SERIAL" emu kill >/dev/null 2>&1 || true
}

case "${1:-}" in
  start) start ;;
  log) log ;;
  stop) stop ;;
  *)
    echo "usage: $0 start|log|stop" >&2
    exit 2
    ;;
esac
