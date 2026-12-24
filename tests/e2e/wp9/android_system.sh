#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# What the phone does for the app's pages (app/lib/platform/phone_services.dart),
# on an Android emulator:
#
#   tests/e2e/wp9/android_system.sh <device> <log file>
#
# Runs app/integration_test/system_test.dart through tools/ci/device-test.sh
# and does what a user does each time the test prints a step: opens links,
# types the PIN, chooses files and a picture, looks at the screen. At the end
# the emulator has no PIN and no picture and is in its networks again.

set -euo pipefail

if [ $# -ne 2 ]; then
  echo "usage: $0 <device> <log file>" >&2
  exit 2
fi
serial="$1"
log="$(realpath -m "$2")"
root="$(cd "$(dirname "$0")/../../.." && pwd)"
# shellcheck source=tests/e2e/wp9/emulator.sh
. "$root/tests/e2e/wp9/emulator.sh"
pin=2580
# Android 11 looks at new files only under this name of the place.
pictures=/storage/emulated/0/Pictures
# What the dialogs show of one: when it was taken, or its name, on Android 11
# with its size.
a_picture='photo taken on .*|usir-test\.[a-z]*(, .*)?'
test=

cleanup() {
  networks enable >/dev/null 2>&1 || true
  shell "locksettings clear --old $pin; rm -f $pictures/usir-test.*" >/dev/null 2>&1 || true
  if [ -n "$test" ]; then kill "$test" 2>/dev/null || true; fi
}
trap cleanup EXIT

# Without waiting (-W): Android 8 waits for ever for an activity that only
# passes the link on.
open_link() { shell "am start -a android.intent.action.VIEW -c android.intent.category.BROWSABLE -d '$1' ${2:-}" >/dev/null; }

# networks <enable|disable>: all of the phone's.
networks() {
  local as=
  # There the shell may not switch the Wi-Fi.
  if [ "$api" -lt 28 ]; then as='su 0 '; fi
  shell "${as}svc wifi $1; svc data $1"
}

# choose <regular expression>: taps that text in a dialog until the dialog closes.
# The first tap can miss while the list is still moving.
choose() {
  until_true 30 not_in_front "$package/" || fail 'no dialog'
  for _ in 1 2 3; do
    tap "$1"
    until_true 10 in_front "$package/" && return
  done
  fail 'the dialog is still there'
}

# Chooses the first two of the pictures that a dialog shows.
choose_two_pictures() {
  local at=() place finish='(add|done)( \([0-9]+\))?'
  until_true 30 not_in_front "$package/" || fail 'no dialog'
  for _ in $(seq 20); do
    mapfile -t at <<<"$(places "$a_picture")"
    [ "${#at[@]}" -ge 2 ] && break
    sleep 1
  done
  [ "${#at[@]}" -ge 2 ] || fail 'the dialog shows no two pictures'
  sleep 1
  read -ra place <<<"${at[0]}"
  if grep -qiE ' photo taken on ' <<<"$(screen_text)"; then
    touch "${place[@]}"
  else
    # The older dialog lets the user choose several once they have held one.
    # What it calls "Done" there drops the choice.
    hold "${place[@]}"
    finish='open|select'
  fi
  sleep 1
  read -ra place <<<"${at[1]}"
  touch "${place[@]}"
  choose "$finish"
}

# The color in the middle of the screen, as in "00ff00". Up to Android 11 the
# whole screenshot is refused while the screen shows something secret.
middle() {
  timeout 60 "$adb" -s "$serial" exec-out screencap 2>/dev/null </dev/null | python3 -c '
import struct, sys
data = sys.stdin.buffer.read()
if len(data) < 1000:
    sys.exit(print("refused"))
width, height = struct.unpack("<2I", data[:8])
at = len(data) - 4 * (width * height - height // 2 * width - width // 2)
print(data[at:at + 3].hex())
'
}
is_green() { [ "$(middle)" = 00ff00 ]; }

# Whether some of the screen is green. In the list of recent apps the app's
# picture is not always in the middle.
shows_green() {
  timeout 60 "$adb" -s "$serial" exec-out screencap 2>/dev/null </dev/null |
    python3 -c 'import sys; sys.exit(sys.stdin.buffer.read().count(b"\0\xff\0\xff") < 1000)'
}

# The phone's own word on whether it takes a PIN to use it.
is_locked() { grep -q 'deviceLocked=1' <<<"$(shell 'dumpsys trust')"; }
is_unlocked() { ! is_locked; }

# From the home screen: opened from the app, the list shows the app itself, still
# running, and not the picture that the system keeps of it.
recent_apps() {
  shell 'input keyevent HOME'
  until_true 20 not_in_front "$package/" || fail 'the home screen does not open'
  sleep 2
  shell 'input keyevent APP_SWITCH'
  until_true 20 lists_app || fail 'the app is not in the list of recent apps'
  sleep 1
}
# Android 11 shows no names there, only what can be done with the app that was
# used last.
lists_app() { grep -qE 'U社| Screenshot$' <<<"$(screen_text)"; }

# put_picture <color> <name>: one more for the user, made by pictures.py.
put_picture() {
  local file
  file="$(mktemp)"
  python3 "$root/tests/e2e/wp9/pictures.py" "$1" >"$file"
  # Android 11 has its storage only a while after it has started.
  until_true 60 timeout 60 "$adb" -s "$serial" push "$file" "$pictures/$2" </dev/null >/dev/null 2>&1 ||
    fail 'the picture is not on the phone'
  rm "$file"
  until_true 60 lists_picture "$2" || fail 'the phone does not list the picture'
}

# lists_picture <name>: whether the phone knows of it. It has to be told, and
# just after its start it can miss that.
lists_picture() {
  shell "am broadcast -a android.intent.action.MEDIA_SCANNER_SCAN_FILE -d file://$pictures/$1" >/dev/null
  sleep 1
  grep -qF "_display_name=$1" <<<"$(shell 'content query --uri content://media/external/images/media --projection _display_name')"
}

# The system holds this lock while a window keeps the screen on.
stays_on() { grep -q 'SCREEN_BRIGHT_WAKE_LOCK.*WindowManager' <<<"$(shell 'dumpsys power')"; }
goes_off() { ! stays_on; }

do_step() {
  case "$1" in
    open-links)
      # The system opens a website's links in the app only once the website has
      # said so. Here nobody asks it: there is none.
      if [ "$api" -ge 31 ]; then
        shell "pm set-app-links --package $package 1 usir.example"
      else
        shell "pm set-app-link $package always"
      fi
      # Android 8 hands over links that come at once in any order.
      open_link 'usir://u#%E4%B8%80'
      sleep 2
      open_link 'usir://oidc' "--es fragment 'state=a&id_token=b%2Bc'"
      sleep 2
      open_link 'https://usir.example/c#two'
      sleep 2
      ;;
    see-browser)
      until_true 60 not_in_front "$package" || fail 'no browser'
      echo "the browser: $(front)"
      ;;
    log-in)
      until_true 60 not_in_front "$package" || fail 'no login page'
      echo "the login page: $(front)"
      ;;
    see-settings)
      until_true 30 in_front com.android.settings || fail 'no settings'
      ;;
    see-green)
      until_true 10 is_green || fail "the screen is $(middle)"
      ;;
    see-nothing)
      [[ "$(middle)" =~ ^(000000|refused)$ ]] || fail "the screen is $(middle)"
      ;;
    see-green-in-recent-apps)
      until_true 10 is_green || fail "the screen is $(middle)"
      recent_apps
      # On an emulator with Android 8 the picture of the app is often black there.
      shows_green || [ "$api" -lt 28 ] || fail 'the list of recent apps does not show the app'
      ;;
    see-nothing-in-recent-apps)
      recent_apps
      ! shows_green || fail 'the list of recent apps shows the app'
      ;;
    see-screen-stays-on) until_true 10 stays_on || fail 'the screen goes off' ;;
    see-screen-goes-off) until_true 10 goes_off || fail 'the screen stays on' ;;
    set-pin) shell "locksettings set-pin $pin" ;;
    clear-pin) shell "locksettings clear --old $pin" ;;
    lock)
      shell 'input keyevent SLEEP'
      until_true 20 is_locked || fail 'the phone does not lock'
      ;;
    unlock)
      shell 'input keyevent WAKEUP && wm dismiss-keyguard'
      sleep 2
      shell "input text $pin && input keyevent ENTER"
      until_true 20 is_unlocked || fail 'the phone does not unlock'
      ;;
    damage-secret)
      # One that the self-check keeps (core/usir-ffi/src/selfcheck.rs), in the
      # file that SecretFiles.kt has for it. One byte more, and its tag does not fit.
      local file
      file="$(printf selfcheck.while_unlocked | sha256sum | cut -d ' ' -f 1)"
      shell "run-as $package sh -c 'echo >>no_backup/secrets/$file'"
      ;;
    type-pin)
      until_true 30 not_in_front "$package/" || fail 'no dialog'
      echo "the dialog: $(front)"
      sleep 2
      shell "input text $pin && input keyevent ENTER"
      until_true 30 in_front "$package/" || fail 'the dialog is still there'
      ;;
    go-back)
      until_true 30 not_in_front "$package/" || fail 'no dialog'
      for _ in 1 2 3; do
        sleep 2
        shell 'input keyevent BACK'
        # The first time can be for the keyboard only.
        until_true 5 in_front "$package/" && break
      done
      in_front "$package/" || fail 'the dialog is still there'
      ;;
    save-file) choose save ;;
    choose-file) choose 'U社 test\.backup' ;;
    choose-picture) choose "$a_picture" ;;
    add-picture) put_picture blue usir-test.bmp ;;
    choose-two-pictures) choose_two_pictures ;;
    leave-network) networks disable ;;
    come-back) networks enable ;;
    *) fail 'the test wants what this script does not know' ;;
  esac
}

put_picture red usir-test.png
# No steps from an earlier run.
: >"$log"
(cd "$root/app" && exec ../tools/ci/device-test.sh "$serial" integration_test/system_test.dart "$log") &
test=$!
done=0
while kill -0 "$test" 2>/dev/null; do
  step="$(grep -o "USIR_STEP $((done + 1)) [a-z-]*" "$log" 2>/dev/null | head -n 1 | cut -d ' ' -f 3 || true)"
  if [ -z "$step" ]; then
    sleep 0.5
    continue
  fi
  done=$((done + 1))
  # The links so far opened no second one: it would open the same files again.
  windows="$(shell 'dumpsys window windows' | grep -c "Window #.*$package/.*MainActivity" || true)"
  [ "$windows" = 1 ] || fail "the app has $windows windows"
  echo "step $done: $step"
  do_step "$step"
  # A locked phone opens it only later.
  [ "$step" = lock ] || open_link 'usir://u#done'
done
status=0
wait "$test" || status=$?
test=
if [ "$status" -ne 0 ]; then
  echo "error: the test failed, see $log" >&2
  exit "$status"
fi
[ "$done" -gt 0 ] || { echo 'error: the test had no steps' >&2; exit 1; }
echo "$done steps"
