#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Local development environment of U社: two federated homeservers with their
# databases, ingress proxies and coturn, and the stand-ins for external services.
#
#   tools/dev/env.sh up       start the environment and wait until it is healthy.
#                             Run it again after a change or a pull: it restarts
#                             the services that started before their files changed
#   tools/dev/env.sh up hs3   start the third homeserver beside it, a Matrix server
#                             without the U社 module; `up` alone never does
#   tools/dev/env.sh down     stop it, keeping accounts and rooms
#   tools/dev/env.sh reset    stop it and delete all data, the CA, the TURN secret
#                             and the keys of the U社 module
#   tools/dev/env.sh ps       show the containers
#   tools/dev/env.sh logs     follow the logs (optionally of one service)
#   tools/dev/env.sh smoke    run the smoke test against the running environment
#   tools/dev/env.sh ca       print the path of the ingress CA certificate
#   tools/dev/env.sh admin [hs1|hs2] <command...>
#                             the back end's command line on that server (hs1 if
#                             not given), e.g. `admin link --name me` for a login link
#
# USIR_DEV_LIMITS=baseline tools/dev/env.sh up runs the rate limits of the
# configuration baseline instead of the loose ones for tests.
#
# Behind a proxy that re-terminates TLS, USIR_DEV_BUILD_CA=<the proxy's CA
# bundle> lets the builds of the directory and of the back end's pages download
# their crates and npm packages (compose.build-ca.yaml).
#
# USIR_DEV_DIRECTORY_IMAGE=<file> is for CI, which keeps the image of the directory
# between runs: `up` takes it from that file, or builds it and writes the file.
# Nothing here checks that the file fits the sources: the caller names it by them.
#
# In the cloud development container the Docker daemon is installed but not
# running; `up` starts it when run as root. See README.md for the details.

set -euo pipefail
# [a-z] is not every letter in every language: Turkish leaves out "i".
export LC_ALL=C

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
DEV_DIR="$ROOT/server/deploy/dev"
COMPOSE_FILE="$DEV_DIR/compose.yaml"
BUILD_CA_FILE="$DEV_DIR/compose.build-ca.yaml"
LOCAL_DIR="$DEV_DIR/.local"
DOCKERD_LOG="${DOCKERD_LOG:-/tmp/usir-dockerd.log}"

compose() {
  if [ -n "${USIR_DEV_BUILD_CA:-}" ]; then
    docker compose -f "$COMPOSE_FILE" -f "$BUILD_CA_FILE" "$@"
  else
    docker compose -f "$COMPOSE_FILE" "$@"
  fi
}

# With the services that start only when named (their profiles in compose.yaml).
compose_all() {
  compose --profile check --profile hs3 "$@"
}

ensure_docker() {
  if docker info >/dev/null 2>&1; then
    return
  fi
  if ! command -v dockerd >/dev/null 2>&1; then
    echo "error: Docker is not running and dockerd is not installed" >&2
    exit 1
  fi
  if [ "$(id -u)" -ne 0 ]; then
    echo "error: Docker is not running; start it with: sudo dockerd > $DOCKERD_LOG 2>&1 &" >&2
    exit 1
  fi
  echo "starting dockerd (log: $DOCKERD_LOG)"
  # dockerd inherits HTTPS_PROXY from this shell, which is how it reaches
  # Docker Hub through the development container's proxy.
  nohup dockerd >"$DOCKERD_LOG" 2>&1 &
  for _ in $(seq 1 30); do
    if docker info >/dev/null 2>&1; then
      return
    fi
    sleep 1
  done
  echo "error: dockerd did not come up, see $DOCKERD_LOG" >&2
  exit 1
}

# Whether the image of the directory comes from a file, see above.
directory_kept() {
  [ -n "${USIR_DEV_DIRECTORY_IMAGE:-}" ] && [ -f "$USIR_DEV_DIRECTORY_IMAGE" ]
}

# The images that come from registries: those of the services, except the ones
# built here (the directory, the back end's pages), and the base images (FROM)
# of those builds.
registry_images() {
  local kept=""
  if directory_kept; then kept=directory; fi
  compose config --format json | python3 -c '
import json, re, sys
from pathlib import Path

images = set()
for name, service in json.load(sys.stdin)["services"].items():
    build = service.get("build")
    if build is None:
        images.add(service["image"])
        continue
    if name == sys.argv[1]:
        continue
    stages = set()
    dockerfile = Path(build["context"], build.get("dockerfile", "Dockerfile"))
    for line in dockerfile.read_text().splitlines():
        found = re.match(r"\s*FROM\s+(?:--\S+\s+)*(\S+)(?:\s+AS\s+(\S+))?", line, re.I)
        if found:
            if found.group(1) not in stages:
                images.add(found.group(1))
            if found.group(2):
                stages.add(found.group(2))
print("\n".join(sorted(images)))
' "$kept"
}

# Docker Hub limits anonymous pulls per address, and the development container
# shares its address with others, so retry with a growing pause.
pull_images() {
  local delay=15 image
  for attempt in 1 2 3 4; do
    compose pull --quiet --ignore-pull-failures --ignore-buildable 2>&1 || true
    for image in $(registry_images); do
      docker image inspect "$image" >/dev/null 2>&1 || docker pull --quiet "$image" >/dev/null 2>&1 || true
    done
    if images_present; then
      return
    fi
    if [ "$attempt" -eq 4 ]; then
      break
    fi
    echo "image pull failed (attempt $attempt), retrying in ${delay}s" >&2
    sleep "$delay"
    delay=$((delay * 2))
  done
  echo "error: could not pull the images; Docker Hub may be rate limiting, try again later" >&2
  exit 1
}

images_present() {
  local image
  for image in $(registry_images); do
    docker image inspect "$image" >/dev/null 2>&1 || return 1
  done
}

# The directory and the back end's pages, from the working tree; unchanged sources
# come from the build cache.
build_images() {
  if directory_kept; then
    docker load --quiet --input "$USIR_DEV_DIRECTORY_IMAGE" && compose build admin-ui
    return
  fi
  compose build || return
  if [ -n "${USIR_DEV_DIRECTORY_IMAGE:-}" ]; then
    docker save --output "$USIR_DEV_DIRECTORY_IMAGE" usir-dev-directory
  fi
}

check_limits() {
  case "${USIR_DEV_LIMITS:-loose}" in
    loose | baseline) ;;
    *)
      echo "error: USIR_DEV_LIMITS must be loose or baseline, not '$USIR_DEV_LIMITS'" >&2
      exit 2
      ;;
  esac
}

check_build_ca() {
  if [ -n "${USIR_DEV_BUILD_CA:-}" ] && [ ! -r "$USIR_DEV_BUILD_CA" ]; then
    echo "error: USIR_DEV_BUILD_CA is not a readable file: '$USIR_DEV_BUILD_CA'" >&2
    exit 2
  fi
}

# The shared secret of the two coturn instances and of the relay sub-package of
# both homeservers (the Synapse containers copy it, see compose.yaml). It is a
# development value, but still never committed. coturn runs as an unprivileged
# user, so the file is readable by all.
ensure_turn_secret() {
  mkdir -p "$LOCAL_DIR"
  if [ ! -s "$LOCAL_DIR/turn_secret" ]; then
    python3 -c 'import secrets; print(secrets.token_urlsafe(32))' >"$LOCAL_DIR/turn_secret"
  fi
  chmod 644 "$LOCAL_DIR/turn_secret"
}

# The keys of each homeserver's U社 module, 32 random bytes in base64 each, in
# .local/<key>_hs<N>. Readable by their owner only; the Synapse container copies
# them as root to where only Synapse can read them (compose.yaml).
#   identity_key    email addresses, phone numbers and codes are kept only as
#                   hashes keyed with it. Once accounts exist the module refuses
#                   another key (/_usir answers 503), so it is made once and
#                   deleted only by `reset`, together with the data.
#   admin_link_key  signs the one-time login links of the back end (`admin link`).
#   evidence_key    seals the checked content of reports (governance). Content
#                   sealed with one key cannot be opened with another, so it too
#                   is deleted only by `reset`, together with the data.
#   directory_assertion_key
#                   signs the assertions with which the back end calls the
#                   directory's admin API (governance). The directory trusts
#                   hs2's only (write_directory_config).
ensure_module_keys() {
  mkdir -p "$LOCAL_DIR"
  local hs key file
  for hs in hs1 hs2; do
    for key in identity_key admin_link_key evidence_key directory_assertion_key; do
      file="$LOCAL_DIR/${key}_$hs"
      if [ ! -s "$file" ]; then
        (umask 077 && python3 -c 'import base64, secrets; print(base64.b64encode(secrets.token_bytes(32)).decode())' >"$file")
      fi
      chmod 600 "$file"
    done
  done
}

# The directory's configuration, .local/directory.toml, which compose.yaml mounts:
# server/directory/config/dev-compose.toml (WP10's) and an [admin] section that
# trusts the assertions of hs2, which plays the official server as in WP10's
# end-to-end tests; the directory refuses hs1's. The line of [admin.keys] is the
# one the module prints for hs2's key, computed in the Synapse image with neither
# network nor data volume. The file is rewritten only when it changes, because
# `up` restarts a directory that started before (restart_stale).
write_directory_config() {
  local base="$ROOT/server/directory/config/dev-compose.toml" out="$LOCAL_DIR/directory.toml"
  local image line config
  if grep -q '^[[:space:]]*\[admin[].]' "$base"; then
    echo "error: $base has an [admin] section; env.sh adds the dev environment's" >&2
    exit 1
  fi
  image=$(compose config --format json | python3 -c 'import json, sys; print(json.load(sys.stdin)["services"]["hs2"]["image"])')
  if ! line=$(docker run --rm --pull never --network none --entrypoint python \
    -e PYTHONPATH=/modules -e PYTHONDONTWRITEBYTECODE=1 \
    -v "$ROOT/server/synapse-modules:/modules:ro" \
    -v "$LOCAL_DIR/directory_assertion_key_hs2:/run/usir/directory_assertion_key:ro" \
    "$image" -m usir_synapse.governance.assertions /run/usir/directory_assertion_key) ||
    ! [[ "$line" =~ ^\"[A-Za-z0-9_-]+\"\ =\ \"[A-Za-z0-9_-]{43}\"$ ]]; then
    echo "error: the module printed no [admin.keys] line for hs2's directory assertion key" >&2
    exit 1
  fi
  config="$(cat "$base")

# Added by tools/dev/env.sh: the back end of hs2 (the official server here) calls
# the admin API from its pages on http://127.0.0.1:8009.
[admin]
issuer = \"hs2.usir.test\"
audience = \"directory\"
origins = [\"http://127.0.0.1:8009\"]

[admin.keys]
$line"
  if [ ! -f "$out" ] || [ "$(cat "$out")" != "$config" ]; then
    printf '%s\n' "$config" >"$out"
  fi
  # The directory runs as an unprivileged user; the file holds public keys only.
  chmod 644 "$out"
}

# The services read what is mounted from the working tree only when they start:
# Synapse its configuration and the modules, Caddy its Caddyfile. Restarts those
# that started before one of their files changed (stale.py), so that nothing is
# tested against old code.
restart_stale() {
  local names stale
  # shellcheck disable=SC2046 # one argument per container
  names=$(docker inspect $(compose_all ps -q) | python3 "$ROOT/tools/dev/stale.py")
  read -ra stale <<<"$names"
  if [ "${#stale[@]}" -eq 0 ]; then
    return
  fi
  echo "restarting what started before one of its files changed: ${stale[*]}"
  compose_all restart --no-deps "${stale[@]}"
  compose_all up -d --wait --pull never --no-deps --no-recreate "${stale[@]}"
}

# When the U社 module fails to start, Synapse runs on, healthy, and /_usir answers
# 503. Fails with the reason from the log, before any test runs into that.
check_modules() {
  local hs failed=0
  for hs in hs1 hs2; do
    # Answered once the module has started, or failed to.
    if compose exec -T "$hs" curl -fsS -o /dev/null --max-time 60 \
      http://localhost:8008/_usir/public/v1/version 2>/dev/null; then
      continue
    fi
    failed=1
    echo "error: the U社 module of $hs did not start; its log (tools/dev/env.sh logs $hs) says:" >&2
    { compose logs --no-color --no-log-prefix --tail 1000 "$hs" |
      grep -E '^[A-Za-z_][A-Za-z0-9_.]*(: |$)' | tail -n 1 >&2; } || true
  done
  if [ "$failed" = 1 ]; then
    echo "What to do about IdentityKeyMismatchError: server/deploy/dev/README.md" >&2
    exit 1
  fi
}

# admin_cli <hs1|hs2> <command...>: usir_synapse.auth.admin_cli inside that Synapse
# container, as Synapse's user (only it can read the admin link key), with the
# config files that carry the server name, public_baseurl and the module config
# (common.yaml as the entrypoint copied it, see compose.yaml).
admin_cli() {
  local hs=$1
  shift
  # shellcheck disable=SC2016 # expanded by the container's shell
  compose exec -T -u 991:991 "$hs" sh -c \
    'exec python -m usir_synapse.auth.admin_cli -c /config/baseline.yaml -c /data/common.yaml -c "/config/$USIR_HS.yaml" "$@"' \
    admin_cli "$@"
}

# Clients on this machine verify the ingress proxies with this certificate.
export_ca() {
  local out
  if ! out=$(compose cp hs1-ingress:/data/caddy/pki/authorities/local/root.crt "$LOCAL_DIR/ca.crt" 2>&1); then
    echo "$out" >&2
    return 1
  fi
}

cmd="${1:-help}"
shift || true

case "$cmd" in
  up)
    check_limits
    check_build_ca
    ensure_docker
    ensure_turn_secret
    ensure_module_keys
    if ! images_present; then
      pull_images
    fi
    if ! build_images; then
      echo "error: building the images failed. Behind a proxy that re-terminates TLS," >&2
      echo "set USIR_DEV_BUILD_CA to its CA bundle (server/deploy/dev/README.md)." >&2
      exit 1
    fi
    write_directory_config
    compose up -d --wait --pull never "$@"
    restart_stale
    export_ca
    check_modules
    cat <<EOF
dev environment is up (rate limits: ${USIR_DEV_LIMITS:-loose})
  hs1.usir.test  client API http://127.0.0.1:8008  ingress https://127.0.0.1:8443  TURN 127.0.0.1:3478
  hs2.usir.test  client API http://127.0.0.1:8009  ingress https://127.0.0.1:8444  TURN 127.0.0.1:3479
  mail           SMTP 127.0.0.1:1025  inbox http://127.0.0.1:8025
  fakes          SMS, third-party login and push http://127.0.0.1:8090
  directory      http://127.0.0.1:8092 (the modules use http://directory:8090)
  ingress CA     $LOCAL_DIR/ca.crt
development login: POST http://127.0.0.1:8008/_usir/client/v1/auth/dev/login
email login: codes arrive in the Mailpit inbox; POST http://127.0.0.1:8090/_fake/pow solves the challenge
phone login: codes arrive at the SMS stand-in, GET http://127.0.0.1:8090/_fake/sms?to=<number>
back end:    tools/dev/env.sh admin hs1 link --name <you> prints a one-time login link
EOF
    ;;
  down)
    compose_all down "$@"
    ;;
  reset)
    compose_all down --volumes "$@"
    rm -rf "$LOCAL_DIR"
    ;;
  ps)
    compose_all ps "$@"
    ;;
  logs)
    compose_all logs --follow "$@"
    ;;
  smoke)
    # The echo proxy shows the smoke test what the ingress forwards to Synapse.
    compose --profile check up -d --wait --pull never ingress-echo
    restart_stale
    python3 "$ROOT/tools/dev/smoke.py" --local-dir "$LOCAL_DIR" "$@"
    ;;
  ca)
    echo "$LOCAL_DIR/ca.crt"
    ;;
  admin)
    hs=hs1
    case "${1:-}" in
      hs1 | hs2)
        hs=$1
        shift
        ;;
    esac
    admin_cli "$hs" "$@"
    ;;
  help | -h | --help)
    sed -n '4,28p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
    ;;
  *)
    echo "unknown command: $cmd (try: up, down, reset, ps, logs, smoke, ca, admin)" >&2
    exit 2
    ;;
esac
