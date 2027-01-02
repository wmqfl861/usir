#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# A friend writes while the app is closed, and the phone tells the user:
#
#   tests/e2e/wp9/android_friend.sh <device> [<apk>]
#
# android_notice.sh tries every part of this by itself, with a homeserver of its own. Here
# all of them are real: the app as its users have it, with its login and its keys, on hs1 of
# the development environment, and a friend (friend.py) with the core library on hs2. Builds
# the app, or takes the package it is given, installs it, and does with taps on the screen
# what its user does:
#
#   1. Signs up with an email address. The phone asks whether the app may show
#      notifications, and the app is to stay connected by itself, also while the phone sleeps.
#   2. Joins the community of the friend, and starts a private chat with them.
#   3. Closes the app in the list of recent apps. The friend writes in the channel, mentions
#      everybody there, and writes in the private chat. The phone tells of each message, in
#      the right conversation, also while it sleeps and after the system has ended the app.
#   4. Taps the notification of the chat. The app opens there, with the message on the screen,
#      and that notification is gone.
#   5. Wants to read in the notifications who wrote what, and does.
#   6. Mutes the chat. The phone is quiet about it then, and still tells of the channel.
#
# Needs the environment (tools/dev/env.sh up), Flutter after `flutter pub get` in app/, the
# core library for this machine (`cargo build -p usir-ffi` in core/, or USIR_FFI_LIBRARY),
# and an emulator whose system image allows `adb root` (google_apis, not
# google_apis_playstore). At the end the app is gone again.

set -euo pipefail

if [ $# -lt 1 ] || [ $# -gt 2 ]; then
  echo "usage: $0 <device> [<apk>]" >&2
  exit 2
fi
serial="$1"
apk="${2:-}"
here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=tests/e2e/wp9/emulator.sh
. "$here/emulator.sh"
again_after_a_crash "$@"
# shellcheck source=tests/e2e/wp8/servers.sh
. "$here/../wp8/servers.sh"

work="$(mktemp -d)"
cleanup() {
  if [ -n "${friend_runs_PID:-}" ]; then
    kill "$friend_runs_PID" 2>/dev/null || true
    wait "$friend_runs_PID" 2>/dev/null || true
  fi
  wake_up || true
  lead_here_no_more || true
  trust_no_more || true
  timeout 10 "$adb" -s "$serial" uninstall "$package" </dev/null >/dev/null || true
  rm -rf "$work"
}
trap cleanup EXIT

dart compile exe --packages="$root/app/.dart_tool/package_config.json" \
  -o "$work/phone" "$root/app/test/three_phones/phone.dart" >/dev/null
coproc friend_runs {
  exec python3 "$here/friend.py" --phone "$work/phone" --library "$USIR_FFI_LIBRARY"
}
# friend <what they do, see friend.py>: prints what they answer.
friend() {
  local answer
  echo "$*" >&"${friend_runs[1]}"
  IFS= read -r -t 150 answer <&"${friend_runs[0]}" || fail "the friend does not $1"
  echo "$answer"
}

if [ -z "$apk" ]; then
  (cd "$root/app" && flutter build apk --debug --target-platform "$platform")
  apk="$root/app/build/app/outputs/flutter-apk/app-debug.apk"
fi
timeout 180 "$adb" -s "$serial" install -r "$apk" </dev/null >/dev/null || fail 'the app is not installed'
become_root
trust "$SSL_CERT_FILE"
lead_to 10.231.0.10 hs1.usir.test
crashed_before="$(crashes)"

echo '== the user signs up'
shell "am start -W -n $activity" >/dev/null
tap 'Official server'
tap 'Self-hosted server'
sleep 1
tap_field
enter hs1.usir.test
tap Next
await 'How long the server keeps messages'
tap_below 'Use this server'
tap 'Continue with email'
await 'Your email address'
address="user-$(date +%s)@example.org"
enter "$address"
tap 'Send code'
# The mail of both servers ends up in one inbox.
has_code() {
  code="$(curl -sf --noproxy '*' "http://127.0.0.1:8025/view/latest.txt?query=to:$address" |
    grep -oE '\b[0-9]{6}\b' | sort -u)" && [ -n "$code" ]
}
until_true 30 has_code || fail 'no mail with a code'
# The page says how long it takes until the next code, every second anew, and while
# something changes the system does not describe it.
sleep 5
enter "$code" 'Allow|Your new account is ready'
[ "$api" -lt 33 ] || tap Allow
await 'Your new account is ready'
tap Next
await 'Keep a recovery key'
tap Later
await 'Go on without one\?'
tap Later

tap Me
tap_below Notifications
tap_below 'The app stays connected'
tap_below 'Let the app work while the phone sleeps'
tap 'Allow|Yes'
until_true 20 shows_line 'You have allowed this\.' || fail 'the app may not work while the phone sleeps'
until_true 20 has_connection_notice || fail 'no notification of the connection'

echo '== the community and the chat of a friend'
# open_link <address>: as when the user taps it in another app.
open_link() { shell "am start -a android.intent.action.VIEW -d '$1' $package" >/dev/null; }
person="$(friend sign up Robin)"
community="$(friend open a community Birds)"
open_link "$community"
tap 'Go on'
await Birds
tap_below Join
until_true 60 shows_line 'About this community' || fail 'not in the community'
open_link "$person"
tap 'Go on'
tap_below 'Start a private chat'
tap_below 'Choose a name'
await 'Your name'
enter Sam
tap Save
tap_below 'Send request'
friend accept the chat >/dev/null
friend tell the chat welcome >/dev/null
until_true 60 shows_line welcome || fail 'the message of the friend is not there'

# close: the user goes to the home screen and closes the app in the list of recent apps.
close() {
  leave
  close_app
  until_true 20 has_connection_notice || not_told 'the connection has ended with the page'
}
not_told() {
  {
    notices private
    shell 'logcat -d -v time' | grep -E 'usir|flutter|ActivityManager|ForegroundService' | tail -n 60
  } >&2 || true
  fail "$1"
}
# hears <what the friend does> <line>...: the friend does it, and then the notifications say
# just these lines.
hears() {
  local start sent
  start="$(date +%s%3N)"
  friend "$1" >/dev/null
  sent="$(date +%s%3N)"
  until_true 30 say private "${@:2}" || not_told "no such notifications after the friend did this: $1"
  echo "$1: sent within $((sent - start)) ms, and the phone has told $(($(date +%s%3N) - sent)) ms later"
}
# The language of the friend's app names the channel.
channel='综合聊天|Birds'

echo '== the app is closed'
close
hears 'tell the channel hello' "$channel|New message|$(number 1)"
hears 'tell the channel again' "$channel|New message|$(number 2)"
told=("$channel|New message|$(number 2)" "$channel|Somebody mentioned you|$(number 1)")
hears 'tell everyone look' "${told[@]}"
hears 'tell the chat hello' "${told[@]}" "Robin||New message|$(number 1)"
fall_asleep
sleep 10
hears 'tell the chat wake up' "${told[@]}" "Robin||New message|$(number 2)"
wake_up
shell "kill -9 \$(pidof $package)"
hears 'tell the chat still there' "${told[@]}" "Robin||New message|$(number 3)"

# That of the chat is the newest, and the first in the list.
tap_notice 'New message'
until_true 60 shows_line 'still there' || not_told 'the app does not open with the message'
until_true 20 say private "${told[@]}" || not_told 'the notification is still there'
echo 'the notification has opened the chat'

echo '== who wrote what'
shell 'input keyevent BACK'
tap Me
tap_below Notifications
tap_below 'Who wrote, and how the message begins'
close
hears 'tell the chat can you read this' "${told[@]}" "Robin||can you read this|$(number 1)"
# The app has the three from before by now, and counts them all as unread, also the one that
# mentioned the user.
hears 'tell the channel and this' "$channel|Robin: and this|$(number 4)" "${told[1]}" \
  "Robin||can you read this|$(number 1)"

echo '== a chat that the user has muted'
tap_notice 'can you read this'
until_true 60 shows_line 'can you read this' || not_told 'the app does not open with the message'
tap_corner
tap_below Mute
close
friend tell the chat nobody hears this >/dev/null
hears 'tell the channel the last one' "$channel|Robin: the last one|$(number 5)" "${told[1]}"

[ "$(crashes)" = "$crashed_before" ] || {
  crash_log | tail -n 60 >&2
  fail 'the app has crashed, and nobody saw it'
}
