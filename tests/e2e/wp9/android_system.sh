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
# types the PIN, chooses files and pictures, lets the camera look at a code,
# taps notifications, looks at the screen. At the end the emulator has no PIN
# and no picture and is in its networks again.
#
# The emulator's camera has to look at the code of pictures.py:
#
#   tests/e2e/wp9/pictures.py code >code.png
#   EMULATOR_POSTER=code.png tools/ci/android-emulator.sh start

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
caller=5550100
# Android 11 looks at new files only under this name of the place.
pictures=/storage/emulated/0/Pictures
# What the dialogs show of one: when it was taken, or its name, on Android 11
# with its size.
a_picture='photo taken on .*|usir-test\.[a-z]*(, .*)?'
# Android without Google's part has only the small one, and Android 9 both.
browsers=()
for browser in com.android.chrome org.chromium.webview_shell; do
  [ -z "$(shell "pm path $browser")" ] || browsers+=("$browser")
done
has_pin=
test=

cleanup() {
  emulator gsm cancel $caller >/dev/null 2>&1 || true
  networks enable >/dev/null 2>&1 || true
  browsers_on >/dev/null 2>&1 || true
  [ -z "$has_pin" ] || (clear_pin) >/dev/null 2>&1 || true
  stay_awake_no_more || true
  shell "rm -f $pictures/usir-test.*; rm -rf $pictures/U社" >/dev/null 2>&1 || true
  if [ -n "$test" ]; then kill "$test" 2>/dev/null || true; fi
}
trap cleanup EXIT

# What Android has to say about the app (StrictStandIn.kt).
strict_log() { shell 'logcat -d -v threadtime -s StrictMode:V'; }

# Without waiting (-W): Android 8 waits for ever for an activity that only
# passes the link on.
open_link() { shell "am start -a android.intent.action.VIEW -c android.intent.category.BROWSABLE -d '$1' ${2:-}" >/dev/null; }

browsers_on() { for browser in "${browsers[@]}"; do shell "pm enable $browser"; done; }
browsers_off() { for browser in "${browsers[@]}"; do shell "pm disable-user --user 0 $browser"; done; }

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

has_keyboard() { grep -q 'mInputShown=true' <<<"$(shell 'dumpsys input_method')"; }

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

# set_pin, clear_pin: Android 7 has no command for it. There the settings do it.
set_pin() {
  has_pin=1
  if [ "$api" -ge 26 ]; then
    shell "locksettings set-pin $pin"
    return
  fi
  shell 'am start -a android.app.action.SET_NEW_PASSWORD' >/dev/null
  tap pin
  until_true 20 shows 'PIN must be at least 4 digits' || fail 'the settings do not ask for a PIN'
  type_pin
  until_true 20 shows 'Confirm your PIN' || fail 'the settings do not ask for the PIN again'
  type_pin
  # The last page is about notifications on the lock screen.
  tap 'done'
}
clear_pin() {
  if [ "$api" -ge 26 ]; then
    shell "locksettings clear --old $pin"
  else
    shell 'am start -a android.app.action.SET_NEW_PASSWORD' >/dev/null
    until_true 20 shows 'Confirm your PIN' || fail 'the settings do not ask for the PIN'
    type_pin
    tap none
    tap 'yes, remove'
  fi
  has_pin=
}
type_pin() { shell "input text $pin && input keyevent ENTER"; }

# The phone's own word on whether it takes a PIN to use it.
is_locked() { grep -q 'deviceLocked=1' <<<"$(shell 'dumpsys trust')"; }
is_unlocked() { ! is_locked; }

# Whether the app has heard that nobody sees it any more. The system says so once the home
# screen has settled, which takes some seconds on a slow machine.
is_stopped() {
  if [ "$api" -ge 26 ]; then
    grep -q 'mStopped=true' <<<"$(shell "dumpsys activity $activity")"
  else
    # Asked for one activity, Android 7 looks only among those on the screen.
    shell 'dumpsys activity activities' | sed -n "/ Hist .* $package\/[a-z.]*\.MainActivity /,/ state=/p" | grep ' state=STOPPED ' >/dev/null
  fi
}

# recent_apps <green|nothing>: opens the list, in which the app shows this. From the home
# screen: opened from the app, the list shows the app itself, still running, and not the
# picture that the system keeps of it.
recent_apps() {
  # On Android 7 the app leaves the list while it hides there (SystemChannel.kt), and a list
  # that loses its last app closes itself at once. So the settings are in it too.
  local without_app=
  if [ "$1" = nothing ] && [ "$api" -lt 26 ]; then
    without_app=1
    shell 'am start -W -a android.settings.SETTINGS' >/dev/null
  fi
  shell 'input keyevent HOME'
  until_true 20 not_in_front "($package|com.android.settings)/" || fail 'the home screen does not open'
  sleep 2
  shell 'input keyevent APP_SWITCH'
  if [ -n "$without_app" ]; then
    until_true 20 lists_settings || fail 'the settings are not in the list of recent apps'
  else
    until_true 20 lists_app || fail 'the app is not in the list of recent apps'
  fi
  sleep 1
}
lists_settings() { in_front com.android.systemui/ && shows Settings; }
# Android 11 shows no names there, only what can be done with the app that was
# used last. Android 9 and 10 have nothing but the pictures of the apps, and the
# one that was used last is in front.
lists_app() {
  if [ "$api" = 28 ] || [ "$api" = 29 ]; then
    grep -qF ':id/snapshot"' <<<"$(screen)"
  else
    grep -qE 'U社| Screenshot$' <<<"$(screen_text)"
  fi
}

# put_picture <color> <name>: one more for the user, made by pictures.py.
put_picture() {
  local file
  file="$(mktemp)"
  python3 "$root/tests/e2e/wp9/pictures.py" "$1" >"$file"
  # Android 11 has its storage only a while after it has started.
  until_true 60 timeout 60 "$adb" -s "$serial" push "$file" "$pictures/$2" </dev/null >/dev/null 2>&1 ||
    fail 'the picture is not on the phone'
  rm "$file"
  until_true 60 lists_picture "$2" || {
    echo "the phone answered: $(scan_picture "$2")" >&2
    fail 'the phone does not list the picture'
  }
}

# scan_picture <name>: tells the phone to look at it. From Android 11 on there is
# a call for that, which answers when it is done. The broadcast only puts a job
# in line there, and a busy phone can leave that for minutes. Before Android 11
# there is only the broadcast, which a phone can miss just after its start.
scan_picture() {
  if [ "$api" -ge 30 ]; then
    shell "content call --uri content://media --method scan_file --arg $pictures/$1" 2>&1
  else
    shell "am broadcast -a android.intent.action.MEDIA_SCANNER_SCAN_FILE -d file://$pictures/$1" 2>&1
    sleep 1
  fi
}

# lists_picture <name>: whether the phone knows of it once it was told.
lists_picture() {
  scan_picture "$1" >/dev/null
  grep -qF "_display_name=$1" <<<"$(shell 'content query --uri content://media/external/images/media --projection _display_name')"
}

# The system holds this lock while a window keeps the screen on.
stays_on() { grep -q 'SCREEN_BRIGHT_WAKE_LOCK.*WindowManager' <<<"$(shell 'dumpsys power')"; }
goes_off() { ! stays_on; }

# Whether no app has the camera: the system lists those that have it.
camera_is_off() {
  local users
  users="$(shell 'dumpsys media.camera')"
  grep -q 'Active Camera Clients' <<<"$users" && ! grep -q '(Camera ID: ' <<<"$users"
}

shows() { grep -qF "$1" <<<"$(screen_text)"; }

# What the phone knows of the pictures that the app has added to the photos: a
# line for each of them.
photos() {
  shell 'content query --uri content://media/external/images/media --projection _display_name:mime_type:_size' |
    grep -E '_display_name=U社 test( \([0-9]\))?\.png, mime_type=image/png, _size=[1-9]' || true
}

is_ringing() { grep -q 'mCallState=1' <<<"$(shell 'dumpsys telephony.registry')"; }
is_not_ringing() { ! is_ringing; }

do_step() {
  case "$1" in
    open-links)
      # The system opens a website's links in the app only once the website has
      # said so. Here nobody asks it: there is none.
      if [ "$api" -ge 31 ]; then
        shell "pm set-app-links --package $package 1 $website_domain"
      else
        shell "pm set-app-link $package always"
      fi
      # Android 8 hands over links that come at once in any order.
      open_link 'usir://u#%E4%B8%80'
      sleep 2
      open_link 'usir://oidc' "--es fragment 'state=a&id_token=b%2Bc'"
      sleep 2
      open_link "https://$website_domain/c#two"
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
    change-browser)
      shell "am broadcast -n '$package/org.usir.app.BrowserStandIn\$Switch' --ez on true" >/dev/null
      browsers_off >/dev/null
      ;;
    change-browser-back)
      browsers_on >/dev/null
      shell "am broadcast -n '$package/org.usir.app.BrowserStandIn\$Switch'" >/dev/null
      ;;
    see-settings)
      until_true 30 in_front com.android.settings || fail 'no settings'
      ;;
    see-notice-settings)
      # Before Android 8 there is no page for them alone.
      if [ "$api" -lt 26 ]; then
        until_true 30 in_front com.android.settings || fail 'no settings'
      else
        until_true 30 in_front AppNotificationSettings || fail 'no settings of the notifications'
      fi
      ;;
    see-green)
      until_true 10 is_green || fail "the screen is $(middle)"
      ;;
    see-nothing)
      [[ "$(middle)" =~ ^(000000|refused)$ ]] || fail "the screen is $(middle)"
      ;;
    see-green-in-recent-apps)
      until_true 10 is_green || fail "the screen is $(middle)"
      recent_apps green
      # On an emulator with Android 8 the picture of the app is often black there.
      shows_green || [ "$api" -lt 28 ] || fail 'the list of recent apps does not show the app'
      ;;
    see-nothing-in-recent-apps)
      recent_apps nothing
      ! shows_green || fail 'the list of recent apps shows the app'
      ;;
    see-screen-stays-on) until_true 10 stays_on || fail 'the screen goes off' ;;
    see-screen-goes-off) until_true 10 goes_off || fail 'the screen stays on' ;;
    set-pin) set_pin ;;
    clear-pin) clear_pin ;;
    lock)
      stay_awake
      shell 'input keyevent SLEEP'
      until_true 20 is_locked || fail 'the phone does not lock'
      ;;
    unlock)
      shell 'input keyevent WAKEUP && wm dismiss-keyguard'
      sleep 2
      type_pin
      until_true 20 is_unlocked || fail 'the phone does not unlock'
      stay_awake_no_more
      ;;
    damage-secret)
      # One that the self-check keeps (core/usir-ffi/src/selfcheck.rs), in the
      # file that SecretFiles.kt has for it. One byte more, and its tag does not fit.
      local file
      file="$(printf selfcheck.while_unlocked | sha256sum | cut -d ' ' -f 1)"
      shell "run-as $package sh -c 'echo >>no_backup/secrets/$file'"
      ;;
    look-for-leaks)
      # What was used up to now may still be in use the first time.
      for _ in 1 2; do
        shell "am broadcast -n '$package/org.usir.app.StrictStandIn\$Leak'" >/dev/null
        sleep 3
      done
      # Without the file that is left open on purpose nothing is proven.
      grep -q 'StrictStandIn\.kt' <<<"$(strict_log)" || fail 'Android does not say what is left open'
      left_open="$(strict_log | python3 "$root/tests/e2e/wp9/left_open.py")" || fail "the app leaves something behind:
$left_open"
      ;;
    type-pin)
      until_true 30 not_in_front "$package/" || fail 'no dialog'
      echo "the dialog: $(front)"
      sleep 2
      type_pin
      until_true 30 in_front "$package/" || fail 'the dialog is still there'
      ;;
    go-back)
      until_true 30 not_in_front "$package/" || fail 'no dialog'
      for _ in 1 2 3; do
        sleep 2
        shell 'input keyevent BACK'
        # The first time can be for the keyboard only. Not looked at again: nothing is in
        # front for a moment while the windows change.
        until_true 5 in_front "$package/" && return
      done
      fail 'the dialog is still there'
      ;;
    save-file)
      # Android 7 begins with the recent files, and there is no saving among those.
      if [ "$api" -lt 26 ]; then
        until_true 30 not_in_front "$package/" || fail 'no dialog'
        tap 'show roots'
        tap 'downloads'
        # Most of the time the keyboard comes, for the name of the file, and it is in front of
        # the button.
        if until_true 10 has_keyboard; then shell 'input keyevent BACK'; fi
      fi
      choose save
      ;;
    choose-file) choose 'U社 test\.backup' ;;
    choose-picture) choose "$a_picture" ;;
    add-picture) put_picture blue usir-test.bmp ;;
    choose-two-pictures) choose_two_pictures ;;
    allow-photos)
      # From Android 10 on the system does not ask.
      if [ "$api" -lt 29 ]; then choose allow; fi
      ;;
    see-photos)
      photos
      [ "$(photos | wc -l)" -eq 2 ] || fail "the photos: $(shell 'content query --uri content://media/external/images/media')"
      ;;
    read-file)
      until_true 30 not_in_front "$package/" || fail 'no other app'
      # The system asks where more than one app can open it.
      if in_front ResolverActivity; then
        tap 'html viewer'
        tap 'just once'
        until_true 30 not_in_front ResolverActivity || fail 'the system still asks'
      fi
      echo "the other app: $(front)"
      until_true 30 shows 'What the file says' || fail 'the other app does not show the file'
      ;;
    allow-camera)
      # The names of the button on Android 8, 11 and 15.
      choose 'allow|while using the app'
      ;;
    leave-camera)
      ! camera_is_off || fail 'the camera is off'
      shell 'input keyevent HOME'
      until_true 20 camera_is_off || fail 'the app still has the camera'
      ;;
    refuse) choose "deny|don.{1,3}t allow" ;;
    allow-microphone) choose 'allow|while using the app' ;;
    leave-app)
      shell 'input keyevent HOME'
      until_true 30 is_stopped || fail 'the app does not hear that nobody sees it'
      sleep 1
      ;;
    press-back)
      shell 'input keyevent BACK'
      sleep 2
      in_front "$package/" || fail 'the app is gone, and had a page to go back to'
      ;;
    leave-by-back)
      shell 'input keyevent BACK'
      until_true 10 not_in_front "$package/" || fail 'the app is still there, and has nothing to go back to'
      sleep 1
      ;;
    take-a-call)
      emulator gsm call $caller
      until_true 20 is_ringing || fail 'the phone does not ring'
      sleep 1
      ;;
    end-the-call)
      emulator gsm cancel $caller
      until_true 20 is_not_ringing || fail 'the phone still rings'
      ;;
    see-camera-off) until_true 20 camera_is_off || fail 'the app still has the camera' ;;
    allow-notices)
      # From Android 13 on the system asks.
      if until_true 10 in_front permissioncontroller; then choose 'Allow|允许'; fi
      until_true 30 in_front "$package/" || fail 'the question is still there'
      ;;
    push-seen)
      push '!seen:usir.test' 1
      sleep 5
      ! has_notice || fail 'a notification about what the user is looking at'
      ;;
    push-other)
      push '!other:usir.test' 2
      until_true 20 has_notice || fail 'no notification'
      # Coming back to the app is not reading.
      shell 'input keyevent HOME'
      until_true 20 not_in_front "$package/" || fail 'the home screen does not open'
      shell "am start -n $activity" >/dev/null
      until_true 20 in_front "$package/" || fail 'the app does not open'
      sleep 5
      has_notice || fail 'the notification is gone before the user has read the message'
      ;;
    see-no-notice) until_true 20 has_no_notice || fail 'the notification is still there' ;;
    push-behind-and-tap)
      shell 'input keyevent HOME'
      until_true 20 not_in_front "$package/" || fail 'the home screen does not open'
      push '!behind:usir.test' 3
      until_true 20 has_notice || fail 'no notification'
      tap_notice 'New message'
      until_true 20 in_front "$package/" || fail 'the notification does not open the app'
      ;;
    leave-network) networks disable ;;
    come-back) networks enable ;;
    *) fail 'the test wants what this script does not know' ;;
  esac
}

put_picture red usir-test.png
# Android 10 has looked for pictures at its start, and its list of files does not hear of the
# first one.
[ "$api" != 29 ] || shell 'am force-stop com.android.documentsui; am force-stop com.android.providers.media'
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
  # The links so far opened no second one: it would open the same files again. Before
  # Android 8 what Flutter draws on is listed as well, as "SurfaceView - " and the window.
  windows="$(shell 'dumpsys window windows' | grep -c "Window #.* u0 $package/.*MainActivity" || true)"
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
