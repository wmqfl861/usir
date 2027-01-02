#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Release packages on an Android emulator:
#
#   tests/e2e/wp9/android_release.sh <device> <directory for the logs> <apk>...
#
# The other tests are debug builds of the app. In a release build R8 takes out
# and renames code, and Dart is compiled ahead of time. What
# app/android/check_release.sh finds in the packages has to work as well:
#
#   1. Each package opens and shows its first page, for which it needs the core
#      library.
#   2. In an app that is built in the same way, but has a test in the place of
#      the pages, the core library passes its self-check, which uses the phone's
#      secret store, and has Android check the certificates of servers.
#
# The packages for phones are for arm64, and so are the test builds: it is this
# machine code that users run. Google's emulators for x86_64 translate it, from
# Android 11 on
# (https://android-developers.googleblog.com/2020/03/run-arm-apps-on-android-emulator.html).
#
# Needs Flutter, the Android SDK, openssl, python3 and an emulator whose system
# image allows `adb root` (google_apis, not google_apis_playstore).

set -euo pipefail

if [ $# -lt 3 ]; then
  echo "usage: $0 <device> <directory for the logs> <apk>..." >&2
  exit 2
fi
serial="$1"
logs="$(realpath "$2")"
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
# shellcheck source=tests/e2e/wp9/emulator.sh
. "$here/emulator.sh"
again_after_a_crash "$@"
shift 2
apkanalyzer="${ANDROID_HOME:+$ANDROID_HOME/cmdline-tools/latest/bin/}apkanalyzer"

trap '"$adb" -s "$serial" uninstall "$package" >/dev/null 2>&1 || true' EXIT

# text <file> <name>: one of the app's texts, in English, which the emulator speaks.
text() {
  python3 -c 'import json, sys; print(json.load(open(sys.argv[1], encoding="utf-8"))[sys.argv[2]])' \
    "$root/app/lib/features/$1/l10n/$1_en.arb" "$2"
}
shows() { grep -qF "$1" <<<"$(screen_text)"; }

app="$package"
for apk in "$@"; do
  # The measuring app has one of its own.
  package="$("$apkanalyzer" manifest application-id "$apk")"
  case "$package" in
    *.measure) first="$(text measure measureAbout)" ;;
    *) first="$(text account accountSlogan)" ;;
  esac
  "$adb" -s "$serial" install "$apk" >/dev/null
  shell "am start -n $package/org.usir.app.MainActivity" >/dev/null
  until_true 120 shows "$first" || {
    "$adb" -s "$serial" logcat -d -b crash | tail -n 60 >&2 || true
    fail "$(basename "$apk") does not show: $first"
  }
  echo "$(basename "$apk") opens"
  "$adb" -s "$serial" uninstall "$package" >/dev/null
done
package="$app"

# in_release <name of the log> <command...>
export DEVICE_TEST_RELEASE=android-arm64
in_release() {
  local status=success
  "${@:2}" "$logs/$1.log" || status=failure
  "$root/tools/ci/device-test-log.sh" "$status" "$logs/$1.log"
  [ "$status" = success ]
}
selfcheck() { (cd "$root/app" && ../tools/ci/device-test.sh "$serial" integration_test/selfcheck_test.dart "$1"); }
in_release release-selfcheck selfcheck
in_release release-https "$here/android_https.sh" "$serial"
