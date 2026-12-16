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
# Generators, in order (their dependencies: pip install -r tools/requirements.txt):
#   tools/gen_constants.py          constants and error codes for Rust, Python,
#                                   Dart and TypeScript, from contracts/
#   tools/testvectors/generate.py   the test vectors in contracts/testvectors/
#
# A work package that adds a generator (the Dart bindings of usir-ffi, OpenAPI
# clients, the Protobuf types of the direct protocol) adds it here as well, so
# that one command regenerates everything.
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
generate() {
  echo "== $*"
  if [ "$check" = 1 ]; then
    "$@" --check || failed+=("$2")
  else
    "$@" || failed+=("$2")
  fi
}

generate python3 tools/gen_constants.py
generate python3 tools/testvectors/generate.py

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
