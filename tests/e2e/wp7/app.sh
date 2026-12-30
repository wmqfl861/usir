#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# The app with the real core library and a real server, on this machine:
#
#   tests/e2e/wp7/app.sh
#
# Runs app/integration_test/server_test.dart on the device that Flutter has
# for tests, which needs no screen: signs up on hs1 of the development
# environment with an email address, a key identity and a Google account, goes
# through the three tabs, logs in again with a backup file, and on another
# phone, which is a second app there. tests/e2e/wp10/app_suspended.py then has
# the operator of hs1 delete a message, close a community and suspend an
# account, whose owner finds out why, and act on a report, which whoever
# reported finds out.
#
# Needs the environment (tools/dev/env.sh up), Flutter and the core library
# for this machine (`cargo build -p usir-ffi` in core/, or USIR_FFI_LIBRARY).
# Adds hs1.usir.test to /etc/hosts if it is not there.

set -euo pipefail

root="$(cd "$(dirname "$0")/../../.." && pwd)"
name=hs1.usir.test
# Its ingress proxy in the development network, where it listens on the port
# that the app asks.
address=10.231.0.10

if ! getent hosts "$name" >/dev/null; then
  as_root=()
  [ "$(id -u)" = 0 ] || as_root=(sudo)
  echo "$address $name" | "${as_root[@]}" tee -a /etc/hosts >/dev/null
fi

# The core library asks the system which authorities to trust.
SSL_CERT_FILE="$("$root/tools/dev/env.sh" ca)"
export SSL_CERT_FILE
export USIR_FFI_LIBRARY="${USIR_FFI_LIBRARY:-$root/core/target/debug/libusir_ffi.so}"
# Behind a proxy: not for this server.
export no_proxy="${no_proxy:+$no_proxy,}$name" NO_PROXY="${NO_PROXY:+$NO_PROXY,}$name"

cd "$root/app"
flutter test integration_test/server_test.dart -d flutter-tester --reporter expanded
python3 "$root/tests/e2e/wp10/app_suspended.py"
