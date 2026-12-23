# SPDX-License-Identifier: AGPL-3.0-only
# shellcheck shell=bash
#
# What the emulator tests of this directory do like a user: looking at the
# screen and tapping. To be sourced, with the emulator in $serial.
# shellcheck disable=SC2034,SC2154

adb="${ANDROID_HOME:+$ANDROID_HOME/platform-tools/}adb"
package=org.usir.app

# Runs one line of shell on the emulator.
shell() { timeout 60 "$adb" -s "$serial" shell "$1" </dev/null | tr -d '\r'; }

# What comes from outside the phone.
emulator() { timeout 60 "$adb" -s "$serial" emu "$@" </dev/null >/dev/null; }

api="$(shell 'getprop ro.build.version.sdk')"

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

# The texts on the screen, each with the middle of its place.
screen_text() {
  timeout 60 "$adb" -s "$serial" exec-out uiautomator dump /dev/tty </dev/null | python3 -c '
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
  if [ "$api" = 30 ]; then
    # Android 11 does not say of its own taps that a finger made them, and its list of
    # files takes no others.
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
