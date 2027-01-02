#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# The core library of the app talks to HTTPS servers from an Android emulator,
# and Android checks their certificates (docs/adr/0016):
#
#   tests/e2e/wp9/android_https.sh <device> <log file>
#
# Starts the servers of https_servers.py on this machine, adds one of their
# two certificate authorities to those of the emulator's system and the other
# to those that its user has installed, and runs
# app/integration_test/https_test.dart through tools/ci/device-test.sh. Then
# checks that no server with a bad certificate got a request. At the end the
# authorities are gone again; adbd stays root.
#
# Needs Flutter, openssl, python3 and an emulator whose system image allows
# `adb root` (google_apis, not google_apis_playstore).

set -euo pipefail

if [ $# -ne 2 ]; then
  echo "usage: $0 <device> <log file>" >&2
  exit 2
fi
serial="$1"
log="$(realpath -m "$2")"
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
# shellcheck source=tests/e2e/wp9/emulator.sh
. "$here/emulator.sh"
again_after_a_crash "$@"

# The keys are in here; only this user can read it.
work="$(mktemp -d)"
servers=
user_file=

cleanup() {
  if [ -n "$user_file" ]; then
    trust_no_more || true
    shell "rm -f /data/local/tmp/user_ca.pem /data/misc/user/0/cacerts-added/$user_file" || true
  fi
  [ -z "$servers" ] || kill "$servers" 2>/dev/null || true
  rm -rf "$work"
}
trap cleanup EXIT

python3 "$here/https_servers.py" "$work" >"$work/requests.log" &
servers=$!
until grep -q '^ready$' "$work/requests.log"; do
  kill -0 "$servers" 2>/dev/null || { echo "error: the test servers did not start" >&2; exit 1; }
  sleep 0.5
done

become_root
# Android finds an authority by the hash of its name.
user_file="$(openssl x509 -in "$work/user_ca.pem" -noout -subject_hash_old).0"
trust "$work/system_ca.pem"
"$adb" -s "$serial" push "$work/user_ca.pem" /data/local/tmp/user_ca.pem >/dev/null
script_there "$user_file" <<'SCRIPT'
set -e
# Where the settings of Android put an authority that the user installs.
installed=/data/misc/user/0/cacerts-added
mkdir -p "$installed"
cp /data/local/tmp/user_ca.pem "$installed/$1"
chown -R system:system "$installed"
chmod 755 "$installed"
chmod 644 "$installed/$1"
restorecon -R "$installed"
SCRIPT

(cd "$root/app" && ../tools/ci/device-test.sh "$serial" integration_test/https_test.dart "$log")

grep -q '^good /_matrix/client/versions$' "$work/requests.log" || {
  echo "error: the server with the good certificate got no request" >&2
  exit 1
}
if grep -v -e '^ready$' -e '^good ' "$work/requests.log" >&2; then
  echo "error: these servers have a bad certificate and still got a request" >&2
  exit 1
fi
echo "only the server with the good certificate got requests: $(grep -c '^good ' "$work/requests.log")"
