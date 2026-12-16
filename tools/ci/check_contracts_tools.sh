#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Off-the-shelf tools read contracts/ the way code generators and mock servers will:
# Redocly CLI bundles and lints every OpenAPI file of contracts/http/, and
# json-schema-ref-parser dereferences every JSON Schema. tools/ci/contracts.py checks
# the repository's own rules; this script proves that other tools agree.
#
#   tools/ci/check_contracts_tools.sh     # Node.js 22.19 or later, npm
#
# The tool versions are pinned with their hashes in tools/ci/node/package-lock.json;
# npm runs no install scripts. Rules and justified exceptions: tools/ci/node/redocly.yaml
# and tools/ci/node/.redocly.lint-ignore.yaml.

set -euo pipefail

cd "$(dirname "$0")/../.."
node_dir=tools/ci/node
export REDOCLY_TELEMETRY=off REDOCLY_SUPPRESS_UPDATE_NOTICE=true

npm ci --prefix "$node_dir" --ignore-scripts --no-audit --no-fund --loglevel=error
redocly="$node_dir/node_modules/.bin/redocly"
out="$(mktemp -d)"
trap 'rm -rf "$out"' EXIT

shopt -s nullglob
specs=(contracts/http/*.yaml)
if [ "${#specs[@]}" -eq 0 ]; then
  echo "no OpenAPI files in contracts/http/" >&2
  exit 1
fi
for spec in "${specs[@]}"; do
  "$redocly" bundle "$spec" --output "$out/$(basename "$spec")" >/dev/null
done
echo "redocly bundle: ${#specs[@]} OpenAPI files"
"$redocly" lint --config "$node_dir/redocly.yaml" --format=summary "${specs[@]}"
node "$node_dir/deref_schemas.mjs" contracts
