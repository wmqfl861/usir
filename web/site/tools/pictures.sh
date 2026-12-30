#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Draws the pages of the app that the home page shows, as the app has them now, into
# src/pictures/<language>/. The people, communities and messages in them are made up, those of
# the pictures for the stores (app/integration_test/stores/content.dart). Run it when the pages
# look different, and before the website goes online (docs/launch.md); no test asks for it.
#
#   web/site/tools/pictures.sh
#
# Needs Flutter (docs/building.md) and cwebp, which is in the package webp of Debian and Ubuntu.
set -euo pipefail

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)
command -v cwebp > /dev/null || {
  echo "cwebp is not installed: it is in the package webp" >&2
  exit 1
}
drawn=$(mktemp -d)
trap 'rm -rf "${drawn:?}"' EXIT

for language in zh en; do
  (cd "$root/app" && PICTURES_LANGUAGE=$language PICTURES_DIRECTORY=$drawn/$language \
    flutter test test/stores/website.dart)
  mkdir -p "$root/web/site/src/pictures/$language"
  for picture in "$drawn/$language"/*.png; do
    name=$(basename "$picture" .png)
    cwebp -quiet -m 6 -q 80 "$picture" -o "$root/web/site/src/pictures/$language/$name.webp"
  done
done
ls -l "$root"/web/site/src/pictures/*/
