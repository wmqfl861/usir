#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Generates the Dart bindings of the C1 interface (core/usir-ffi/src/api/)
# with flutter_rust_bridge, both sides at once:
#
#   core/usir-ffi/src/frb_generated.rs
#   app/lib/core_api/generated/
#
# then gives every generated file the license identifier and formats it.
# Commit the result together with the change to src/api/; never edit the
# generated files by hand.
#
# Needs Flutter (version in app/.flutter-version) and the pinned tools:
#   cargo install flutter_rust_bridge_codegen --version 2.13.0 --locked
#   cargo install cargo-expand --version 1.0.130 --locked

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
FRB_VERSION="2.13.0"
EXPAND_VERSION="1.0.130"
SPDX="// SPDX-License-Identifier: AGPL-3.0-only"

require_version() {
  local tool="$1" want="$2" got
  got="$("$tool" --version 2>/dev/null | awk '{print $2}')" || true
  if [ "$got" != "$want" ]; then
    echo "error: need $tool $want, found '${got:-none}'" >&2
    echo "  cargo install $tool --version $want --locked" >&2
    exit 1
  fi
}

require_version flutter_rust_bridge_codegen "$FRB_VERSION"
# The code generator runs `cargo expand` and would install the newest one
# itself if it were missing.
got_expand="$(cargo expand --version 2>/dev/null | awk '{print $2}')" || true
if [ "$got_expand" != "$EXPAND_VERSION" ]; then
  echo "error: need cargo-expand $EXPAND_VERSION, found '${got_expand:-none}'" >&2
  echo "  cargo install cargo-expand --version $EXPAND_VERSION --locked" >&2
  exit 1
fi

cd "$ROOT/app"
flutter pub get >/dev/null
flutter_rust_bridge_codegen generate --config-file flutter_rust_bridge.yaml

generated=("$ROOT/core/usir-ffi/src/frb_generated.rs")
while IFS= read -r -d '' file; do
  generated+=("$file")
done < <(find lib/core_api/generated -name '*.dart' -print0)

for file in "${generated[@]}"; do
  if ! grep -q "SPDX-License-Identifier" <<<"$(head -n 1 "$file")"; then
    { echo "$SPDX"; echo; cat "$file"; } >"$file.tmp"
    mv "$file.tmp" "$file"
  fi
done

dart format lib/core_api/generated >/dev/null
(cd "$ROOT/core" && cargo fmt -p usir-ffi)
echo "generated: ${#generated[@]} files"
