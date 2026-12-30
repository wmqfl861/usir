#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Checks that release packages hold what the core library needs to reach a
# server, to keep its keys and to read the message of a push. Without it they
# still build and start, and then none of these works (docs/adr/0016, 0018 and
# 0023):
#
#   app/android/check_release.sh [--website | --bundle <aab>] <apk>...
#
#   - the permissions that the app needs, and no other: the stores want to know
#     what each is for (docs/stores/forms.md), and a library can bring one along
#   - the Kotlin code that the library finds by name; R8 renames and removes
#     what app/rust_builder/android/consumer-rules.pro does not keep
#   - the functions of the library that the Kotlin code finds by name
#   - for every processor that the package has a library for, all of the app:
#     otherwise it installs on phones where it cannot start
#   - libraries that also load on phones with memory pages of 16 KB, which there
#     are since Android 15: Google Play takes no others
#   - the licences of what the library is made of, for the page of the app that
#     shows them (app/rust_builder/NOTICES)
#
# And that only the app from the website brings its own updates, which no store
# takes (docs/adr/0032), and that only the app of the stores has Google's dialog
# for logging in, which is closed source (docs/adr/0034): each is in the packages
# with or without --website, and in no other.
#
# None of them may hold the stand-ins that only the tests need
# (app/android/app/src/debug).
#
# Google Play makes its own packages, out of a bundle. With --bundle this one has
# to hold the same code as the packages that are looked at here, and to give every
# phone the texts in all languages: the app has a setting for its own.
#
# Needs apkanalyzer from the command-line tools of the Android SDK, and
# readelf.

set -euo pipefail

website=no
bundle=
case "${1:-}" in
  --website)
    website=yes
    shift
    ;;
  --bundle)
    bundle="$2"
    shift 2
    ;;
esac
if [ $# -eq 0 ]; then
  echo "usage: $0 [--website | --bundle <aab>] <apk>..." >&2
  exit 2
fi
apkanalyzer="${ANDROID_HOME:+$ANDROID_HOME/cmdline-tools/latest/bin/}apkanalyzer"

app_id="$(sed -n 's/^APP_ID = //p' "$(dirname "$0")/../ios/Flutter/Constants.xcconfig")"
permissions=(
  android.permission.INTERNET
  android.permission.ACCESS_NETWORK_STATE
  # Codes, pictures and voice messages. The user is asked for the first two.
  android.permission.CAMERA
  android.permission.RECORD_AUDIO
  # To save a picture, for which the user is asked. Android adds the second one.
  "android.permission.WRITE_EXTERNAL_STORAGE up to 28"
  "android.permission.READ_EXTERNAL_STORAGE up to 28"
  # The app's lock.
  android.permission.USE_BIOMETRIC
  # Notifications, for which the user is asked, and Google's push service.
  android.permission.POST_NOTIFICATIONS
  com.google.android.c2dm.permission.RECEIVE
  # The number on the app's icon.
  com.huawei.android.launcher.permission.CHANGE_BADGE
  com.hihonor.android.launcher.permission.CHANGE_BADGE
  com.vivo.notification.permission.BADGE_ICON
  # The app's own connection, only for whoever turns it on.
  android.permission.FOREGROUND_SERVICE
  android.permission.FOREGROUND_SERVICE_SPECIAL_USE
  android.permission.WAKE_LOCK
  android.permission.REQUEST_IGNORE_BATTERY_OPTIMIZATIONS
  # That goes on after a start of the phone, and so does the registration for pushes.
  android.permission.RECEIVE_BOOT_COMPLETED
)
if [ "$website" = no ]; then
  # From Google's component for the login, for Android 8 and older.
  permissions+=(android.permission.USE_FINGERPRINT)
else
  # To have updates installed.
  permissions+=(android.permission.REQUEST_INSTALL_PACKAGES)
fi

# As apkanalyzer prints them: the class, then the member with its types.
members=(
  "org.usir.core.CoreLibrary void setUp(android.content.Context)"
  "org.usir.core.Notices java.lang.String open(byte[])"
  "org.usir.core.Notices java.lang.String ask(java.lang.String,java.lang.String,java.lang.String,int)"
  "org.usir.core.Connection int open()"
  "org.usir.core.Connection java.lang.String stay(int,java.lang.String,java.lang.String,org.usir.core.Connection\$Phone)"
  "org.usir.core.Connection void network(int,boolean)"
  "org.usir.core.Connection void alarm(int)"
  "org.usir.core.Connection void close(int)"
  "org.usir.app.push.ConnectionService void stayAwake()"
  "org.usir.app.push.ConnectionService void maySleep(long)"
  "org.usir.app.push.ConnectionService void arrived(java.lang.String,java.lang.String)"
  "org.usir.app.push.ConnectionService void remember(java.lang.String)"
  "org.usir.core.SecretFiles byte[] get(android.content.Context,java.lang.String)"
  "org.usir.core.SecretFiles void put(android.content.Context,java.lang.String,byte[],boolean)"
  "org.usir.core.SecretFiles void delete(android.content.Context,java.lang.String)"
  "org.rustls.platformverifier.CertificateVerifier org.rustls.platformverifier.VerificationResult verifyCertificateChain(android.content.Context,java.lang.String,java.lang.String,java.lang.String[],byte[],long,byte[][])"
  "org.rustls.platformverifier.VerificationResult int code"
  "org.rustls.platformverifier.VerificationResult java.lang.String message"
)
functions=(
  Java_org_usir_core_CoreLibrary_setUp
  Java_org_usir_core_Notices_register
  Java_org_usir_core_Notices_open
  Java_org_usir_core_Notices_ask
  Java_org_usir_core_Connection_open
  Java_org_usir_core_Connection_stay
  Java_org_usir_core_Connection_network
  Java_org_usir_core_Connection_alarm
  Java_org_usir_core_Connection_close
)

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
failed=0
missing() {
  echo "error: $1 has no $2" >&2
  failed=1
}

not_here() {
  echo "error: $1 has $2, which is not for this app" >&2
  failed=1
}

# only_when_website <yes|no> <package> <what> <file> <text>: this file has this text, if that is
# whether the package is the website's, and does not have it otherwise.
only_when_website() {
  local found=no
  if grep -qaF -- "$5" "$4"; then found=yes; fi
  if [ "$website" = "$1" ]; then
    [ "$found" = yes ] || missing "$2" "${3#the }"
  else
    [ "$found" = no ] || not_here "$2" "$3"
  fi
}

for apk in "$@"; do
  name="$(basename "$apk")"
  id="$("$apkanalyzer" manifest application-id "$apk")"
  case "$id" in
    # The measuring app is another app on the phone.
    "$app_id" | "$app_id.measure") ;;
    *) missing "$name" "the ID of the app but $id" ;;
  esac
  # One for older versions of Android alone is printed as "name' maxSdkVersion='28".
  "$apkanalyzer" manifest permissions "$apk" | sed "s/' maxSdkVersion='/ up to /" | LC_ALL=C sort >"$work/permissions"
  # The last one is the app's own, with which androidx.core keeps others from talking to it.
  if ! printf '%s\n' "${permissions[@]}" "$id.DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION" | LC_ALL=C sort |
    diff - "$work/permissions" >"$work/differences"; then
    echo "error: $name does not have the permissions that this script lists (<), or has more (>):" >&2
    grep '^[<>]' "$work/differences" >&2
    failed=1
  fi

  # The kind, the counts and the size come first, the name after the last tab.
  "$apkanalyzer" dex packages --defined-only "$apk" | sed 's/.*\t//' >"$work/dex"
  for member in "${members[@]}"; do
    grep -qxF -- "$member" "$work/dex" || missing "$name" "$member"
  done
  # The library finds the half of it that talks to Google's services by name.
  only_when_website no "$name" "the dialog of Google for logging in" \
    "$work/dex" 'androidx.credentials.playservices.CredentialProviderPlayServicesImpl <init>(android.content.Context)'
  if [ "$website" = yes ] && grep -q '^com\.google\.android\.' "$work/dex"; then
    not_here "$name" 'closed code of Google'
  fi
  if grep -q StandIn "$work/dex"; then not_here "$name" 'a stand-in for the tests'; fi

  unzip -Z1 "$apk" 'assets/flutter_assets/*' >"$work/assets"
  only_when_website no "$name" "the notices of Google's libraries" \
    "$work/assets" assets/flutter_assets/notices_of_google.json

  # A phone takes the package if it has any library for its processor.
  unzip -Z1 "$apk" 'lib/*' >"$work/libraries"
  for processor in $(cut -d / -f 2 "$work/libraries" | sort -u); do
    for part in libapp.so libflutter.so libusir_ffi.so; do
      grep -qxF "lib/$processor/$part" "$work/libraries" || missing "$name" "$part for $processor"
    done
  done

  rm -rf "${work:?}/lib"
  unzip -q "$apk" 'lib/*' -d "$work"
  for library in "$work"/lib/*/*.so; do
    # How far apart its parts begin at least.
    distances="$(readelf --program-headers --wide "$library" | awk '$1 == "LOAD" { print $NF }' | sort -u)"
    for distance in ${distances:-0}; do
      [ $((distance)) -ge 16384 ] || missing "$name" "${library#"$work/"} for memory pages of 16 KB, only of $((distance))"
    done
  done
  for library in "$work"/lib/*/libusir_ffi.so; do
    readelf --dyn-syms --wide "$library" >"$work/symbols"
    for function in "${functions[@]}"; do
      awk -v name="$function" '$8 == name && $7 != "UND" { found = 1 } END { exit !found }' "$work/symbols" ||
        missing "$name" "function $function in ${library#"$work/"}"
    done
    only_when_website yes "$name" 'the code that looks for updates' "$library" /android/release.json
    if grep -q StandIn "$work/symbols"; then not_here "$name" 'a stand-in for the tests'; fi
  done

  unzip -p "$apk" assets/flutter_assets/NOTICES.Z | gunzip >"$work/notices" || true
  grep -qx SQLCipher "$work/notices" || missing "$name" 'the licences of the core library'
  [ "$failed" -ne 0 ] || echo "$name: ok, $(du -h "$apk" | cut -f 1)"
done

# code <directory of the dex files> <directory of all the rest>, from a list of unzip: the checksum,
# the size and the name of every file with code of the app, and of what its pages load.
code() {
  sed "s, $1, ,; s, $2, ," | awk '$8 ~ /^(classes[0-9]*\.dex|lib\/.*|assets\/flutter_assets\/.*)$/ { print $7, $1, $8 }' | sort -u
}
if [ -n "$bundle" ]; then
  name="$(basename "$bundle")"
  # split_dimension { value: LANGUAGE negate: true }, of bundletool's config.proto
  unzip -p "$bundle" BundleConfig.pb | od -An -v -tx1 | tr -d ' \n' >"$work/config"
  grep -q 0a0408031001 "$work/config" || missing "$name" 'texts in all languages for every phone'
  for apk in "$@"; do unzip -v "$apk"; done | code '' '' >"$work/packages"
  unzip -v "$bundle" | code base/dex/ base/ >"$work/bundle"
  if diff "$work/packages" "$work/bundle" >"$work/differences"; then
    echo "$name: ok, the same code"
  else
    echo "error: $name has other code than the packages (>), or less (<):" >&2
    head -n 20 "$work/differences" >&2
    failed=1
  fi
fi
exit "$failed"
