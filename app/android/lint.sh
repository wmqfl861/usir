#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Android's own checker (https://developer.android.com/studio/write/lint) on
# the Kotlin code and the manifests, for the app of the stores and for the one
# from the website. app/build.gradle.kts says what counts.
#
#   app/android/lint.sh    after `flutter pub get` in app/
#
# Needs Java 21: the checker calls what Java 17 does not have.

set -euo pipefail
cd "$(dirname "$0")/.."
# GitHub's machines have several, and build the app with 17.
if [ -n "${JAVA_HOME_21_X64:-}" ]; then export JAVA_HOME="$JAVA_HOME_21_X64"; fi
flutter build apk --config-only --debug --target-platform android-x64
cd android
for defines in '' USIR_WEBSITE=true; do
  echo "== ${defines:-for the stores}"
  ./gradlew --no-daemon :app:lintDebug :usir_rust_builder:lintDebug -Ptarget-platform=android-x64 \
    ${defines:+"-Pdart-defines=$(printf %s "$defines" | base64)"}
done
