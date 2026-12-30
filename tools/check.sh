#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Local checks before a pull request: the checks of the CI pipelines that the
# change triggers (tools/ci/pipelines.yaml), run on this machine.
#
#   tools/check.sh                 the pipelines triggered by the commits and the
#                                  working tree since the merge base with origin/main
#   tools/check.sh server tools    these pipelines only
#   tools/check.sh --all           every pipeline
#
# The policy checks run first every time: OWNERS.yaml, the SPDX identifiers of
# the changed files, the numbers of the decision records, the links and tables of
# the documents, the tests that they name and the requirements trace table. A
# check whose tools are not installed is skipped with a note, and the summary
# lists what did not run; CI runs everything. Left to CI because they download
# tools or take minutes:
# the Redocly and json-schema-ref-parser review and the TypeScript and Dart
# compile of the contracts pipeline, the website's check in a browser (web), the
# dev environment's smoke test (tools/dev/env.sh up && tools/dev/env.sh smoke),
# the core library's tests against it (integration) and its build for Android.
#
# Each check_<pipeline> function mirrors .github/workflows/<pipeline>.yml. Keep
# them in step when a workflow changes; tools/tests/test_check_scripts.py checks
# that every pipeline has one.
set -uo pipefail

cd "$(dirname "$0")/.."

passed=()
failed=()
skipped=()

step() {
  # step <name> <command...>: run one check from the repository root.
  local name=$1
  shift
  echo "== $name"
  if "$@"; then
    passed+=("$name")
  else
    failed+=("$name")
  fi
}

skip() {
  echo "-- skipped $1: $2"
  skipped+=("$1: $2")
}

have() { command -v "$1" >/dev/null 2>&1; }

py_has() { python3 -c "import $1" >/dev/null 2>&1; }

# The modules of tools/requirements.txt that the contracts checks import; the
# tools tests run those checks too.
CONTRACTS_MODULES=(yaml jsonschema openapi_spec_validator grpc_tools nacl canonicaljson cryptography)

# first_missing <module...>: print the first module that python3 cannot import.
first_missing() {
  local m
  for m in "$@"; do
    if ! py_has "$m"; then
      echo "$m"
      return
    fi
  done
}

ruff_cmd() {
  if have ruff; then
    echo ruff
  elif py_has ruff; then
    echo "python3 -m ruff"
  fi
}

changed_files() {
  local base
  base=$(git merge-base origin/main HEAD 2>/dev/null) || base=$(git rev-parse HEAD)
  {
    git diff --name-only "$base"
    git ls-files --others --exclude-standard
  } | sort -u
}

check_policy() {
  if ! py_has yaml; then
    skip policy "pip install -r tools/requirements.txt"
    return
  fi
  step "OWNERS.yaml" python3 tools/ci/owners.py validate
  local files=() f
  while IFS= read -r f; do
    if [ -f "$f" ]; then files+=("$f"); fi
  done < <(changed_files)
  if [ ${#files[@]} -gt 0 ]; then
    step "SPDX identifiers" python3 tools/ci/spdx.py "${files[@]}"
  fi
  step "decision records" python3 tools/ci/adr_numbers.py
  step "database scripts that were released" python3 tools/ci/released_scripts.py
  step "links of the documents, and the tests that they name" python3 tools/ci/doc_links.py
  step "tables of the documents" python3 tools/ci/doc_tables.py
  step "trace table" python3 tools/ci/trace_table.py validate
}

check_contracts() {
  local missing
  missing=$(first_missing "${CONTRACTS_MODULES[@]}")
  if [ -n "$missing" ]; then
    skip contracts "pip install -r tools/requirements.txt (no module $missing)"
    return
  fi
  step "contracts validate" python3 tools/ci/contracts.py validate
  if have cargo; then
    step "generated files" tools/gen.sh --check
  else
    skip "generated files" "install Rust with rustup (tools/gen.sh runs the Protobuf generator of usir-dm)"
  fi
  if have rustc; then
    step "generated Rust compiles" bash -c '
      out=$(mktemp -d) || exit 1
      trap "rm -rf \"$out\"" EXIT
      for f in constants error_codes; do
        rustc --edition 2021 --crate-type lib --crate-name "usir_$f" \
          --out-dir "$out" "core/usir-types/src/$f.rs" || exit 1
      done'
  else
    skip "generated Rust compiles" "install Rust with rustup"
  fi
  step "generated Python compiles" python3 -m py_compile \
    server/synapse-modules/usir_synapse/common/constants.py \
    server/synapse-modules/usir_synapse/common/error_codes.py
  skip "Redocly, TypeScript and Dart checks" "they download tools, CI runs them"
}

check_server() {
  local ruff
  ruff=$(ruff_cmd)
  if [ -z "$ruff" ] || [ -n "$(first_missing synapse pytest xdist)" ]; then
    skip server "pip install -r server/synapse-modules/requirements-dev.txt"
  else
    step "server ruff check" bash -c "cd server/synapse-modules && $ruff check ."
    step "server ruff format" bash -c "cd server/synapse-modules && $ruff format --check ."
    step "server pytest" bash -c "cd server/synapse-modules && python3 -m pytest -q -n auto --dist loadfile"
  fi
  skip "dev environment smoke test" "tools/dev/env.sh up && tools/dev/env.sh smoke"
}

check_directory() {
  if ! have cargo; then
    skip directory "install Rust with rustup"
    return
  fi
  step "directory rustfmt" bash -c "cd server/directory && cargo fmt --check"
  step "directory clippy" bash -c \
    "cd server/directory && cargo clippy --all-targets --locked -- -D warnings"
  if [ -n "${USIR_DIRECTORY_TEST_DATABASE_URL:-}" ]; then
    step "directory tests" bash -c "cd server/directory && cargo test --locked"
  else
    skip "directory tests" "set USIR_DIRECTORY_TEST_DATABASE_URL (server/directory/README.md)"
  fi
  if have cargo-deny; then
    step "directory cargo-deny" bash -c "cd server/directory && cargo deny --locked check"
  else
    skip "directory cargo-deny" "cargo install cargo-deny --version 0.22.3 --locked"
  fi
}

check_core() {
  if [ ! -f core/Cargo.toml ]; then
    echo "== core: no Rust workspace yet"
    return
  fi
  if ! have cargo; then
    skip core "install Rust with rustup; core/rust-toolchain.toml picks the version"
    return
  fi
  step "core rustfmt" bash -c "cd core && cargo fmt --all --check"
  step "core clippy" bash -c \
    "cd core && cargo clippy --workspace --all-targets --all-features --locked -- -D warnings"
  step "core tests" bash -c "cd core && cargo test --workspace --locked"
  step "core dependency rules" python3 tools/ci/core_deps.py
  step "the licenses that the app shows" python3 app/licenses/notices.py --check
  if have cargo-deny; then
    step "core cargo-deny" bash -c "cd core && cargo deny --locked check"
  else
    skip "core cargo-deny" "cargo install cargo-deny --version 0.22.3 --locked"
  fi
}

check_integration() {
  skip integration "needs the dev environment: tools/dev/env.sh up (again after a change), then in core/: cargo test --workspace --locked --features usir-matrix/devserver --test devserver"
}

# flutter_ok <pipeline>: Flutter is there, and the app has its packages.
flutter_ok() {
  if ! have flutter; then
    skip "$1" "install Flutter $(cat app/.flutter-version)"
    return 1
  fi
  step "app pub get" bash -c "cd app && flutter pub get >/dev/null"
}

check_app() {
  flutter_ok app || return 0
  step "app format" bash -c \
    "cd app && dart format --output=none --set-exit-if-changed lib test integration_test"
  step "app analyze" bash -c "cd app && flutter analyze"
  step "app text classes" tools/gen_l10n.sh --check
  step "app texts in both languages" python3 tools/ci/app_checks.py l10n
  step "app calls the mock can stand in for" python3 tools/ci/app_checks.py ffi-calls
  step "app tests that need the core library are in one place" python3 tools/ci/app_checks.py host-core
  if py_has fontTools; then
    step "app test font has every character" python3 tools/fonts/golden_font.py coverage
  else
    skip "app test font has every character" "pip install -r tools/requirements.txt"
  fi
  step "app tests on the mock core" bash -c "cd app && flutter test --exclude-tags host-core"
}

check_bindings() {
  flutter_ok bindings || return 0
  if have flutter_rust_bridge_codegen && have cargo-expand; then
    step "app bindings" tools/gen_ffi.sh --check
  else
    skip "app bindings" "cargo install flutter_rust_bridge_codegen --version 2.13.0 --locked, and cargo-expand 1.0.130"
  fi
  if have cargo; then
    step "app tests with the core library" bash -c \
      "(cd core && cargo build -p usir-ffi --locked) && cd app && flutter test test/host_core"
  else
    skip "app tests with the core library" "install Rust with rustup"
  fi
}

check_licenses() {
  flutter_ok licenses || return 0
  step "app Dart licenses" python3 tools/ci/app_licenses.py dart
  step "app Swift licenses" python3 tools/ci/app_licenses.py swift
  skip "app Gradle licenses" "they need the Android SDK, CI runs them"
}

check_font() {
  local missing made
  missing=$(first_missing fontTools zstandard)
  if [ -n "$missing" ]; then
    skip font "pip install -r tools/requirements.txt (no module $missing)"
    return
  fi
  made=$(mktemp -d)
  step "the font of the screenshot tests" bash -c \
    "python3 tools/fonts/golden_font.py fetch '$made/package' && \
     python3 tools/fonts/golden_font.py build '$made/package' '$made/font' && \
     python3 tools/fonts/golden_font.py check '$made/font'"
  rm -rf "$made"
}

# node_ok <dir>: the Node on PATH suits the project in <dir>: the major version
# of its .nvmrc and no older (its package.json asks for ^<that version>).
node_ok() {
  local want have_v
  want=$(tr -d '[:space:]' <"$1/.nvmrc")
  have_v=$(node --version 2>/dev/null) || return 1
  have_v=${have_v#v}
  [ "${have_v%%.*}" = "${want%%.*}" ] &&
    [ "$(printf '%s\n%s\n' "$want" "$have_v" | sort -V | head -n 1)" = "$want" ]
}

check_web() {
  local dir
  for dir in web/admin web/site; do
    [ -f "$dir/package.json" ] || continue
    if ! have npm || ! node_ok "$dir"; then
      skip "$dir" "install Node $(tr -d '[:space:]' <"$dir/.nvmrc") ($dir/.nvmrc)"
      continue
    fi
    # The steps of web.yml, stopping at the first failure as the CI job does.
    step "$dir" bash -c "cd $dir && npm run licenses && npm ci --ignore-scripts --no-audit --no-fund \
      && npm run check && npm test && npm run build"
  done
  skip "the website in a browser" "it downloads Chromium, CI runs it (tests/e2e/wp10/browser)"
}

check_tools() {
  local missing
  # The tests of tools/fonts/ build fonts with fontTools.
  missing=$(first_missing pytest "${CONTRACTS_MODULES[@]}" fontTools)
  if [ -n "$missing" ]; then
    skip tools "pip install -r tools/requirements.txt (no module $missing)"
    return
  fi
  step "tools tests" python3 -m pytest -q -p no:cacheprovider tools/tests
  if have actionlint; then
    step "actionlint" actionlint
  else
    skip actionlint "pip install actionlint-py==1.7.12.25"
  fi
}

check_release() {
  local missing
  missing=$(first_missing pytest yaml nacl)
  if [ -n "$missing" ]; then
    skip release "pip install -r tools/requirements.txt (no module $missing)"
    return
  fi
  step "server releases" python3 -m pytest -q -p no:cacheprovider tools/release/test_server_release.py
  step "signed manifest" python3 tools/release/server_release.py verify
  missing=$(first_missing playwright cryptography)
  if [ -n "$missing" ]; then
    skip "signing page" "pip install -r tools/release/requirements.txt (no module $missing)"
    return
  fi
  step "signing page" python3 -m pytest -q -p no:cacheprovider tools/release/test_sign_page.py
}

if ! py_has yaml; then
  echo "tools/check.sh needs PyYAML: pip install -r tools/requirements.txt" >&2
  exit 2
fi

all_pipelines=()
while IFS= read -r p; do all_pipelines+=("$p"); done \
  < <(python3 tools/ci/changes.py --all --list)

pipelines=()
case "${1:-}" in
  -h | --help)
    sed -n '4,22p' "$0" | sed 's/^# \{0,1\}//'
    exit 0
    ;;
  --all)
    pipelines=("${all_pipelines[@]}")
    ;;
  "")
    while IFS= read -r p; do
      if [ -n "$p" ]; then pipelines+=("$p"); fi
    done < <(changed_files | python3 tools/ci/changes.py --paths - --list)
    ;;
  *)
    for p in "$@"; do
      if ! printf '%s\n' "${all_pipelines[@]}" | grep -qx -- "$p"; then
        echo "unknown pipeline '$p'; the pipelines are: ${all_pipelines[*]}" >&2
        exit 2
      fi
    done
    pipelines=("$@")
    ;;
esac

check_policy
echo "pipelines: ${pipelines[*]:-none}"
for p in ${pipelines[@]+"${pipelines[@]}"}; do
  "check_$p"
done

echo
echo "passed:  ${#passed[@]}"
if [ ${#skipped[@]} -gt 0 ]; then
  echo "skipped: ${#skipped[@]}"
  printf '  %s\n' "${skipped[@]}"
fi
if [ ${#failed[@]} -gt 0 ]; then
  echo "failed:  ${#failed[@]}"
  printf '  %s\n' "${failed[@]}"
  exit 1
fi
echo "all checks that ran passed"
