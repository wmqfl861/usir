#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Somebody updates the app: all that the phone kept is still there, and old and new
# versions get on with each other.
#
#   tests/e2e/wp0/older_app.sh <commit of the older version> [--seed 7] [--worlds 1]
#
# Ada, Ben and Cleo of tests/e2e/wp8/three_phones begin with the core library of the older
# commit, on the two real servers, and do things at random. Then one or two of them update:
# the app is killed while there is no network and texts, files, drafts and messages taken
# back wait, and opens with the core library of this checkout. It has to show exactly what
# it showed before, unread counts and drafts too, and what waited has to arrive, once and
# whole. They go on at random with two versions, the others update, and they go on again;
# in the end of every walk everybody has to show the same.
#
# Needs the environment (tools/dev/env.sh up), Flutter after `flutter pub get` in app/,
# Python 3.12, the core library of this checkout (as three_phones.sh) and the older commit
# in the clone. It builds the older library itself, about two minutes.

set -euo pipefail

root="$(cd "$(dirname "$0")/../../.." && pwd)"
older="${1:?the commit of the older version}"
shift
# shellcheck source=tests/e2e/wp8/servers.sh
. "$root/tests/e2e/wp8/servers.sh"

work="$(mktemp -d)"
tree="$work/tree"
trap 'git -C "$root" worktree remove --force "$tree" || true; rm -rf "$work"' EXIT
git -C "$root" worktree add --quiet --detach "$tree" "$older"

# Most of the crates are the same, so it begins with a copy of what is built here. Never in
# the same directory: Cargo goes by the time of the files and takes our crates of the one
# checkout for those of the other.
target="${CARGO_TARGET_DIR:-$root/core/target}"
[ ! -d "$target" ] || cp -a --reflink=auto "$target" "$work/target"
(cd "$tree/core" && CARGO_TARGET_DIR="$work/target" \
  cargo build --profile test --workspace --locked --features usir-matrix/devserver --lib)
mv "$work/target/debug/libusir_ffi.so" "$work/older.so"
rm -rf "$work/target"
(cd "$tree/app" && flutter pub get >/dev/null)

# The phone of this checkout with the older library, as what drives it is from here. When
# the library has changed too much for that, the older phone: it has to know what is asked.
phone=app/test/three_phones/phone.dart
packages=app/.dart_tool/package_config.json
dart compile exe --packages="$root/$packages" -o "$work/newer" "$root/$phone"
dart compile exe --packages="$tree/$packages" -o "$work/older" "$root/$phone" ||
  dart compile exe --packages="$tree/$packages" -o "$work/older" "$tree/$phone"
python3 "$root/tests/e2e/wp0/older_app.py" \
  --older-phone "$work/older" --older-library "$work/older.so" \
  --phone "$work/newer" --library "$USIR_FFI_LIBRARY" "$@"
