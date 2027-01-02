#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Android hears of new messages while the app is not running:
#
#   tests/e2e/wp9/android_notice.sh <device>
#
# Builds the app and installs it, opens it once and ends it. Then:
#
#   1. A push arrives for this phone, encrypted like those of the push gateway
#      (PushStandIn.kt, in debug builds). It starts the app's process anew,
#      without its window and without Flutter: the core library reads the push
#      and then the message, and a notification comes up, which opens the app.
#   2. The phone tells a homeserver on this computer (homeserver.py) where
#      pushes find it, and that they find it elsewhere, while the app is
#      closed. Once a day it sees to it that the homeserver still knows.
#   3. The app keeps a connection of its own to that homeserver, also after one
#      that was over before it had begun. Messages come while the phone is
#      awake and while it sleeps, while it saves its battery or mobile data,
#      after a change of the network or a time without one, after the system
#      has ended the app, after the phone was started anew, and after the app
#      was updated.
#   4. Each conversation has one notification with its name, and another one
#      when somebody mentions the user. They say for how many messages they
#      stand. Who wrote what is there only if the user wants that. A lock
#      screen that hides what is private says no more than that there is a
#      message. The words are in the language of the app.
#   5. When the homeserver ends the login, so does the app the connection. All
#      notifications go when the app opens: without a login nothing is unread.
#   6. The user closes the app in the list of recent apps, and its connection
#      keeps the process. The app opens again in there, more than once, also
#      without a network, and although something that the closed page has
#      asked the homeserver for has not come yet.
#
# The app may not crash on the way, which nobody would see in the background,
# and it leaves nothing open (left_open.py). At the end the app is gone again.

set -euo pipefail

if [ $# -ne 1 ]; then
  echo "usage: $0 <device>" >&2
  exit 2
fi
serial="$1"
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
# shellcheck source=tests/e2e/wp9/emulator.sh
. "$here/emulator.sh"
# Nobody is logged in.
expected='a message: not_set_up'

port=18008
homeserver_log="$(mktemp)"
python3 "$here/homeserver.py" "$port" a-token >"$homeserver_log" 2>&1 &
homeserver=$!
cleanup() {
  kill "$homeserver" ${other_homeserver:-} || true
  save_nothing || true
  wake_up || true
  timeout 10 "$adb" -s "$serial" uninstall "$package" </dev/null >/dev/null || true
}
trap cleanup EXIT

wake_up() {
  shell 'dumpsys deviceidle unforce; dumpsys battery reset; input keyevent WAKEUP' >/dev/null
  stay_awake_no_more
}
save_nothing() {
  shell 'settings put global low_power 0; cmd netpolicy set restrict-background false' >/dev/null
}
outcome() { shell 'logcat -d -v raw -s usir-push:I' | grep -v '^-' || true; }
# All but the list of crashes, which the end of this test looks at.
forget_log() { shell 'logcat -b main -c' || true; }
has_outcome() { [ -n "$(outcome)" ]; }
is_running() { [ -n "$(shell "pidof $package")" ]; }
# Ends the app like a system that is short of memory.
has_ended() { shell "am kill --user 0 $package" && ! is_running; }
# notices <private|public>: what the notifications of messages say, one line for each: the
# conversation, its community, what came and for how many messages it stands, with | in between.
# The public version is for a lock screen that hides what is private.
notices() {
  shell 'dumpsys notification --noredact' | python3 -c '
import re, sys

# For each notification what it says, then what its public version says.
notices, versions, number = {}, [], ""
for line in sys.stdin:
    if "NotificationRecord(" in line:
        notice = re.search(rf"pkg={re.escape(sys.argv[2])} .*\bid=([13] tag=\S+)", line)
        versions = notices.setdefault(notice[1], []) if notice else []
    elif found := re.fullmatch(r"\s*number=(\d+)\s*", line):
        number = found[1]
    elif line.strip().startswith("extras="):
        versions.append({"number": number})
        number = ""
    elif versions and (text := re.fullmatch(r"\s*android\.(\w+)=\w+ \((.*)\)\s*", line)):
        versions[-1][text[1]] = text[2]
for versions in notices.values():
    for version in versions[1:] if sys.argv[1] == "public" else versions[:1]:
        print("|".join(version.get(name, "") for name in ["title", "subText", "text", "number"]))
' "$1" "$package" | LC_ALL=C sort
}
# number <number>: how `notices` has it. Android 9 and older do not tell.
number() { [ "$api" -lt 29 ] || echo "$1"; }
# say <private|public> <line>...: whether they say just this.
say() { [ "$(notices "$1")" = "$(printf '%s\n' "${@:2}" | LC_ALL=C sort)" ]; }
leave() {
  shell 'input keyevent HOME'
  until_true 20 not_in_front "$package/" || fail 'the home screen does not open'
}

(cd "$root/app" && flutter build apk --debug --target-platform "$platform")
# With every permission that a user could give it: to show notifications.
install_app() {
  timeout 120 "$adb" -s "$serial" install -r -t -g "$root/app/build/app/outputs/flutter-apk/app-debug.apk" \
    </dev/null >/dev/null
}
install_app || fail 'the app is not installed'
shell "am start -W -n $activity" >/dev/null
leave
until_true 20 has_ended || fail 'the app does not end'

# The file of the measuring app, which finds out how late messages come
# (docs/verification/12): while it is there, every arrival adds a line.
arrived=no_backup/core/test_account/arrived
shell "run-as $package sh -c 'mkdir -p ${arrived%/*} && : >$arrived'"
# is_noted <event without its $>
is_noted() { grep -qE "^[$]$1 [0-9]{13}$" <<<"$(shell "run-as $package cat $arrived")"; }

crashed_before="$(crashes)"
echo '== a push'
forget_log
push '!room:a.usir.test' event
until_true 20 has_outcome || fail 'nothing has read the push'
echo "the outcome: $(outcome)"
[ "$(outcome)" = "$expected" ] || fail "expected: $expected"
until_true 20 has_notice || fail 'no notification'
is_noted event || fail 'its time is not written down'

tap_notice 'New message'
until_true 30 in_front "$package/" || fail 'the notification does not open the app'
until_true 20 has_no_notice || fail 'the notification is still there'
echo 'the notification opened the app'

its_network() { grep -m 1 'Active default network' <<<"$(shell 'dumpsys connectivity')"; }
has_network() { [[ "$(its_network)" =~ [0-9] ]]; }
to_homeserver() { curl -sSf --noproxy '*' --max-time 10 "$@"; }
connection_fails() {
  {
    shell 'dumpsys notification --noredact' | grep -A 70 "NotificationRecord(.*pkg=$package .*id=[13] "
    cat "$homeserver_log"
    shell 'logcat -d -v time' | grep -E 'usir|flutter|ActivityManager|ForegroundService' | tail -n 60
    shell 'dumpsys jobscheduler' | grep -A 25 "JOB .*$package" | head -n 80
    its_network
    shell "toybox nc -w 5 10.0.2.2 $port </dev/null" && echo 'the phone itself reaches the homeserver'
  } >&2 || true
  fail "$1"
}
# stand_in <extras>: PushStandIn.kt says what it does with which.
stand_in() { shell "am broadcast -n $package/org.usir.app.PushStandIn $1" >/dev/null; }
# log_in <whether the notifications may say who wrote what> [<a login that the homeserver has ended>]
log_in() { stand_in "--es server http://10.0.2.2:$port --es token ${2:-a-token} --ez shows_all $1"; }

echo '== where pushes find the phone'
leave
# While it runs without a login, the app takes away what belongs to one.
until_true 20 has_ended || fail 'the app does not end'
until_true 60 has_network || fail 'the phone has no network'
forget_log

registered() { to_homeserver "http://127.0.0.1:$port/test/registered"; }
is_registered_at() { [ "$(registered)" = "[\"https://ntfy.sh/$1\"]" ]; }
# gets_registered <seconds> <where> <when>: within this time the homeserver knows.
gets_registered() {
  local start
  start="$(date +%s%3N)"
  until_true "$1" is_registered_at "$2" || connection_fails "not registered $3, but: $(registered)"
  echo "registered $3: after $(($(date +%s%3N) - start)) ms"
}
# A distributor of UnifiedPush says where pushes find the phone.
finds_phone_at() {
  until_true 20 has_ended || fail 'the app does not end'
  stand_in "--es address https://ntfy.sh/$1"
}
# runs_job <its number in Registrar.kt>: has the system do it now, if it is there. Now and
# then `cmd` ends at once on Android 7, without a word.
runs_job() { grep -q 'Running job' <<<"$(run_job "$1")"; }
has_no_job() { grep -q 'Could not find job' <<<"$(run_job "$1")"; }
run_job() { shell "cmd jobscheduler run -f $package $1" 2>&1; }

log_in false
finds_phone_at first
gets_registered 30 first 'while the app is closed'
finds_phone_at second
gets_registered 30 second 'at a new address'

# Only the distributor knows the token.
shell "am broadcast -a org.unifiedpush.android.connector.NEW_ENDPOINT -n $package/org.usir.app.push.UnifiedPushReceiver \
  --es token no-token --es endpoint https://ntfy.sh/strangers" >/dev/null
to_homeserver -X POST "http://127.0.0.1:$port/test/forget" >/dev/null
[ "$(registered)" = '[]' ] || fail 'the homeserver has not forgotten the phone'
until_true 20 has_ended || fail 'the app does not end'
until_true 10 runs_job 1 || connection_fails 'nothing looks after the registration'
gets_registered 30 second 'after the homeserver had forgotten it'

to_homeserver -X POST "http://127.0.0.1:$port/test/fail?times=1" >/dev/null
finds_phone_at third
# The system tries again when it likes to: after 30 seconds at the earliest, and only after
# some minutes while the phone is short of memory. Here it does so at once.
tries_again() { runs_job 2 && until_true 5 is_registered_at third; }
until_true 60 tries_again || connection_fails "not registered although the homeserver failed at first, but: $(registered)"
echo 'registered although the homeserver failed at first'
grep -q strangers "$homeserver_log" && fail 'any app can say where pushes find the phone'

stand_in '--ez withdraw true'
until_true 20 has_no_job 1 || connection_fails 'something still looks after the registration'

# The account may be on another phone by now, and this one with somebody else.
finds_phone_at first
gets_registered 30 first 'once more'
log_in false ended
until_true 60 has_no_job 1 || connection_fails 'the homeserver still hears of a login that is over'
echo 'nothing looks after a login that is over'
log_in false

echo "== the app's own connection"
expected='a message: read'
until_true 20 has_ended || fail 'the app does not end'
forget_log

asked() { to_homeserver "http://127.0.0.1:$port/test/asked"; }
asks_again() { [ "$(asked)" -gt "$asked" ]; }
asks_twice() { [ "$(asked)" -gt $((asked + 1)) ]; }
messages=0
# So many of them came before the log was made empty.
forgotten=0
has_told() { [ "$(outcome | grep -cxF "$expected")" -ge $((messages - forgotten)) ]; }
# message <when>: one comes, and the phone tells the user.
message() {
  messages=$((messages + 1))
  local start
  start="$(date +%s%3N)"
  to_homeserver -X POST "http://127.0.0.1:$port/test/arrive?event=%24message-$messages" >/dev/null
  until_true 20 has_told || connection_fails "no notification of a message $1"
  echo "a message $1: told after $(($(date +%s%3N) - start)) ms"
}

# reconnects <why> <command...>: after the command the phone asks for news again.
reconnects() {
  local why="$1" start
  shift
  asked="$(asked)"
  "$@"
  start="$(date +%s%3N)"
  until_true 60 asks_again || connection_fails "no new question after $why"
  echo "after $why the phone asks again within $(($(date +%s%3N) - start)) ms"
}

# As the app asks the user to: the phone lets it work while it sleeps, and begin while nobody
# looks at it.
shell "dumpsys deviceidle whitelist +$package" >/dev/null

# Over before it has begun: the user changes their mind, or the login is over. The service has
# to come all the same and to go by itself, or Android ends the app.
is_over() { grep -q '^the connection has ended' <<<"$(outcome)"; }
stand_in '--ez connect_not true'
until_true 20 is_over || {
  crash_log | tail -n 30 >&2
  fail 'the connection does not come and go'
}
until_true 20 has_ended || fail 'the app does not end'

reconnects 'turning it on' stand_in '--ez connect true'
until_true 20 has_connection_notice || connection_fails 'no notification of the connection'
# The first answer only says where to begin: what is there by then is nothing new.
until_true 20 asks_twice || connection_fails 'the phone does not go on asking'
message 'while the phone is awake'
until_true 20 say private "Garden|Birds|New message|$(number 1)" ||
  connection_fails 'no notification of the message'
push '!channel:a.usir.test' mention-1
until_true 20 say private "Garden|Birds|New message|$(number 1)" "Garden|Birds|Somebody mentioned you|$(number 1)" ||
  connection_fails 'no notification of its own for the mention'

falls_asleep() { grep -q 'orced in to deep idle' <<<"$(shell 'dumpsys deviceidle force-idle')"; }
stay_awake
# Android without Google's part does not fall asleep like that by itself.
shell 'dumpsys deviceidle enable deep; dumpsys battery unplug; input keyevent SLEEP' >/dev/null
until_true 30 falls_asleep || fail 'the phone does not fall asleep'
sleep 10
message 'while the phone sleeps'
wake_up

network() { shell "su 0 svc wifi $1; su 0 svc data $1"; }
lose_network() {
  network disable
  sleep 5
  messages=$((messages + 1))
  to_homeserver -X POST "http://127.0.0.1:$port/test/arrive?event=%24message-$messages" >/dev/null
  network enable
}
reconnects 'being without a network' lose_network
until_true 20 has_told || connection_fails 'no notification of the message that came in the meantime'

# Battery Saver and Data Saver keep the network from most apps that nobody looks at. This one
# may use it: the user sees that its connection runs, and has let it work while the phone sleeps.
withholds_network() { grep -q "Restrict $1: true" <<<"$(shell 'dumpsys netpolicy')"; }
# A phone that still takes itself for plugged in says no, and does not do so later.
save_battery() {
  shell 'settings put global low_power 0; settings put global low_power 1' >/dev/null
  until_true 5 withholds_network power
}
stay_awake
shell 'dumpsys battery unplug' >/dev/null
until_true 60 save_battery || fail 'the phone does not save its battery'
shell 'input keyevent SLEEP'
sleep 10
message 'while the phone saves its battery'
save_nothing
wake_up

# is_on <WIFI|MOBILE>: how the phone reaches the internet.
is_on() {
  local networks
  networks="$(shell 'dumpsys connectivity')"
  [[ "$networks" =~ Active\ default\ network:\ ([0-9]+) ]] &&
    grep "NetworkAgentInfo.*network{${BASH_REMATCH[1]}}" <<<"$networks" | grep -cE "ni\{(\[type: )?$1" >/dev/null
}
save_data() {
  shell 'cmd netpolicy set restrict-background true' >/dev/null
  withholds_network background
}
until_true 20 save_data || fail 'the phone does not save mobile data'
until_true 60 is_on WIFI || connection_fails 'the phone has no Wi-Fi'
message 'over Wi-Fi'
reconnects 'the change to the mobile network' shell 'su 0 svc wifi disable'
until_true 20 is_on MOBILE || connection_fails 'the phone has no mobile network'
message 'over the mobile network, while the phone saves mobile data'
save_nothing
reconnects 'the change back to Wi-Fi' shell 'su 0 svc wifi enable'
until_true 60 is_on WIFI || connection_fails 'the phone does not go back to Wi-Fi'
message 'over Wi-Fi again'

# The app cannot do anything about it, and the system starts the service again.
reconnects 'the end of the process' shell "su 0 kill -9 \$(pidof $package)"
message 'after that'

start_phone() {
  shell "am force-stop $package"
  # Android 9 still lists the process for a moment.
  until_true 20 eval '! is_running' || fail 'the app does not end'
  # To this app only, with the flag that it takes for one that was stopped by force.
  shell "su 0 am broadcast -f 0x20 -a android.intent.action.BOOT_COMPLETED -p $package" >/dev/null
}
reconnects 'a start of the phone' start_phone
message 'after that'

# The system ends the app to put a new version in its place, and tells it so afterwards. The
# user need not open it for messages to reach them again.
install_app || fail 'the app is not updated'
until_true 60 is_running || connection_fails 'nothing starts the app after its update'
message 'after an update of the app'

echo '== what a notification says'
log_in true
push '!channel:a.usir.test' event-2
push '!channel:a.usir.test' mention-2
garden=("Garden|Birds|Carol: hello|$(number $((messages + 1)))" "Garden|Birds|Carol mentioned you: hello|$(number 2)")
until_true 20 say private "${garden[@]}" || connection_fails 'not who wrote what'
push '!chat:a.usir.test' event-3
until_true 20 say private "Bob||Asks you to come online|$(number 0)" "${garden[@]}" ||
  connection_fails 'not a notification for each conversation'
shell "run-as $package sh -c 'echo {\\\"language\\\":\\\"zh-Hans\\\"} >no_backup/core/phone.json'"
push '!chat:a.usir.test' event-4
until_true 20 say private "Bob||叫你上线|$(number 0)" "${garden[@]}" ||
  connection_fails 'not in the language of the app'
# Android 11 and older ones do not tell.
[ "$api" -lt 31 ] || say public 'New message|||0' 'New message|||0' '有新消息|||0' ||
  connection_fails 'the lock screen says too much'
notices private

to_homeserver -X POST "http://127.0.0.1:$port/test/end" >/dev/null
until_true 20 has_no_connection_notice || connection_fails 'the connection does not end with the login'
until_true 20 has_no_job 1 || connection_fails 'something starts the connection again'
echo 'the connection ended with the login'
tap_notice 叫你上线
until_true 30 in_front "$package/" || fail 'the notification does not open the app'
until_true 60 has_no_notice || connection_fails 'a notification is still there'
echo 'the notifications are gone'

for number in $(seq "$messages"); do
  is_noted "message-$number" || fail "the time of message $number is not written down"
done

echo '== closed, and opened again'
# The connection keeps the process when the user closes the app in the list of recent
# apps. The app then starts a second time in there, on the same core library and the same
# messages. The other homeserver has not ended the login.
leave
until_true 20 has_ended || fail 'the app does not end'
port=$((port + 1))
python3 "$here/homeserver.py" "$port" a-token >"$homeserver_log" 2>&1 &
other_homeserver=$!
to_homeserver --retry 10 --retry-connrefused --retry-delay 1 "http://127.0.0.1:$port/test/asked" >/dev/null
log_in false
forget_log
forgotten=$messages
asked=0
stand_in '--ez connect true'
until_true 20 asks_twice || connection_fails 'the phone does not go on asking'

process() { shell "pidof $package"; }
# The number of the task's stack, which on newer Androids is that of the task.
task() {
  shell 'am stack list' | awk -v app=" $package/" '
    match($0, /[Ii]d=[0-9]+ bounds/) && !/taskId/ { id = substr($0, RSTART + 3) + 0 }
    index($0, app) { print id; exit }'
}
has_no_page() { [ -z "$(task)" ]; }
# The chat with Bob, out of the messages that the phone keeps.
shows_messages() { grep -q 'Bob' <<<"$(screen_text)"; }
before="$(process)"
pictures() { to_homeserver "http://127.0.0.1:$port/test/pictures"; }
# opens <when>: the app, in the process that is there.
opens() {
  local start
  asked_before="$(pictures)"
  start="$(date +%s%3N)"
  shell "am start -n $activity" >/dev/null
  until_true 60 shows_messages || connection_fails "the app does not show the messages $1: $(screen_text)"
  echo "the messages are there $1: after $(($(date +%s%3N) - start)) ms"
  [ "$(process)" = "$before" ] || fail "another process $1: $before, $(process)"
}
asks_for_picture() { [ "$(pictures)" -gt "$asked_before" ]; }
# closes [<command...>]: the app, while it waits for the picture of the community, which never
# comes. The command runs just before.
closes() {
  local page
  tap 社群
  # The login is not a member of it any more, by what this homeserver says.
  tap 以前的社群
  until_true 20 asks_for_picture || fail "the app does not ask for a picture: $(screen_text)"
  "$@"
  page="$(task)"
  [ -n "$page" ] || fail "the app has no task: $(shell 'am stack list')"
  shell "am stack remove $page"
  until_true 20 has_no_page || fail 'the app is not closed'
  sleep 2
  [ "$(process)" = "$before" ] || fail "the process has ended with the page: $before, $(process)"
}
opens 'the first time'
closes
message 'after the app was closed'
opens 'the second time'
closes network disable
opens 'the third time, without a network'
network enable
# Such as the page that was closed.
nothing_left_open

[ "$(crashes)" = "$crashed_before" ] || {
  crash_log | tail -n 60 >&2
  fail 'the app has crashed, and nobody saw it'
}
