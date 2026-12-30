#!/usr/bin/env bash
# How many mutants each crate has, and how long a few of them take.
set -uo pipefail
cd core
for crate in usir-security usir-store usir-types usir-dm usir-community usir-update usir-p2p usir-media usir-core usir-matrix usir-notify; do
  echo "== $crate: $(cargo mutants --list -p $crate 2>/dev/null | wc -l) mutants"
done
one() {
  echo "== $1 $2 $3"
  local began=$SECONDS
  env $4 cargo mutants -p "$1" --shard "$2" --no-shuffle --in-place --colors never --timeout 300 -o "/tmp/$1-$3" 2>&1 | tail -15
  echo "== $1 $3 took $((SECONDS - began)) s"
}
one usir-security 7/400 plain CARGO_INCREMENTAL=0
one usir-security 7/400 incremental CARGO_INCREMENTAL=1
one usir-security 7/400 unoptimized "CARGO_INCREMENTAL=1 CARGO_PROFILE_TEST_OPT_LEVEL=0"
one usir-dm 7/500 unoptimized "CARGO_INCREMENTAL=1 CARGO_PROFILE_TEST_OPT_LEVEL=0"
