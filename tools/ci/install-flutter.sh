#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Installs the Flutter SDK of app/.flutter-version into $FLUTTER_HOME
# (default ~/flutter) from Google's release bucket, checking the archive
# against the SHA-256 pinned below, and puts it on the PATH of later CI
# steps. There it replaces another version, anywhere else it leaves it alone.
# A Flutter upgrade changes app/.flutter-version and the checksums here
# together (from releases_<os>.json in the same bucket).
#
#   tools/ci/install-flutter.sh

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
VERSION="$(tr -d '[:space:]' <"$ROOT/app/.flutter-version")"
FLUTTER_HOME="${FLUTTER_HOME:-$HOME/flutter}"
BASE="https://storage.googleapis.com/flutter_infra_release/releases"

case "$VERSION/$(uname -s)/$(uname -m)" in
  3.50.3/Linux/x86_64)
    ARCHIVE="stable/linux/flutter_linux_3.50.3-stable.tar.xz"
    SHA256="2e33e549e2dc61593bad95296ca55da2bae072c2d84e9c010d80a982037364ce"
    ;;
  3.50.3/Darwin/arm64)
    ARCHIVE="stable/macos/flutter_macos_arm64_3.50.3-stable.zip"
    SHA256="2a6c9fef5472d4edf8ca56ac32ba9b09220146c10e07ca219cd4b7d65cb981ae"
    ;;
  *)
    echo "error: no pinned Flutter archive for $VERSION on $(uname -s) $(uname -m)" >&2
    exit 1
    ;;
esac

installed=""
if [ -x "$FLUTTER_HOME/bin/flutter" ]; then
  installed="$("$FLUTTER_HOME/bin/flutter" --version --machine 2>/dev/null || true)"
fi
if grep -q "\"frameworkVersion\": \"$VERSION\"" <<<"$installed"; then
  echo "Flutter $VERSION already in $FLUTTER_HOME"
elif [ "${GITHUB_ACTIONS:-}" != "true" ] && [ -n "$(ls -A "$FLUTTER_HOME" 2>/dev/null)" ]; then
  # docs/building.md sends people here, and it may be the Flutter of their other apps.
  echo "error: $FLUTTER_HOME is not Flutter $VERSION. Remove it, or choose another directory," >&2
  echo "whose bin/ then belongs on your PATH: export FLUTTER_HOME=\"\$HOME/flutter-$VERSION\"" >&2
  exit 1
else
  tmp="$(mktemp -d)"
  file="$tmp/$(basename "$ARCHIVE")"
  # --retry alone gives up at once when it cannot connect.
  curl --fail --silent --show-error --location --retry 5 --retry-all-errors \
    --output "$file" "$BASE/$ARCHIVE"
  # GNU sha256sum on Linux, the Perl shasum on macOS: macOS 15 also has a
  # BSD sha256sum without the GNU options.
  case "$(uname -s)" in
    Darwin) actual="$(shasum -a 256 "$file")" ;;
    *) actual="$(sha256sum "$file")" ;;
  esac
  actual="${actual%% *}"
  if [ "$actual" != "$SHA256" ]; then
    echo "error: $(basename "$file") has SHA-256 $actual, expected $SHA256" >&2
    exit 1
  fi
  rm -rf "$FLUTTER_HOME"
  mkdir -p "$(dirname "$FLUTTER_HOME")"
  case "$file" in
    *.tar.xz) tar -xJf "$file" -C "$tmp" ;;
    *.zip) unzip -q "$file" -d "$tmp" ;;
  esac
  mv "$tmp/flutter" "$FLUTTER_HOME"
  rm -rf "$tmp"
fi

# The archive is a git checkout; CI runs as another user than the one that
# packed it.
git config --global --add safe.directory "$FLUTTER_HOME"
"$FLUTTER_HOME/bin/flutter" --disable-analytics >/dev/null
"$FLUTTER_HOME/bin/flutter" --version
if [ -n "${GITHUB_PATH:-}" ]; then
  echo "$FLUTTER_HOME/bin" >>"$GITHUB_PATH"
fi
