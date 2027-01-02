#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# The app from the website brings its own update, on an Android emulator:
#
#   tests/e2e/wp9/android_update.sh <device>
#
# Builds app/integration_test/update_app.dart as versions 1 and 2, installs the
# first one, and has the emulator find the website on this machine
# (update_site.py). The website offers one after the other, each in a list that
# the project could have signed:
#
#   1. another app: the app does not hand it on to the system, which would
#      install it;
#   2. version 2, signed with another key: the system does not take it;
#   3. version 2. The system installs it, and then there is nothing newer.
#
# The lists are signed with the placeholder of the release key. Once the constants
# have another one, both versions are built with the placeholder all the same, and
# the constants are put back in the end.
#
# Needs Flutter, the Android SDK, openssl, python3 and an emulator whose system
# image allows `adb root` (google_apis, not google_apis_playstore).

set -euo pipefail

if [ $# -ne 1 ]; then
  echo "usage: $0 <device>" >&2
  exit 2
fi
serial="$1"
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
# shellcheck source=tests/e2e/wp9/emulator.sh
. "$here/emulator.sh"
again_after_a_crash "$@"
website="$(sed -n "s/.*websiteDomain = '\(.*\)';/\1/p" "$root/app/lib/generated/usir_constants.g.dart")"

# Before Android 8 one switch lets all apps install others, and emulators have it on.
unknown_sources=
if [ "$api" -lt 26 ]; then unknown_sources="$(shell 'settings get secure install_non_market_apps')"; fi
allow_all() { shell "settings put secure install_non_market_apps $1"; }

constants="$root/core/usir-types/src/constants.rs"
known_key() { sed -n 's/^pub const ANDROID_RELEASE_KEY: &str = "\(.*\)";$/\1/p' "$constants"; }

work="$(mktemp -d)"
site=
cleanup() {
  # Written anew, not moved back: cargo goes by the time of the last change.
  [ ! -e "$work/constants.rs" ] || cat "$work/constants.rs" >"$constants"
  lead_here_no_more || true
  trust_no_more || true
  "$adb" -s "$serial" uninstall "$package" >/dev/null 2>&1 || true
  [ -z "$unknown_sources" ] || allow_all "$unknown_sources" || true
  [ -z "$site" ] || kill "$site" 2>/dev/null || true
  rm -rf "$work"
}
trap cleanup EXIT

# --- the packages

key="$(python3 "$here/update_site.py" "$work" --key)"
# Unchanged, the file does not make cargo build everything again.
if [ "$(known_key)" != "$key" ]; then
  cp "$constants" "$work/constants.rs"
  sed -i "s/^\(pub const ANDROID_RELEASE_KEY: &str = \"\).*\";\$/\1$key\";/" "$constants"
  [ "$(known_key)" = "$key" ] || fail "no ANDROID_RELEASE_KEY in $constants"
fi

for version in 1 2; do
  (cd "$root/app" && flutter build apk --debug --target-platform "$platform" -t integration_test/update_app.dart \
    --dart-define=USIR_WEBSITE=true --build-name "1.$version.0" --build-number "$version")
  cp "$root/app/build/app/outputs/flutter-apk/app-debug.apk" "$work/version$version.apk"
done

# Every Android has this one.
"$adb" -s "$serial" pull "$(shell 'pm path com.android.shell' | sed 's/^package://')" "$work/other_app.apk" >/dev/null

keytool -genkeypair -keystore "$work/stranger.jks" -storepass stranger -keyalg RSA -dname CN=stranger 2>/dev/null
"$(printf '%s\n' "$ANDROID_HOME"/build-tools/*/apksigner | sort -V | tail -n 1)" sign \
  --ks "$work/stranger.jks" --ks-pass pass:stranger --out "$work/by_a_stranger.apk" "$work/version2.apk"

# --- the website

python3 "$here/update_site.py" "$work" "$website" >"$work/requests.log" &
site=$!
until_true 30 grep -q '^ready$' "$work/requests.log" || { echo 'error: the website did not open' >&2; exit 1; }
become_root
trust "$work/system_ca.pem"
lead_here "$website" 443:18450

# --- the app

# Has the website offer this package as version 2 and starts the app, which asks for it.
offer() {
  echo "2 $work/$1" >"$work/offer"
  shell "am force-stop $package"
  # Only what the app says after this counts. Android 8 often cannot empty its log.
  offer="$1 by $$ after $SECONDS s"
  shell "log -t USIR_OFFER '$offer'"
  shell "am start -n $activity" >/dev/null
}

# says <what>: waits until the app says this in the phone's log.
said() {
  "$adb" -s "$serial" logcat -d -s flutter:I USIR_OFFER:I | sed -n "/$offer/,\$p" | grep 'USIR_UPDATE'
}
has_said() { grep -qE "USIR_UPDATE ($1)\$" <<<"$(said | tr -d '\r')"; }
says() {
  until_true 120 has_said "$1" && return
  said >&2 || true
  fail "the app does not say: $1"
}

installed() { shell "dumpsys package $package" | sed -n 's/.*versionCode=\([0-9]*\) .*/\1/p' | head -n 1; }
is_installed() { [ "$(installed)" = "$1" ]; }
shows() { [ -n "$(places "$1")" ]; }
is_allowed() { grep -q allow <<<"$(shell "appops get $package REQUEST_INSTALL_PACKAGES")"; }

# The first time the system asks whether the app may install others, and leads to the setting.
allow_installing() {
  tap 'settings'
  if [ "$api" -ge 26 ]; then
    tap 'allow from this source'
    until_true 10 is_allowed || fail 'the app may not install others'
    shell 'input keyevent BACK'
    return
  fi
  # The switch is far down in a list, and the system does not go on with what it was asked.
  until_true 30 in_front com.android.settings || fail 'no settings'
  allow_all 1
  offer "$1"
  says 'handed on'
}

"$adb" -s "$serial" install "$work/version1.apk" >/dev/null
[ -z "$unknown_sources" ] || allow_all 0

echo '1. another app'
offer other_app.apk
says 'error USIR_UPDATE_PACKAGE_REFUSED'
is_installed 1 || fail 'the app is another one now'

echo '2. the app, by a stranger'
offer by_a_stranger.apk
says 'handed on'
allow_installing by_a_stranger.apk
tap 'update|install'
until_true 60 shows 'app not installed.*|.*conflicts with an existing package.*' || fail 'the system does not refuse it'
is_installed 1 || fail 'the app is that of a stranger now'
shell 'input keyevent BACK'

echo '3. the update'
offer version2.apk
says 'handed on'
tap 'update|install'
until_true 120 is_installed 2 || fail 'the update is not there'
tap 'open'
says 'newest null'
[ -z "$(shell "run-as $package ls cache/updates")" ] || fail 'the package is still there'

# Every download has gone on from where it broke off.
[ "$(grep -c '\.apk bytes=' "$work/requests.log")" = 3 ] || { cat "$work/requests.log" >&2; exit 1; }
echo 'the app has brought its own update'
