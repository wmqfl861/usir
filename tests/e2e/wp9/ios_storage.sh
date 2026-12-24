#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# What an iPhone keeps of the app, on an iOS simulator:
#
#   tests/e2e/wp9/ios_storage.sh <simulator>
#
# The app and its notification extension share a directory for the messages, the
# keys are in the keychain, and iOS does not treat the two alike. Installs
# app/integration_test/storage_app.dart, which has the core library look for a
# key identity on the phone and make one if there is none, and looks at
#
#   1. a start after the first one, which finds the key;
#   2. a start after iOS has lost the shared directory, but not the app: the key
#      is all that is left of the user's account, and must still be there;
#   3. a new installation, for which the keychain still has the keys of the last
#      one: it must not find them;
#   4. a new installation on a phone that has kept the shared directory of the
#      last one as well: neither may be left.
#
# app/ios/UsirCore/SharedStorage.swift says what is known about 2 and 4.

set -euo pipefail

if [ $# -ne 1 ]; then
  echo "usage: $0 <simulator>" >&2
  exit 2
fi
simulator="$1"
here="$(cd "$(dirname "$0")" && pwd)"
root="$here/../../.."
app="$(sed -n "s/.* appId = '\(.*\)';/\1/p" "$root/app/lib/generated/usir_constants.g.dart")"
# shellcheck source=tests/e2e/wp9/simulator.sh
. "$here/simulator.sh"

kept="$(mktemp -d)"
cleanup() {
  rm -rf "${kept:?}"
  xcrun simctl uninstall "$simulator" "$app" >/dev/null 2>&1 || true
}
trap cleanup EXIT

container() { xcrun simctl get_app_container "$simulator" "$app" "$1"; }

# Starts the app and expects that it finds a key that is `old`, the one of the
# start before, or none, so that it makes a `new` one.
key=
expect() {
  local found was="$key"
  found="$(container data)/tmp/storage.txt"
  xcrun simctl terminate "$simulator" "$app" >/dev/null 2>&1 || true
  rm -f "$found"
  xcrun simctl launch "$simulator" "$app" >/dev/null
  until_true 60 test -s "$found" || fail "$2: the app does not open the core library"
  key="$(cut -d ' ' -f 2- "$found")"
  [ "$(cut -d ' ' -f 1 "$found")" = "$1" ] || fail "$2: $(cat "$found")"
  if [ "$1" = old ]; then [ "$key" = "$was" ]; else [ "$key" != "$was" ]; fi || fail "$2: $key after $was"
  echo "$2: ok"
}
install() { xcrun simctl install "$simulator" "$root/app/build/ios/iphonesimulator/Runner.app"; }

(cd "$root/app" && flutter build ios --simulator --debug -t integration_test/storage_app.dart)
xcrun simctl uninstall "$simulator" "$app"
install
expect new 'the first start'
expect old 'the next start'

xcrun simctl terminate "$simulator" "$app"
shared="$(container "group.$app")"
[ -d "$shared/core" ] || fail "no directory for the core library in $shared"
rm -rf "${shared:?}/core"
expect old 'iOS has lost the shared directory'

xcrun simctl terminate "$simulator" "$app"
touch "$shared/core/left-behind"
cp -R "$shared/core" "$kept/"
xcrun simctl uninstall "$simulator" "$app"
install
expect new 'the app is installed again'

xcrun simctl uninstall "$simulator" "$app"
install
shared="$(container "group.$app")"
mkdir -p "$shared"
cp -R "$kept/core" "$shared/"
expect new 'the shared directory has outlived the app'
[ ! -e "$shared/core/left-behind" ] || fail 'what an earlier installation left behind is still there'
echo 'the shared directory is empty again'
