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
# For Rust enums with data the code generator also runs build_runner, which
# writes the freezed classes (*.freezed.dart). Commit the result together
# with the change to src/api/; never edit the generated files by hand. The
# rules for writing src/api/ are in its mod.rs.
#
#   tools/gen_ffi.sh           generate
#   tools/gen_ffi.sh --check   exit 1 if the committed files differ from what
#                              would be generated; changes nothing
#
# Needs Flutter (version in app/.flutter-version) and the pinned tools:
#   cargo install flutter_rust_bridge_codegen --version 2.13.0 --locked
#   cargo install cargo-expand --version 1.0.130 --locked

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
check=0
case "${1:-}" in
  --check) check=1 ;;
  "") ;;
  *)
    echo "usage: tools/gen_ffi.sh [--check]" >&2
    exit 2
    ;;
esac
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

# The generated files: the Rust glue and the whole Dart directory.
RUST_OUT="core/usir-ffi/src/frb_generated.rs"
DART_OUT="app/lib/core_api/generated"
if [ "$check" = 1 ]; then
  # Generate over the committed files, compare, and put them back.
  saved="$(mktemp -d)"
  cp -p "$ROOT/$RUST_OUT" "$saved/frb_generated.rs"
  cp -Rp "$ROOT/$DART_OUT" "$saved/generated"
  restore() {
    cp -p "$saved/frb_generated.rs" "$ROOT/$RUST_OUT"
    rm -rf "${ROOT:?}/$DART_OUT"
    cp -Rp "$saved/generated" "$ROOT/$DART_OUT"
    rm -rf "$saved"
  }
  trap restore EXIT
fi

cd "$ROOT/app"
flutter pub get >/dev/null
flutter_rust_bridge_codegen generate --config-file flutter_rust_bridge.yaml

generated=("$ROOT/core/usir-ffi/src/frb_generated.rs")
while IFS= read -r -d '' file; do
  generated+=("$file")
done < <(find lib/core_api/generated -name '*.dart' -print0)

for file in "${generated[@]}"; do
  # Without the comment that lists what `derive` made of the types: it is another
  # with each version of rustc, and with each branch that adds a type.
  sed -E '/^\/\/ These functions? are ignored because they are on traits /d' "$file" >"$file.tmp"
  mv "$file.tmp" "$file"
  if ! grep -q "SPDX-License-Identifier" <<<"$(head -n 1 "$file")"; then
    { echo "$SPDX"; echo; cat "$file"; } >"$file.tmp"
    mv "$file.tmp" "$file"
  fi
done

dart format lib/core_api/generated >/dev/null
(cd "$ROOT/core" && cargo fmt -p usir-ffi)

if [ "$check" = 1 ]; then
  if cmp -s "$saved/frb_generated.rs" "$ROOT/$RUST_OUT" &&
    diff -r -q "$saved/generated" "$ROOT/$DART_OUT" >/dev/null; then
    echo "bindings are up to date"
    exit 0
  fi
  echo "error: the bindings differ from core/usir-ffi/src/api/:" >&2
  cmp -s "$saved/frb_generated.rs" "$ROOT/$RUST_OUT" || echo "  $RUST_OUT" >&2
  diff -r -q "$saved/generated" "$ROOT/$DART_OUT" 2>&1 | sed "s|$saved/generated|$DART_OUT|g; s|$ROOT/||g; s|^|  |" >&2 || true
  echo "  run tools/gen_ffi.sh and commit the result" >&2
  exit 1
fi
echo "generated: ${#generated[@]} files"
