#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Android copies nothing of the app, neither to the user's cloud nor to a new
# phone (requirement R11-18):
#
#   tests/e2e/wp9/android_backup.sh <device> <debug apk>
#
# Installs the app and opens it once, because Android leaves out an app that
# never ran. Then puts a small file into each directory that Android backs up
# unless the app says no, in place of what the app has written: a debug app
# unpacks more than the 25 MB that Android takes from one app. Asks for both
# kinds of backup. Android's own transport for tests stands in for the cloud and
# for the new phone; it writes what it gets into its own directory, and none of
# the files may be there. At the end the app is gone again and the device's own
# settings for backups are back.
#
# Needs an emulator whose system image allows `adb root` (google_apis, not
# google_apis_playstore), and an app that may be debugged, for `run-as`.

set -euo pipefail

if [ $# -ne 2 ]; then
  echo "usage: $0 <device> <debug apk>" >&2
  exit 2
fi
serial="$1"
apk="$2"
adb="${ANDROID_HOME:+$ANDROID_HOME/platform-tools/}adb"
# shellcheck source=tests/e2e/wp9/names.sh
. "$(dirname "$0")/names.sh"
package="$app_id"
transport=com.android.localtransport/.LocalTransport
marker="usir-backup-test-$RANDOM$RANDOM"

# What is going on, for the message when it fails or an answer does not come.
step=
limit=30
on_device() { timeout "$limit" "$adb" -s "$serial" "$@" </dev/null; }
shell() { on_device shell "$@" | tr -d '\r'; }

before=
enabled=
cleanup() {
  local status=$?
  if [ "$status" -ne 0 ] && [ -n "$step" ]; then
    echo "error: stopped at: $step ($([ "$status" -ne 124 ] || echo "no answer after $limit s, ")status $status)" >&2
  fi
  limit=10
  shell bmgr wipe "$transport" "$package" >/dev/null || true
  shell settings delete secure backup_local_transport_parameters >/dev/null || true
  [ -z "$before" ] || shell bmgr transport "$before" >/dev/null || true
  [[ "$enabled" != *disabled* ]] || shell bmgr enable false >/dev/null || true
  on_device uninstall "$package" >/dev/null || true
}
trap cleanup EXIT

step="reading the settings for backups"
before="$(shell bmgr list transports | sed -n 's/^ *\* //p')"
enabled="$(shell bmgr enabled)"

step="restarting adbd as root"
on_device root >/dev/null
limit=5
for _ in $(seq 10); do
  [ "$(shell id -u 2>/dev/null)" != 0 ] || break
  sleep 1
done
[ "$(shell id -u)" = 0 ]
step="installing the app"
limit=120
on_device install -r -t "$apk" >/dev/null
limit=30
step="opening the app"
shell am start -W -n "$package/org.usir.app.MainActivity" >/dev/null
shell input keyevent HOME
[[ "$(shell dumpsys package "$package")" == *" stopped=false "* ]]
step="ending the app"
# Not with force-stop, after which Android leaves it out again.
shell "kill -9 \$(pidof $package)"
step="putting the files into the app"
shell run-as "$package" sh -c "'rm -rf ./*; for d in files databases shared_prefs app_other; do mkdir -p \$d; echo $marker >\$d/$marker; done'"
[ "$(shell grep -r -l -F "$marker" "/data/data/$package" | wc -l)" = 4 ] || {
  echo "error: could not put the files into the app" >&2
  exit 1
}

step="choosing the transport for tests"
shell bmgr enable true >/dev/null
shell bmgr transport "$transport" >/dev/null
[ "$(shell bmgr list transports | sed -n 's/^ *\* //p')" = "$transport" ] || {
  echo "error: the device has no transport for tests" >&2
  exit 1
}

failed=0
# check <kind of backup> <the transport's setting for it> <Android's answer>
#
# No other answer counts: when Android skips the app for a reason of its own,
# such as "Size quota exceeded", none of the files is there either.
check() {
  step="$1: preparing the transport"
  shell settings put secure backup_local_transport_parameters "$2"
  shell bmgr wipe "$transport" "$package" >/dev/null
  local answer copies
  step="$1: bmgr backupnow"
  limit=120
  answer="$(shell bmgr backupnow "$package")"
  limit=30
  answer="$(sed -n "s/^Package $package with result: //p" <<<"$answer")"
  echo "$1: ${answer:-no answer}"
  step="$1: looking into the transport's directory"
  copies="$(shell "grep -r -l -F $marker /data/data/com.android.localtransport /data/user_de/0/com.android.localtransport 2>/dev/null; true")"
  if [ -n "$copies" ]; then
    echo "error: $1 holds files of the app: $copies" >&2
    failed=1
  elif [ "$answer" != "$3" ]; then
    echo "error: $1: the app's settings should have made Android answer: $3" >&2
    failed=1
  fi
}
check "the backup to the cloud" is_encrypted=true "Backup is not allowed"
# From Android 12 on the app's general "no" is only for the cloud, and the app is asked for
# files and hands over none. This is what the transport says to that.
nothing="Transport rejected package because it wasn't able to process it at the time"
[ "$(shell getprop ro.build.version.sdk)" -ge 31 ] || nothing="Backup is not allowed"
check "the transfer to a new phone" is_device_transfer=true "$nothing"
step=
[ "$failed" -ne 0 ] || echo "neither kind of backup holds a file of the app"
exit "$failed"
