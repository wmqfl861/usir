#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Says whether this run of mobile-build builds the packages as well:
#
#   tools/ci/mobile-packages.sh <cache-hit of the step that restored core/target>
#
# writes packages=true or packages=false to $GITHUB_OUTPUT.
#
# The packages take twice as long as everything before them, and what a change
# of the app or of the core library breaks shows up in the tests. So a run
# after a merge builds them only
#
#   - when its cache is not there. Only a run that builds everything may save
#     it: what it lacked, all later runs would compile again. The cache goes by
#     core/Cargo.lock and the version of Rust, so every change of those builds
#     the packages;
#   - when something that says how the app is packed has changed since the last
#     run on main that passed. While one runs, GitHub keeps only the newest of
#     those that wait, so looking at the merge alone would miss some.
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
  core/Cargo.toml
  core/usir-ffi/Cargo.toml
  core/usir-platform # Android's packages keep the classes that it asks for by name.
  tools/ci/app_licenses.py
  tools/ci/install-flutter.sh
  tools/ci/mobile-packages.sh
)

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
  if [ "$cache_hit" != true ]; then
    echo "there is no cache for these dependencies yet"
    return
  fi
  local last changed
  # A run by hand may have been for one platform only.
  last=$(gh api "repos/$GITHUB_REPOSITORY/actions/workflows/mobile-build.yml/runs?branch=main&status=success&per_page=30" \
    --jq '[.workflow_runs[] | select(.event != "workflow_dispatch")][0].head_sha // empty') || last=
  if [ -z "$last" ] || ! git fetch --quiet --depth=1 origin "$last"; then
    echo "GitHub does not say which run passed last"
    return
  fi
  if ! changed=$(git diff --name-only "$last" HEAD -- "${PACKED_BY[@]}"); then
    echo "nothing to compare with ${last:0:8}"
  elif [ -n "$changed" ]; then
    echo "changed since ${last:0:8}: $(paste -s -d ' ' - <<<"$changed")"
  fi
}

cache_hit="${1:-}"
reason=$(why)
if [ -n "$reason" ]; then
  echo "packages=true" >>"$GITHUB_OUTPUT"
  echo "- packages: yes, $reason" | tee -a "$GITHUB_STEP_SUMMARY"
else
  echo "packages=false" >>"$GITHUB_OUTPUT"
  echo "- packages: no, only the tests" | tee -a "$GITHUB_STEP_SUMMARY"
fi
