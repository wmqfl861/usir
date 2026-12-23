#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Android copies nothing of the app, neither to the user's cloud nor to a new
# phone (requirement R11-18):
#
#   tests/e2e/wp9/android_backup.sh <device> <debug apk>
#
# Installs the app, puts a file into each directory that Android backs up
# unless the app says no, and asks for both kinds of backup. Android's own
# transport for tests stands in for the cloud and for the new phone; it writes
# what it gets into its own directory, and none of the files may be there. The
# app is gone again at the end.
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
package=org.usir.app
transport=com.android.localtransport/.LocalTransport
marker="usir-backup-test-$RANDOM$RANDOM"

shell() { "$adb" -s "$serial" shell "$@" | tr -d '\r'; }

before="$(shell bmgr list transports | sed -n 's/^ *\* //p')"
cleanup() {
  shell bmgr wipe "$transport" "$package" >/dev/null || true
  shell settings delete secure backup_local_transport_parameters >/dev/null || true
  [ -z "$before" ] || shell bmgr transport "$before" >/dev/null || true
  "$adb" -s "$serial" uninstall "$package" >/dev/null || true
}
trap cleanup EXIT

"$adb" -s "$serial" root >/dev/null
for _ in $(seq 30); do
  [ "$(shell id -u 2>/dev/null)" != 0 ] || break
  sleep 1
done
"$adb" -s "$serial" install -r -t "$apk" >/dev/null
shell run-as "$package" sh -c "'for d in files databases shared_prefs app_other; do mkdir -p \$d; echo $marker >\$d/$marker; done'"
[ "$(shell grep -r -l -F "$marker" "/data/data/$package" | wc -l)" = 4 ] || {
  echo "error: could not put the files into the app" >&2
  exit 1
}

shell bmgr enable true >/dev/null
shell bmgr transport "$transport" >/dev/null
[ "$(shell bmgr list transports | sed -n 's/^ *\* //p')" = "$transport" ] || {
  echo "error: the device has no transport for tests" >&2
  exit 1
}

failed=0
# check <kind of backup> <the transport's setting for it>
check() {
  shell settings put secure backup_local_transport_parameters "$2"
  shell bmgr wipe "$transport" "$package" >/dev/null
  local answer copies
  answer="$(shell bmgr backupnow "$package")"
  echo "$1: $(grep "^Package $package with result" <<<"$answer" || echo "no answer: $answer")"
  copies="$(shell "grep -r -l -F $marker /data/data/com.android.localtransport /data/user_de/0/com.android.localtransport 2>/dev/null" || true)"
  if [ -n "$copies" ] || ! grep -q "^Package $package with result" <<<"$answer"; then
    echo "error: $1 holds files of the app, or did not run: ${copies:-no copies}" >&2
    failed=1
  fi
}
check "the backup to the cloud" is_encrypted=true
check "the transfer to a new phone" is_device_transfer=true
[ "$failed" -ne 0 ] || echo "neither kind of backup holds a file of the app"
exit "$failed"
