# SPDX-License-Identifier: AGPL-3.0-only
# shellcheck shell=bash
#
# What the emulator tests of this directory do like a user: looking at the
# screen and tapping. To be sourced, with the emulator in $serial.
# shellcheck disable=SC2034,SC2154

adb="${ANDROID_HOME:+$ANDROID_HOME/platform-tools/}adb"
# shellcheck source=tests/e2e/wp9/names.sh
. "$(dirname "${BASH_SOURCE[0]}")/names.sh"
package="$app_id"
# What the icon opens. The names of the classes stay when the app gets another id.
activity="$package/org.usir.app.MainActivity"

# Runs one line of shell on the emulator.
shell() { timeout 60 "$adb" -s "$serial" shell "$1" </dev/null | tr -d '\r'; }

# script_there <argument...>: runs the shell script of standard input on the emulator.
script_there() { "$adb" -s "$serial" shell sh -s -- "$@"; }

# What comes from outside the phone.
emulator() { timeout 60 "$adb" -s "$serial" emu "$@" </dev/null >/dev/null; }

api="$(shell 'getprop ro.build.version.sdk')"
# What Flutter calls its processor.
case "$(shell 'getprop ro.product.cpu.abi')" in
  arm64*) platform=android-arm64 ;;
  *) platform=android-x64 ;;
esac

fail() {
  echo "error: $1" >&2
  echo "in front: $(front)" >&2
  screen_text | head -c 4000 >&2 || true
  exit 1
}

# until_true <seconds> <command...>
until_true() {
  local end=$((SECONDS + $1))
  shift
  until "$@"; do
    [ "$SECONDS" -lt "$end" ] || return 1
    sleep 0.5
  done
}

# again_after_a_crash <argument of the script...>: goes on with the script, and does all of it
# once more when it has failed and Android itself has crashed meanwhile. The emulator's graphics
# have brought down Android 7 like that. Comes before the script does anything.
again_after_a_crash() {
  local before status=0
  [ -z "${USIR_GOES_AGAIN:-}" ] || return 0
  export USIR_GOES_AGAIN=1
  before="$(system_crashes)"
  "$0" "$@" || status=$?
  if [ "$status" != 0 ] && [ "$(system_crashes)" -gt "$before" ]; then
    echo 'Android itself has crashed on this emulator: all of it once more' >&2
    until_true 180 is_up || fail 'Android does not come back'
    status=0
    "$0" "$@" || status=$?
  fi
  exit "$status"
}
system_crashes() {
  shell 'logcat -b crash -d' | grep -cE '>>> system_server <<<|FATAL EXCEPTION IN SYSTEM PROCESS' || true
}
is_up() { [ -n "$(shell 'pm path android' 2>/dev/null)" ] && [ -n "$(front)" ]; }

# The window that has the keyboard, such as "org.usir.app/org.usir.app.MainActivity".
front() { shell 'dumpsys window' | sed -n 's/.*mCurrentFocus=Window{[^ ]* [^ ]* \(.*\)}.*/\1/p' | tail -n 1; }
in_front() { grep -q "$1" <<<"$(front)"; }
# Nothing is in front for a moment while the next window opens.
not_in_front() { grep -qP "^(?!.*$1)." <<<"$(front)"; }

# What is on the screen, as the system describes it (XML).
screen() { timeout 60 "$adb" -s "$serial" exec-out uiautomator dump /dev/tty </dev/null; }

# The texts on the screen, each with the middle of its place.
screen_text() {
  screen | python3 -c '
import re, sys
from xml.etree import ElementTree
found = re.search(r"<\?xml.*</hierarchy>", sys.stdin.read(), re.S)
for node in ElementTree.fromstring(found[0]).iter("node") if found else []:
    left, top, right, bottom = map(int, re.findall(r"\d+", node.get("bounds")))
    text = node.get("text") or node.get("content-desc")
    if text:
        print((left + right) // 2, (top + bottom) // 2, text)
'
}

# places <regular expression>: where the texts are that it describes as a whole.
places() { grep -iE "^[0-9]+ [0-9]+ ($1)$" <<<"$(screen_text)" | cut -d ' ' -f 1,2 || true; }

# touch <x> <y>, hold <x> <y>
touch() { press "$1" "$2" 100; }
hold() { press "$1" "$2" 1500; }

# press <x> <y> <milliseconds>
press() {
  if [ "$api" = 24 ] || [ "$api" = 30 ]; then
    # Android 7 and 11 do not say of their own taps that a finger made them, and their
    # list of files takes no others.
    emulator event mouse "$1" "$2" 0 1
    sleep "$3e-3"
    emulator event mouse "$1" "$2" 0 0
  else
    shell "input swipe $1 $2 $1 $2 $3"
  fi
}

# tap <regular expression>: taps the first of them.
tap() {
  local place
  for _ in $(seq 20); do
    read -ra place <<<"$(places "$1" | head -n 1)"
    if [ "${#place[@]}" = 2 ]; then
      touch "${place[@]}"
      return
    fi
    sleep 1
  done
  fail "nothing to tap: $1"
}

# await <regular expression>: waits until the screen has a text that it describes as a whole.
await() { until_true 60 shows "$1" || fail "not on the screen: $1"; }
shows() { [ -n "$(places "$1")" ]; }
# shows_line <text>: whether a text on the screen has this line.
shows_line() { grep -qE "^([0-9]+ [0-9]+ )?$1$" <<<"$(screen_text)"; }

# tap_below <regular expression>: taps this, which may be further down on the page.
tap_below() {
  local width height
  IFS='x ' read -r width height <<<"$(shell 'wm size' | sed -n 's/.*: //p' | tail -n 1)"
  for _ in $(seq 6); do
    ! shows "$1" || break
    shell "input swipe $((width / 2)) $((height * 7 / 10)) $((width / 2)) $((height * 3 / 10)) 600"
  done
  tap "$1"
}

# tap_corner: taps the button at the right end of the title bar. All that it says is a hint for
# who holds it down, which newer Androids keep to themselves.
tap_corner() {
  local place
  read -ra place <<<"$(screen | python3 -c '
import re, sys
from xml.etree import ElementTree
found = re.search(r"<\?xml.*</hierarchy>", sys.stdin.read(), re.S)
nodes = ElementTree.fromstring(found[0]).iter("node") if found else []
buttons = [
    tuple(map(int, re.findall(r"\d+", node.get("bounds"))))
    for node in nodes
    if node.get("clickable") == "true"
]
if buttons:
    bar = min(top for _, top, _, _ in buttons) + 40
    left, top, right, bottom = max((it for it in buttons if it[1] < bar), key=lambda it: it[2])
    print((left + right) // 2, (top + bottom) // 2)
')"
  [ "${#place[@]}" = 2 ] || fail 'no button in the corner'
  touch "${place[@]}"
}

# tap_field [<number>]: this text field on the screen, the first one without a number, gets the
# keyboard.
tap_field() {
  local place
  read -ra place <<<"$(screen | grep -oE 'class="android.widget.EditText"[^>]*' | sed -n "${1:-1}p" |
    sed -E 's/.*bounds="\[([0-9]+),([0-9]+)\]\[([0-9]+),([0-9]+)\]".*/\1 \2 \3 \4/')"
  [ "${#place[@]}" = 4 ] || fail 'no text field on the screen'
  touch $(((place[0] + place[2]) / 2)) $(((place[1] + place[3]) / 2))
  sleep 1
}
# enter <text> [<regular expression>]: types a text without spaces into the field that has the
# keyboard. Once in a while the keyboard of an emulator crashes and a letter is lost, so this
# looks at the field, and types the text anew if it is not all there. A field that goes away as
# soon as it is full leaves something else on the screen: that is the second argument.
enter() {
  for _ in 1 2 3; do
    shell "input text '$1'"
    ! until_true 15 has_entered "$@" || return 0
    shell "input keyevent MOVE_END$(printf ' DEL%.0s' {1..60})"
  done
  fail 'a text field does not have what was typed'
}
has_entered() {
  grep -q "text=\"$1\"[^>]* class=\"android.widget.EditText\"" <<<"$(screen)" ||
    { [ $# = 2 ] && shows "$2"; }
}

# stay_awake, stay_awake_no_more: when the phone sleeps, the processor of an emulator with
# Android 7 stops as well. Then no message wakes it up, and this computer does not get through
# to it any more. With this only Android sleeps.
stay_awake() { shell "su 0 sh -c 'echo usir-test >/sys/power/wake_lock'"; }
stay_awake_no_more() { shell "su 0 sh -c 'echo usir-test >/sys/power/wake_unlock' 2>/dev/null"; }

# fall_asleep, wake_up: the phone sleeps as it does after some hours on a table, when it lets
# apps work only now and then.
fall_asleep() {
  stay_awake
  # Android without Google's part does not fall asleep like that by itself.
  shell 'dumpsys deviceidle enable deep; dumpsys battery unplug; input keyevent SLEEP' >/dev/null
  until_true 30 is_forced_asleep || fail 'the phone does not fall asleep'
}
is_forced_asleep() { grep -q 'orced in to deep idle' <<<"$(shell 'dumpsys deviceidle force-idle')"; }
wake_up() {
  shell 'dumpsys deviceidle unforce; dumpsys battery reset; input keyevent WAKEUP' >/dev/null
  stay_awake_no_more
}

# become_root: from now on the shell there is root's, which the system images google_apis
# allow, not google_apis_playstore.
become_root() { until_true 30 ask_for_root || fail 'the shell is not root'; }
# What `adb root` answers does not count: adbd starts again as root, at times before
# it has said so ("unable to connect for root: closed").
ask_for_root() { is_root || { "$adb" -s "$serial" root >/dev/null 2>&1 && is_root; }; }
is_root() { [ "$(shell 'id -u' 2>/dev/null)" = 0 ]; }

# trust <certificate file>: adds an authority to those that the emulator's system trusts,
# until trust_no_more. Needs become_root.
trust() {
  local file
  # Android finds an authority by the hash of its name.
  file="$(openssl x509 -in "$1" -noout -subject_hash_old).0"
  shell 'rm -rf /data/local/tmp/usir-trust && mkdir -m 700 /data/local/tmp/usir-trust'
  "$adb" -s "$serial" push "$1" "/data/local/tmp/usir-trust/$file" >/dev/null
  script_there "$file" <<'SCRIPT'
set -e
cd /data/local/tmp/usir-trust
module=/apex/com.android.conscrypt/cacerts
system=/system/etc/security/cacerts
[ ! -d "$module" ] || system="$module"
cp -R "$system" cacerts
mv "$1" cacerts/
chown -R root:root cacerts
chmod 755 cacerts
chmod 644 cacerts/*
chcon -R u:object_r:system_file:s0 cacerts
# The copy with our authority goes on top of the real directory, which nothing
# can write to.
if [ "$system" = "$module" ]; then
  # Android 14 and later: each process sees the module through a mount
  # namespace, and apps get theirs from zygote.
  for zygote in $(pidof zygote zygote64); do
    nsenter --mount=/proc/$zygote/ns/mnt -- /system/bin/mount -o bind "$PWD/cacerts" "$module"
    nsenter --mount=/proc/$zygote/ns/mnt -- /system/bin/ls "$module/$1" >/dev/null
  done
else
  mount -o bind "$PWD/cacerts" "$system"
fi
SCRIPT
}

trust_no_more() {
  script_there <<'SCRIPT'
module=/apex/com.android.conscrypt/cacerts
if [ -d "$module" ]; then
  for zygote in $(pidof zygote zygote64); do
    nsenter --mount=/proc/$zygote/ns/mnt -- /system/bin/umount "$module"
  done
else
  umount /system/etc/security/cacerts
fi 2>/dev/null
rm -rf /data/local/tmp/usir-trust
SCRIPT
}

# lead_here <name> <port there>:<port here>...: the emulator finds this server on this
# machine, until lead_here_no_more. Needs become_root.
lead_here() {
  local name="$1" port
  shift
  for port in "$@"; do
    "$adb" -s "$serial" reverse "tcp:${port%:*}" "tcp:${port#*:}" >/dev/null
  done
  lead_to 127.0.0.1 "$name"
}

# lead_to <address> <name>...: the emulator finds each of these servers at the address before
# it, until lead_here_no_more. What it connects to, this machine connects to for it. Needs
# become_root.
lead_to() {
  script_there "$@" <<'SCRIPT'
set -e
hosts=/data/local/tmp/usir-hosts
cp /system/etc/hosts "$hosts"
while [ $# -gt 0 ]; do
  echo "$1 $2" >>"$hosts"
  shift 2
done
chmod 644 "$hosts"
chcon u:object_r:system_file:s0 "$hosts"
mount -o bind "$hosts" /system/etc/hosts
SCRIPT
  while [ $# -gt 0 ]; do
    grep -qF "$2 ($1)" <<<"$(shell "ping -c 1 -W 5 $2")" || fail "the emulator does not find $2"
    shift 2
  done
}

lead_here_no_more() {
  "$adb" -s "$serial" reverse --remove-all >/dev/null 2>&1 || true
  shell 'umount /system/etc/hosts; rm -f /data/local/tmp/usir-hosts' >/dev/null 2>&1
}

# leave: goes to the home screen; the app goes on behind it.
leave() {
  shell 'input keyevent HOME'
  until_true 20 not_in_front "$package/" || fail 'the home screen does not open'
}

# The number of the task's stack, which on newer Androids is that of the task.
task() {
  shell 'am stack list' | awk -v app=" $package/" '
    match($0, /[Ii]d=[0-9]+ bounds/) && !/taskId/ { id = substr($0, RSTART + 3) + 0 }
    index($0, app) { print id; exit }'
}
has_no_page() { [ -z "$(task)" ]; }

# close_app: as a user does in the list of recent apps.
close_app() {
  local page
  page="$(task)"
  [ -n "$page" ] || fail "the app has no task: $(shell 'am stack list')"
  shell "am stack remove $page"
  until_true 20 has_no_page || fail 'the app is not closed'
}

# How often the app has crashed since the phone started, also where nobody sees it: in the
# background a crash is not on the screen, and the system may start the app again.
crashes() { grep -cE "Process: $package(,|$)|>>> $package <<<" <<<"$(crash_log)" || true; }
crash_log() { shell 'logcat -d -b crash'; }

# nothing_left_open: fails when the app has left something open or behind so far, as Android
# itself sees it (StrictStandIn.kt, in debug builds).
nothing_left_open() {
  local left
  # What was used a moment ago may still be in use the first time.
  for _ in 1 2; do
    shell "am broadcast -n '$package/org.usir.app.StrictStandIn\$Leak'" >/dev/null
    sleep 3
  done
  # Without the file that is left open on purpose nothing is proven.
  grep -q 'StrictStandIn\.kt' <<<"$(strict_log)" || fail 'Android does not say what is left open'
  left="$(strict_log | python3 "$(dirname "${BASH_SOURCE[0]}")/left_open.py")" || fail "the app leaves something behind:
$left"
}
strict_log() { shell 'logcat -d -v threadtime -s StrictMode:V'; }

# push <room> <event without its $>: has a push about it arrive.
push() {
  shell "am broadcast -n $package/org.usir.app.PushStandIn --es room_id '$1' --es event_id '\$$2'" >/dev/null
}

# Whether the system shows a notification of the app that there are new messages, or the one of
# its own connection.
has_notice() { shows_notification '[13]'; }
has_no_notice() { ! has_notice; }
has_connection_notice() { shows_notification 2; }
has_no_connection_notice() { ! has_connection_notice; }
shows_notification() {
  grep -q "NotificationRecord(.*pkg=$package .*id=$1 " <<<"$(shell 'dumpsys notification')"
}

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
# tap_notice <regular expression>: taps the notification with this text below its title. On
# Android 16 nothing happens when the title itself is tapped. Of some the first tap only shows
# more, and the second one opens them.
tap_notice() {
  local place
  shell 'cmd statusbar expand-notifications'
  for _ in $(seq 10); do
    read -ra place <<<"$(screen_text | place_of_notice "$1")"
    if [ "${#place[@]}" = 2 ]; then
      touch "${place[@]}"
      ! until_true 5 not_in_front NotificationShade || return 0
    fi
    sleep 1
  done
  screen_text | head -n 12 >&2
  fail "the notification does not open: $1"
}

# place_of_notice <regular expression>: where tap_notice taps, by the texts on the screen.
# Android 16 puts the notifications of an app together by itself. In such a group each is one
# line, with the title before the text, and a tap there opens the app and nothing in it. So
# the group comes first, by the button in the line above its first one.
place_of_notice() {
  python3 -c '
import re, sys
texts = re.findall(r"^(\d+) (\d+) (.*)$", sys.stdin.read(), re.M)
places = [(int(x), int(y), re.fullmatch(sys.argv[1], text, re.I), text) for x, y, text in texts]
for x, y, found, _ in places:
    if found:
        buttons = [it[:2] for it in places if it[3] == "Expand" and it[1] < y]
        if buttons and any(left < x and abs(line - y) < 10 for left, line, _, _ in places):
            x, y = buttons[-1]
        print(x, y)
        break
' "$1"
}
