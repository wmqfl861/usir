#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Shrinks core/target before it is saved to the CI cache: keeps the compiled
# third-party crates, which take most of the build time, and drops our own
# crates, test binaries and incremental data, which change with every commit.
#
#   tools/ci/prune-cargo-target.sh [target-dir]
set -euo pipefail

dir=${1:-core/target}
[ -d "$dir" ] || exit 0
find "$dir" -type d -name incremental -prune -exec rm -rf {} +
find "$dir" \( -name 'usir_*' -o -name 'libusir_*' -o -name 'usir-*' -o -name 'usir' \) -prune -exec rm -rf {} +
du -sh "$dir"
