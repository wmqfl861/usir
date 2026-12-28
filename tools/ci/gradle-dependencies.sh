#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Which libraries Gradle puts into the Android packages, as the tree that it prints:
# DIRECTORY/store.txt for the app of the stores, DIRECTORY/website.txt for the one from
# the website, which has no closed parts. tools/ci/app_licenses.py and
# tools/ci/advisories.py read them.
#
#   tools/ci/gradle-dependencies.sh DIRECTORY    after `flutter pub get` in app/
set -euo pipefail

out=$(cd "$1" && pwd)
cd "$(dirname "$0")/../../app"
flutter build apk --config-only --release --target-platform android-arm64,android-x64
tree() {
  (cd android && ./gradlew -q :app:dependencies --configuration releaseRuntimeClasspath \
    -Ptarget-platform=android-arm64,android-x64 "$@")
}
tree >"$out/store.txt"
tree -Pdart-defines="$(printf USIR_WEBSITE=true | base64)" >"$out/website.txt"
