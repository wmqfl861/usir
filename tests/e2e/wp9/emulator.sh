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

# stay_awake, stay_awake_no_more: when the phone sleeps, the processor of an emulator with
# Android 7 stops as well. Then no message wakes it up, and this computer does not get through
# to it any more. With this only Android sleeps.
stay_awake() { shell "su 0 sh -c 'echo usir-test >/sys/power/wake_lock'"; }
stay_awake_no_more() { shell "su 0 sh -c 'echo usir-test >/sys/power/wake_unlock' 2>/dev/null"; }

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
  script_there "$name" <<'SCRIPT'
set -e
hosts=/data/local/tmp/usir-hosts
cp /system/etc/hosts "$hosts"
echo "127.0.0.1 $1" >>"$hosts"
chmod 644 "$hosts"
chcon u:object_r:system_file:s0 "$hosts"
mount -o bind "$hosts" /system/etc/hosts
SCRIPT
  grep -qF "$name (127.0.0.1)" <<<"$(shell "ping -c 1 -W 5 $name")" || fail "the emulator does not find $name"
}

lead_here_no_more() {
  "$adb" -s "$serial" reverse --remove-all >/dev/null 2>&1 || true
  shell 'umount /system/etc/hosts; rm -f /data/local/tmp/usir-hosts' >/dev/null 2>&1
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

# tap_notice <regular expression>: taps the notification that says this.
tap_notice() {
  shell 'cmd statusbar expand-notifications'
  tap "$1"
}
