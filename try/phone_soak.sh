#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# An experiment, not to be merged (try/phone_soak.py).
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
# shellcheck source=tests/e2e/wp8/servers.sh
. "$root/tests/e2e/wp8/servers.sh"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
dart compile exe --packages="$root/app/.dart_tool/package_config.json" \
  -o "$work/phone" "$root/app/test/three_phones/phone.dart"
# Few arenas: otherwise glibc keeps memory for each of the threads.
MALLOC_ARENA_MAX=2 python3 -u "$root/try/phone_soak.py" --phone "$work/phone" --library "$USIR_FFI_LIBRARY" "$@"
