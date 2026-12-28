#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Two people with the app on two real servers, on this machine:
#
#   tests/e2e/wp8/app.sh
#
# Runs app/integration_test/two_people_test.dart on the device that Flutter
# has for tests, which needs no screen: they sign up on hs1 and hs2 of the
# development environment, meet and write to each other in a community that
# anybody can join and that gets a picture, one lets the other into a second
# one, where they share a file, and invites them into a third one, where they
# share a picture, which goes on to the first one, one makes room on the phone
# and gets both from the servers again, the other deletes the file, they come to
# a private chat, and report that, the picture and the first community. One
# reads the chat in a backup file, deletes everything on the phone, and brings
# it back with that file.
# After that tests/e2e/wp10/app_report.py looks at what the operators have got.
#
# Needs the environment (tools/dev/env.sh up), Flutter and the core library
# for this machine (`cargo build -p usir-ffi` in core/, or USIR_FFI_LIBRARY).
# Adds the two servers to /etc/hosts if they are not there.

set -euo pipefail

root="$(cd "$(dirname "$0")/../../.." && pwd)"
names=hs1.usir.test,hs2.usir.test

# The ingress proxies in the development network, where they listen on the
# port that the app asks.
for entry in "10.231.0.10 hs1.usir.test" "10.231.0.20 hs2.usir.test"; do
  if ! getent hosts "${entry#* }" >/dev/null; then
    as_root=()
    [ "$(id -u)" = 0 ] || as_root=(sudo)
    echo "$entry" | "${as_root[@]}" tee -a /etc/hosts >/dev/null
  fi
done

# The core library asks the system which authorities to trust.
SSL_CERT_FILE="$("$root/tools/dev/env.sh" ca)"
export SSL_CERT_FILE
export USIR_FFI_LIBRARY="${USIR_FFI_LIBRARY:-$root/core/target/debug/libusir_ffi.so}"
# Behind a proxy: not for these servers.
export no_proxy="${no_proxy:+$no_proxy,}$names" NO_PROXY="${NO_PROXY:+$NO_PROXY,}$names"

cd "$root/app"
began="$(date +%s)"
flutter test integration_test/two_people_test.dart -d flutter-tester --reporter expanded "$@"
python3 "$root/tests/e2e/wp10/app_report.py" "$began"
