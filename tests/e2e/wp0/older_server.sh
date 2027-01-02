#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Who runs a server of their own upgrades it when they find the time. Until then the newest
# app and the newest server have to get on with it, and nobody loses anything on that day.
#
#   tests/e2e/wp0/older_server.sh <commit of the older version> hs1|hs2 [--seed 7] [--worlds 1]
#
# Empties the development environment and starts it again: the server that is named runs the
# modules and the settings of the older commit, the other one what is checked out here. Then
# Ada, Ben and Cleo of tests/e2e/wp8/three_phones do things at random with the core library of
# this checkout, Ada and Cleo with accounts on hs1, which has their communities, and Ben on
# hs2. In the middle of the second walk the older server is upgraded: it goes away for some
# seconds and brings its database up to date, while they go on writing. In the end of every
# walk everybody has to show the same.
#
# Needs what three_phones.sh needs, and the older commit in the clone. Afterwards the
# environment is down and empty; when something went wrong, the logs of both servers are in
# the output.

set -euo pipefail

root="$(cd "$(dirname "$0")/../../.." && pwd)"
older="${1:?the commit of the older version}"
behind="${2:?the server that runs it, hs1 or hs2}"
shift 2

work="$(mktemp -d)"
git -C "$root" worktree add --quiet --detach "$work/tree" "$older"

compose() { docker compose -f "$root/server/deploy/dev/compose.yaml" "$@"; }

finish() {
  status=$?
  [ "$status" = 0 ] || compose logs --no-color hs1 hs2 || true
  "$root/tools/dev/env.sh" reset || true
  git -C "$root" worktree remove --force "$work/tree" || true
  rm -rf "$work"
  exit "$status"
}
trap finish EXIT

# An older version cannot read the database of a newer one.
"$root/tools/dev/env.sh" reset
env "USIR_DEV_${behind^^}_FROM=$work/tree" "$root/tools/dev/env.sh" up
compose exec -T "$behind" cat /modules/usir_synapse/release.json |
  cmp - "$work/tree/server/synapse-modules/usir_synapse/release.json"

# shellcheck source=tests/e2e/wp8/servers.sh
. "$root/tests/e2e/wp8/servers.sh"
dart compile exe --packages="$root/app/.dart_tool/package_config.json" \
  -o "$work/phone" "$root/app/test/three_phones/phone.dart"
python3 "$root/tests/e2e/wp0/older_server.py" --behind "$behind" \
  --phone "$work/phone" --library "$USIR_FFI_LIBRARY" "$@"
