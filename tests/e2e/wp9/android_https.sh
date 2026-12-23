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
adb="${ANDROID_HOME:+$ANDROID_HOME/platform-tools/}adb"

# The keys are in here; only this user can read it.
work="$(mktemp -d)"
servers=
user_file=

# on_device <argument...>: runs the shell script of standard input there.
on_device() { "$adb" -s "$serial" shell sh -s -- "$@"; }

cleanup() {
  if [ -n "$user_file" ]; then
    on_device "$user_file" <<'SCRIPT' || true
module=/apex/com.android.conscrypt/cacerts
if [ -d "$module" ]; then
  for zygote in $(pidof zygote zygote64); do
    nsenter --mount=/proc/$zygote/ns/mnt -- /system/bin/umount "$module"
  done
else
  umount /system/etc/security/cacerts
fi 2>/dev/null
rm -rf /data/local/tmp/usir-https "/data/misc/user/0/cacerts-added/$1"
SCRIPT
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

"$adb" -s "$serial" root >/dev/null
for _ in $(seq 30); do
  [ "$("$adb" -s "$serial" shell id -u 2>/dev/null | tr -d '\r')" != 0 ] || break
  sleep 1
done

# Android finds an authority by the hash of its name.
system_file="$(openssl x509 -in "$work/system_ca.pem" -noout -subject_hash_old).0"
user_file="$(openssl x509 -in "$work/user_ca.pem" -noout -subject_hash_old).0"
"$adb" -s "$serial" shell 'rm -rf /data/local/tmp/usir-https && mkdir -m 700 /data/local/tmp/usir-https'
"$adb" -s "$serial" push "$work/system_ca.pem" "$work/user_ca.pem" /data/local/tmp/usir-https/ >/dev/null
store=/system/etc/security/cacerts
"$adb" -s "$serial" shell "[ ! -d /apex/com.android.conscrypt/cacerts ]" || store=/apex/com.android.conscrypt/cacerts
"$adb" -s "$serial" pull "$store" "$work/store" >/dev/null
isrg=()
for file in "$work"/store/*; do
  if openssl x509 -in "$file" -noout -subject 2>/dev/null | grep ISRG; then isrg+=("$(basename "$file")"); fi
done
echo "USIR_SELFCHECK system: Android $("$adb" -s "$serial" shell getprop ro.build.version.release), $(ls "$work/store" | wc -l) roots, taken out for Let's Encrypt: ${isrg[*]:-none there}"
on_device "$system_file" "$user_file" "${isrg[@]}" <<'SCRIPT'
set -e
cd /data/local/tmp/usir-https
module=/apex/com.android.conscrypt/cacerts
system=/system/etc/security/cacerts
[ ! -d "$module" ] || system="$module"
cp -R "$system" cacerts
cp system_ca.pem "cacerts/$1"
own="$1" installed_ca="$2"
shift 2
for file in "$@"; do rm "cacerts/$file"; done
set -- "$own" "$installed_ca"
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

# Where the settings of Android put an authority that the user installs.
installed=/data/misc/user/0/cacerts-added
mkdir -p "$installed"
cp user_ca.pem "$installed/$2"
chown -R system:system "$installed"
chmod 755 "$installed"
chmod 644 "$installed/$2"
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
