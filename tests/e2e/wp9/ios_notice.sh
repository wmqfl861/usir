#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# An iPhone tells its user of new messages, on an iOS simulator:
#
#   tests/e2e/wp9/ios_notice.sh <simulator>
#
# Installs app/integration_test/notice_app.dart: the app's own code for
# notices, with an account on a stand-in for the core library. It asks whether
# it may show notifications, and then pushes come like those of the push
# gateway (contracts/events/push), only that simctl sends them:
#
#   1. while the app is in front, for the conversation that the user is
#      looking at and for another one;
#   2. while it is in the background;
#   3. while it is not running.
#
# A tap on a notification opens the app, which hears of what conversation it
# was, takes away those about conversations that the user has read, and puts
# the number of unread messages on its icon. Simulated pushes
# do not start the notification extension, so these notifications have the text
# of the app.

set -euo pipefail

if [ $# -ne 1 ]; then
  echo "usage: $0 <simulator>" >&2
  exit 2
fi
simulator="$1"
here="$(cd "$(dirname "$0")" && pwd)"
root="$here/../../.."
app=org.usir.app
# NOTICE_NEW_MESSAGE in app/ios/Runner/en.lproj/Localizable.strings.
notice='New message'
# shellcheck source=tests/e2e/wp9/simulator.sh
. "$here/simulator.sh"

cleanup() {
  stop_robot
  xcrun simctl uninstall "$simulator" "$app" >/dev/null 2>&1 || true
}
trap cleanup EXIT

# What Dart has heard, one line each.
heard() { cat "$(xcrun simctl get_app_container "$simulator" "$app" data)/tmp/heard.txt" 2>/dev/null || true; }
has_heard() { grep -qxF "$1" <<<"$(heard)"; }
expect() {
  until_true 20 has_heard "$1" && return
  echo "heard so far:" >&2
  heard >&2
  fail "the app does not hear: $1"
}

# push <room>: with the room as its title, which real ones do not have. The robot has to find
# this notification: on a slow simulator the one before it can come up late.
push() {
  jq --arg room "$1" '.examples[1].default_payload * {aps: {alert: {title: $room}}}
    + {room_id: $room, event_id: "$event"}' \
    "$root/contracts/events/push/pusher-data.schema.json" |
    xcrun simctl push "$simulator" "$app" - >/dev/null
}

(cd "$root/app" && flutter build ios --simulator --debug -t integration_test/notice_app.dart)
# Forgets what a user has allowed it before.
xcrun simctl uninstall "$simulator" "$app"
xcrun simctl install "$simulator" "$root/app/build/ios/iphonesimulator/Runner.app"
start_robot

xcrun simctl launch "$simulator" "$app" >/dev/null
robot button Allow || fail 'the app does not ask whether it may show notifications'
sleep 5
# On a slow simulator the robot's press on the home button can take effect as late
# as now, and leave the app that has opened in the meantime.
bring_to_front() {
  xcrun simctl launch "$simulator" "$app" >/dev/null
  sleep 2
  robot front "$app"
}
until_true 60 bring_to_front || fail 'the app does not stay in front'
echo "after the user has allowed notifications: $(heard | tr '\n' ' ')"

push '!seen:usir.test'
expect 'signal !seen:usir.test'
sleep 3
if robot see "$notice"; then fail 'a notification of the conversation that the user is looking at'; fi
echo 'no notification of the conversation that the user is looking at'

push '!other:usir.test'
robot notice '!other:usir.test' || fail 'no notification while the app is in front'
expect 'tapped !other:usir.test'
echo 'a notification while the app is in front leads to its conversation'

robot home
robot badge 1 || fail 'the icon does not have the number of unread messages'
echo 'the icon has the number of unread messages'
push '!read:usir.test'
push '!unread:usir.test'
sleep 5
no_banner() { ! robot see "$notice"; }
until_true 60 no_banner || fail 'the notifications do not leave the screen'
push '!away:usir.test'
robot notice '!away:usir.test' || fail 'no notification while the app is in the background'
expect 'tapped !away:usir.test'
echo 'a notification while the app is in the background leads to its conversation'
expect 'notices [!unread:usir.test]'
expect 'notices []'
echo 'the others stay until their conversations are read'

robot home
robot badge 0 || fail 'the icon still has a number'
echo 'the icon has none when everything is read'

xcrun simctl terminate "$simulator" "$app"
push '!closed:usir.test'
robot notice '!closed:usir.test' || fail 'no notification while the app is not running'
expect 'tapped !closed:usir.test'
echo 'a notification while the app is not running starts it and leads to its conversation'
