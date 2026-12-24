#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# The app on an Android emulator, with the core library of its package and a
# real server:
#
#   tests/e2e/wp7/android_app.sh <device> <log file>
#
# Runs app/integration_test/server_test.dart through tools/ci/device-test.sh:
# signs up on hs1 of the development environment with an email address, a key
# identity and a Google account, and goes through the three tabs. Meanwhile
# the emulator finds hs1.usir.test on this machine and trusts its certificate.
#
# Needs the environment (tools/dev/env.sh up), Flutter, openssl and an
# emulator whose system image allows `adb root` (google_apis, not
# google_apis_playstore).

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

name=hs1.usir.test
# The ports there that lead to one of this machine: the ingress proxy of hs1 at
# the port that the app asks, the inbox, and the stand-in for Google.
ports=(443:8443 8025:8025 8090:8090)

cleanup() {
  for port in "${ports[@]}"; do
    "$adb" -s "$serial" reverse --remove "tcp:${port%:*}" >/dev/null 2>&1 || true
  done
  shell 'umount /system/etc/hosts; rm -f /data/local/tmp/usir-hosts' >/dev/null 2>&1 || true
  trust_no_more || true
}
trap cleanup EXIT

become_root
for port in "${ports[@]}"; do
  "$adb" -s "$serial" reverse "tcp:${port%:*}" "tcp:${port#*:}" >/dev/null
done
trust "$("$root/tools/dev/env.sh" ca)"
script_there "$name" <<'SCRIPT'
set -e
hosts=/data/local/tmp/usir-hosts
cp /system/etc/hosts "$hosts"
echo "127.0.0.1 $1" >>"$hosts"
chmod 644 "$hosts"
chcon u:object_r:system_file:s0 "$hosts"
mount -o bind "$hosts" /system/etc/hosts
SCRIPT
grep -qF "$name (127.0.0.1)" <<<"$(shell "ping -c 1 -W 5 $name")" ||
  fail "the emulator does not find $name"

(cd "$root/app" && ../tools/ci/device-test.sh "$serial" integration_test/server_test.dart "$log")
