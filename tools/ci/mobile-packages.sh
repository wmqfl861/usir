#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Says whether this run of mobile-build builds the packages as well:
#
#   tools/ci/mobile-packages.sh
#
# writes packages=true or packages=false to $GITHUB_OUTPUT.
#
# The packages take twice as long as everything before them, and what a change
# of the app or of the core library breaks shows up in the tests. So a run
# after a merge builds them only when something that says how the app is packed
# has changed, or a crate of somebody else. That is since the last run on main
# that passed: while one runs, GitHub keeps only the newest of those that wait,
# so looking at the merge alone would miss some.
#
# At night they are always built. By hand it is a choice ($WANTED).

set -euo pipefail

PACKED_BY=(
  .github/workflows/mobile-build.yml
  app/.flutter-version
  app/android
  app/ios
  app/licenses
  app/pubspec.lock
  app/rust_builder
  core/rust-toolchain.toml
  core/usir-platform # Android's packages keep the classes that it asks for by name.
  tools/ci/app_licenses.py
  tools/ci/install-flutter.sh
  tools/ci/mobile-packages.sh
)

# changes <commit>: what has changed since then for the packages, one a line.
changes() {
  git diff --name-only "$1" HEAD -- "${PACKED_BY[@]}" || return
  cmp -s <(crates "$1") <(crates HEAD) || echo "the crates in core/Cargo.lock"
}

# Our own crates have no source. What they take from each other changes several times a day.
crates() {
  git show "$1:core/Cargo.lock" | awk -v RS= '/\nsource = /'
}

# why: prints why the packages are built, and nothing when they are not.
why() {
  case "$GITHUB_EVENT_NAME" in
    push) ;;
    workflow_dispatch)
      [ "${WANTED:-true}" != true ] || echo "asked for"
      return
      ;;
    *)
      echo "$GITHUB_EVENT_NAME"
      return
      ;;
  esac
  local last changed
  # A run by hand may have been for one platform only.
  last=$(gh api "repos/$GITHUB_REPOSITORY/actions/workflows/mobile-build.yml/runs?branch=main&status=success&per_page=30" \
    --jq '[.workflow_runs[] | select(.event != "workflow_dispatch")][0].head_sha // empty') || last=
  if [ -z "$last" ] || ! git fetch --quiet --depth=1 origin "$last"; then
    echo "GitHub does not say which run passed last"
  elif ! changed=$(changes "$last"); then
    echo "nothing to compare with ${last:0:8}"
  elif [ -n "$changed" ]; then
    echo "changed since ${last:0:8}: $(paste -s -d ' ' - <<<"$changed")"
  fi
}

reason=$(why)
if [ -n "$reason" ]; then
  echo "packages=true" >>"$GITHUB_OUTPUT"
  echo "- packages: yes, $reason" | tee -a "$GITHUB_STEP_SUMMARY"
else
  echo "packages=false" >>"$GITHUB_OUTPUT"
  echo "- packages: no, only the tests" | tee -a "$GITHUB_STEP_SUMMARY"
fi
