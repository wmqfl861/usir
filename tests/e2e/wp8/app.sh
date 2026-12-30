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
# shellcheck source=tests/e2e/wp8/servers.sh
. "$root/tests/e2e/wp8/servers.sh"

cd "$root/app"
began="$(date +%s)"
flutter test integration_test/two_people_test.dart -d flutter-tester --reporter expanded "$@"
python3 "$root/tests/e2e/wp10/app_report.py" "$began"
