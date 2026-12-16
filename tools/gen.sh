#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Regenerates every generated file of the repository, or checks that none is
# stale. Generated files are never edited by hand (CONTRIBUTING.md); CI runs
# the same generators with --check.
#
#   tools/gen.sh           rewrite the generated files
#   tools/gen.sh --check   exit 1 if a generated file differs from its source
#
# Generators, in order (their dependencies: pip install -r tools/requirements.txt
# for the first two, Rust through rustup for the third):
#   tools/gen_constants.py          constants and error codes for Rust, Python,
#                                   Dart and TypeScript, from contracts/
#   tools/testvectors/generate.py   the test vectors in contracts/testvectors/
#   core/usir-dm/protogen           the Rust types of the C5 frames,
#                                   core/usir-dm/src/frame/v1.rs, from
#                                   contracts/proto/usir/p2p/v1/frame.proto (WP5)
#   tools/gen_ffi.sh                the Dart bindings of core/usir-ffi (C1)
#   tools/gen_l10n.sh               the app's text classes, from the ARB files
#
# The last two need Flutter, and the bindings also the pinned code generators
# (see tools/gen_ffi.sh); without them they are skipped with a note. The app
# pipeline checks both, so the contracts pipeline, which runs this script,
# does not install Flutter.
#
# A work package that adds a generator (OpenAPI clients) adds it here as well,
# so that one command regenerates everything.
set -euo pipefail

cd "$(dirname "$0")/.."

check=0
case "${1:-}" in
  --check) check=1 ;;
  "") ;;
  *)
    echo "usage: tools/gen.sh [--check]" >&2
    exit 2
    ;;
esac

failed=()
# generate <name> <command...>: run one generator, with --check when checking.
generate() {
  local name=$1
  shift
  echo "== $name"
  if [ "$check" = 1 ]; then
    "$@" --check || failed+=("$name")
  else
    "$@" || failed+=("$name")
  fi
}

# The Protobuf generator of usir-dm has its own workspace and lock file. It runs
# in its own directory because rustup picks the toolchain by the working
# directory: there it is the one of core/rust-toolchain.toml.
protogen() {
  if ! command -v cargo >/dev/null 2>&1; then
    echo "cargo not found: install Rust with rustup (core/rust-toolchain.toml)" >&2
    return 1
  fi
  (cd core/usir-dm/protogen && cargo run --locked -- "$@")
}

skipped=()
have() { command -v "$1" >/dev/null 2>&1; }

generate tools/gen_constants.py python3 tools/gen_constants.py
generate tools/testvectors/generate.py python3 tools/testvectors/generate.py
generate core/usir-dm/protogen protogen
if have flutter && have flutter_rust_bridge_codegen; then
  generate tools/gen_ffi.sh bash tools/gen_ffi.sh
else
  skipped+=("tools/gen_ffi.sh: needs Flutter and flutter_rust_bridge_codegen")
fi
if have flutter; then
  generate tools/gen_l10n.sh bash tools/gen_l10n.sh
else
  skipped+=("tools/gen_l10n.sh: needs Flutter")
fi

for note in ${skipped[@]+"${skipped[@]}"}; do
  echo "-- skipped $note"
done

if [ ${#failed[@]} -gt 0 ]; then
  echo "failed: ${failed[*]}" >&2
  if [ "$check" = 1 ]; then
    echo "regenerate with tools/gen.sh and commit the result" >&2
  fi
  exit 1
fi
if [ "$check" = 1 ]; then
  echo "generated files are up to date"
else
  echo "generated files rewritten"
fi
