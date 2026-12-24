#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Two people with the app on two real servers, on an Android emulator:
#
#   tests/e2e/wp8/android_app.sh <device> <log file>
#
# Runs app/integration_test/two_people_test.dart, as app.sh does on this
# machine, through tools/ci/device-test.sh, with the core library of the app's
# package. Meanwhile the emulator finds hs1.usir.test and hs2.usir.test in the
# development network and trusts their certificates, and the addresses of their
# relays, which are those of this machine, lead here. As there,
# tests/e2e/wp10/app_report.py then looks at what the operators have got.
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

# The ingress proxies, which listen on the port that the app asks. What the
# emulator connects to, this machine connects to for it.
servers=("10.231.0.10 hs1.usir.test" "10.231.0.20 hs2.usir.test")
# The ports there that lead to the same one of this machine: the inbox and the
# relays of both servers, which the emulator thus reaches over TCP.
ports=(8025 3478 3479)

cleanup() {
  for port in "${ports[@]}"; do
    "$adb" -s "$serial" reverse --remove "tcp:$port" >/dev/null 2>&1 || true
  done
  shell 'umount /system/etc/hosts; rm -f /data/local/tmp/usir-hosts' >/dev/null 2>&1 || true
  trust_no_more || true
}
trap cleanup EXIT

become_root
for port in "${ports[@]}"; do
  "$adb" -s "$serial" reverse "tcp:$port" "tcp:$port" >/dev/null
done
trust "$("$root/tools/dev/env.sh" ca)"
script_there "${servers[@]/ /=}" <<'SCRIPT'
set -e
hosts=/data/local/tmp/usir-hosts
cp /system/etc/hosts "$hosts"
for server; do echo "${server%=*} ${server#*=}" >>"$hosts"; done
chmod 644 "$hosts"
chcon u:object_r:system_file:s0 "$hosts"
mount -o bind "$hosts" /system/etc/hosts
SCRIPT

began="$(date +%s)"
(cd "$root/app" && ../tools/ci/device-test.sh "$serial" integration_test/two_people_test.dart "$log")
python3 "$root/tests/e2e/wp10/app_report.py" "$began"
