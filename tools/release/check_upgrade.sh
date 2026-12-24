#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Signed releases on a server that runs: which ones `usir-admin upgrade` takes and which
# it refuses (docs/adr/0022-signed-server-releases.md). As root, on the machine of a
# server that install.sh has set up from the first of three trial releases:
#
#   trial_release.py DIR/installed --keys keys.json --release 7
#   trial_release.py DIR/newer     --keys keys.json --release 8
#   trial_release.py DIR/stranger  --keys other.json --release 9
#   bash DIR/installed/install.sh --from DIR/installed --home HOME ...
#   bash tools/release/check_upgrade.sh HOME DIR
#
# 1. The server keeps the manifest that it was installed by.
# 2. It takes neither a package that is not the signed one, nor a release that somebody
#    else has signed. Nothing changes: the manifest, the settings and the containers stay.
# 3. It upgrades to the newer release, after a backup, and passes its self-check there.
# 4. It does not go back to the release from before.
#
# Exit status 0 when all of it held. The server is left on the newer release, whose keys
# are made up: only for test servers.

set -euo pipefail

home=${1:?usage: check_upgrade.sh HOME DIR}
releases=${2:?usage: check_upgrade.sh HOME DIR}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

pass() { echo "ok: $*"; }
fail() {
  echo "error: $*" >&2
  exit 1
}

number() { sed -n 's/.*"release":\([0-9]*\)[,}].*/\1/p' "$1/signed-release.json"; }

compose() { docker compose --project-directory "$home" -f "$home/compose.yaml" "$@"; }

# What must not change when a release is refused.
state() {
  sha256sum "$home/signed-release.json" "$home/.env" "$home/bin/upgrade"
  compose ps --quiet | sort
}

# The number of the release that runs: what the module says of itself.
running() {
  compose exec -T synapse python -c \
    'from usir_synapse.auth.updates import installed_release; print(installed_release().release)'
}

# refused WHY TEXT DIR: `usir-admin upgrade --from DIR` fails, says TEXT and changes nothing.
refused() {
  local why=$1 text=$2 from=$3 before
  before=$(state)
  if "$home/bin/usir-admin" upgrade --from "$from" >"$work/log" 2>&1; then
    cat "$work/log"
    fail "it installed $why"
  fi
  if ! grep -qF "$text" "$work/log" || [ "$(state)" != "$before" ]; then
    cat "$work/log"
    fail "it did not stop at once at $why"
  fi
  pass "refused: $why"
}

cmp "$releases/installed/signed-release.json" "$home/signed-release.json" ||
  fail "$home does not have the manifest of the release it was installed from"
[ "$(running)" = "$(number "$releases/installed")" ] || fail "another release runs than the one installed"
pass "release $(running) runs, installed from a signed release"

# Both would unpack to the very files of the signed package.
cp -r "$releases/newer" "$work/changed"
package=$work/changed/usir-server-$(number "$releases/newer").tar.gz
printf x | dd of="$package" bs=1 seek=4 conv=notrunc status=none # the time in gzip's header
refused "a package that is not the signed one" "代码包的 SHA-256 和清单不符" "$work/changed"
gzip </dev/null >>"$package"
refused "a package of another size than the signed one" "代码包的大小和清单不符" "$work/changed"
refused "a release signed with other keys" "签名核对不通过" "$releases/stranger"

"$home/bin/usir-admin" upgrade --from "$releases/newer"
cmp "$releases/newer/signed-release.json" "$home/signed-release.json" ||
  fail "$home does not have the manifest of the newer release"
[ "$(running)" = "$(number "$releases/newer")" ] || fail "release $(running) runs, not the newer one"
[ -n "$(ls -A "$home/backups/before-upgrade")" ] || fail "it made no backup before the upgrade"
pass "upgraded to release $(running)"

refused "the release from before" "不会退回更旧的" "$releases/installed"
