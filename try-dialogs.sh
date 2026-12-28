#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
set -uo pipefail
adb="$ANDROID_HOME/platform-tools/adb"
there() { timeout 60 "$adb" -s emulator-5554 shell "$1" </dev/null | tr -d '\r'; }
front() { there 'dumpsys window' | sed -n 's/.*mCurrentFocus=Window{[^ ]* [^ ]* \(.*\)}.*/\1/p' | tail -n 1; }
ui() { there 'pidof com.android.systemui'; }

"$adb" -s emulator-5554 root; sleep 8
there 'am start -n com.android.settings/.Settings' ; sleep 15
echo "the setting: $(there 'settings get global hide_error_dialogs')"

# Nobody answers a touch for eight seconds: the system says so after five.
freeze() {
  local pid start=$SECONDS
  pid="$(ui)"
  echo "== $1: system UI is $pid, in front: $(front)"
  there "kill -STOP $pid"
  there 'input tap 540 30' >/dev/null &
  sleep 8
  there "kill -CONT $pid"
  for _ in $(seq 1 14); do
    echo "$((SECONDS - start))s: system UI $(ui), in front: $(front)"
    sleep 4
  done
  there 'logcat -d -b events' | grep -E "am_anr|am_kill|am_proc_died|am_crash" | tail -n 5
}

freeze "as it is"
for spot in $(timeout 60 "$adb" -s emulator-5554 exec-out uiautomator dump /dev/tty </dev/null | tr '>' '\n' | grep -E 'text="(Wait|WAIT|Close app|CLOSE APP|OK)"' | grep -oE '(text|bounds)="[^"]*"' | tr ' ' '_'); do echo "on the screen: $spot"; done
there 'input tap 540 1363'; sleep 5
echo "after a tap on Wait: $(front)"

there 'settings put global hide_error_dialogs 1'
there 'am start -n com.android.settings/.Settings' ; sleep 5
freeze "without dialogs"

echo "== an app that crashes, without dialogs"
there 'logcat -b crash -c'
there 'am crash com.android.settings'
sleep 5
echo "in front: $(front)"
there 'logcat -d -b crash' | head -n 6
echo "== and with them"
there 'settings put global hide_error_dialogs 0'
there 'am start -n com.android.settings/.Settings' ; sleep 5
there 'am crash com.android.settings'; sleep 5
there 'am start -n com.android.settings/.Settings' ; sleep 5
there 'am crash com.android.settings'; sleep 5
echo "in front: $(front)"
