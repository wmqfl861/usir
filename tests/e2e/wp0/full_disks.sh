#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# A phone runs out of space while its user goes on. The app says so, nothing that it has
# is lost, and what came meanwhile is there once there is space again.
#
#   tests/e2e/wp0/full_disks.sh [--seed 7] [--worlds 1] [--walks 1]
#
# Ada, Ben and Cleo of tests/e2e/wp8/three_phones do things at random on the two real
# servers, each with what the app keeps on a small disk of its own. Again and again a file
# takes all of that disk, or all but some bytes, and goes away later: while they write and
# get messages, load files, or open the app, which then does not open and says why. Apps are
# killed meanwhile, too. In the end all have space, and everybody has to show the same, like
# after every other walk.
#
# Needs what three_phones.sh needs, on Linux, and who may use sudo without a password: it
# makes file systems in files and mounts them.

set -euo pipefail

root="$(cd "$(dirname "$0")/../../.." && pwd)"
# shellcheck source=tests/e2e/wp8/servers.sh
. "$root/tests/e2e/wp8/servers.sh"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
dart compile exe --packages="$root/app/.dart_tool/package_config.json" \
  -o "$work/phone" "$root/app/test/three_phones/phone.dart"
python3 "$root/tests/e2e/wp0/full_disks.py" \
  --phone "$work/phone" --library "$USIR_FFI_LIBRARY" "$@"
