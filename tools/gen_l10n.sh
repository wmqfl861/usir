#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Generates the app's text classes, one per feature directory. Every
# app/lib/features/<name>/l10n/ holds <name>_zh.arb, the template with a
# description for every text, and <name>_en.arb; this writes
# <Name>Localizations (<name>_localizations*.dart) next to them. Flutter's
# generator handles one directory at a time, which is why every feature has
# its own class and its own files.
#
# Commit the result together with the ARB files. tools/ci/app_checks.py l10n
# checks that both languages have the same texts.
#
#   tools/gen_l10n.sh           generate
#   tools/gen_l10n.sh --check   exit 1 if a committed text class differs from
#                               what would be generated; changes nothing
#
# Needs Flutter (version in app/.flutter-version).

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SPDX="// SPDX-License-Identifier: AGPL-3.0-only"
check=0
case "${1:-}" in
  --check) check=1 ;;
  "") ;;
  *)
    echo "usage: tools/gen_l10n.sh [--check]" >&2
    exit 2
    ;;
esac

cd "$ROOT/app"
if [ "$check" = 1 ]; then
  # Generate over the committed files, compare, and put them back.
  saved="$(mktemp -d)"
  cp -Rp lib/features "$saved/features"
  restore() {
    rm -rf "$ROOT/app/lib/features"
    cp -Rp "$saved/features" "$ROOT/app/lib/features"
    rm -rf "$saved"
  }
  trap restore EXIT
fi
count=0
for dir in lib/features/*/l10n; do
  name="$(basename "$(dirname "$dir")")"
  # messages -> MessagesLocalizations, my_feature -> MyFeatureLocalizations
  class="$(sed -E 's/(^|_)([a-z])/\U\2/g' <<<"$name")Localizations"
  untranslated="$(mktemp)"
  flutter gen-l10n \
    --arb-dir "$dir" \
    --output-dir "$dir" \
    --template-arb-file "${name}_zh.arb" \
    --output-localization-file "${name}_localizations.dart" \
    --output-class "$class" \
    --no-nullable-getter \
    --required-resource-attributes \
    --header "$SPDX" \
    --untranslated-messages-file "$untranslated" \
    --format
  if [ -s "$untranslated" ] && [ "$(tr -d ' \n{}' <"$untranslated")" != "" ]; then
    echo "error: texts missing a translation in $dir:" >&2
    cat "$untranslated" >&2
    rm -f "$untranslated"
    exit 1
  fi
  rm -f "$untranslated"
  count=$((count + 1))
done

if [ "$check" = 1 ]; then
  if diff -r -q "$saved/features" lib/features >/dev/null; then
    echo "text classes are up to date"
    exit 0
  fi
  echo "error: the text classes differ from the ARB files:" >&2
  diff -r -q "$saved/features" lib/features 2>&1 | sed "s|$saved/features|lib/features|g; s|^|  |" >&2 || true
  echo "  run tools/gen_l10n.sh and commit the result" >&2
  exit 1
fi
echo "generated: $count text classes"
