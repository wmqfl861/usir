#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# The members of a community on another server go on writing to each other
# while the server of its owner does not answer (R05-13):
#
#   tests/e2e/wp6/owner_server_away.sh
#
# Runs one test of core/usir-community/tests/devserver.rs that the others leave
# out: hs1 of the development environment answers nobody for up to a minute, so
# nothing else can use the environment meanwhile. Afterwards hs1 goes on,
# whatever came of the test.
#
# Needs the environment (tools/dev/env.sh up) and Rust.

set -euo pipefail

root="$(cd "$(dirname "$0")/../../.." && pwd)"
name=members_go_on_without_the_server_of_the_community
log="$(mktemp)"

finish() {
  docker compose -f "$root/server/deploy/dev/compose.yaml" unpause hs1 >/dev/null 2>&1 || true
  rm -f "$log"
}
trap finish EXIT

cd "$root/core"
# With the tests of the other crates, as cargo_test.py builds them: for this
# crate alone cargo would build the Matrix SDK once more.
cargo test --workspace --locked --features usir-matrix/devserver --test devserver \
  -- --ignored --exact "$name" | tee "$log"
# With another name, no test runs, and nothing fails.
grep -q "^test $name \.\.\. ok$" "$log"
