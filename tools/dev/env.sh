#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Local development environment of U社.
#
#   tools/dev/env.sh up       start the environment and wait until it is healthy
#   tools/dev/env.sh down     stop it, keeping accounts and rooms
#   tools/dev/env.sh reset    stop it and delete all data
#   tools/dev/env.sh ps       show the containers
#   tools/dev/env.sh logs     follow the logs (optionally of one service)
#   tools/dev/env.sh smoke    run the smoke test against the running environment
#
# In the cloud development container the Docker daemon is installed but not
# running; `up` starts it when run as root. See README.md for the details.

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
COMPOSE_FILE="$ROOT/server/deploy/dev/compose.yaml"
DOCKERD_LOG="${DOCKERD_LOG:-/tmp/usir-dockerd.log}"

compose() {
  docker compose -f "$COMPOSE_FILE" "$@"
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

# Docker Hub limits anonymous pulls per address, and the development container
# shares its address with others, so retry with a growing pause.
pull_images() {
  local delay=15
  for attempt in 1 2 3 4; do
    if compose pull --quiet --ignore-pull-failures 2>&1 && images_present; then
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
  for image in $(compose config --images); do
    docker image inspect "$image" >/dev/null 2>&1 || return 1
  done
}

cmd="${1:-help}"
shift || true

case "$cmd" in
  up)
    ensure_docker
    if ! images_present; then
      pull_images
    fi
    compose up -d --wait --pull never "$@"
    echo "dev homeserver hs1.usir.test is up: http://127.0.0.1:8008"
    echo "development login: POST http://127.0.0.1:8008/_usir/client/v1/auth/dev/login"
    ;;
  down)
    compose down "$@"
    ;;
  reset)
    compose down --volumes "$@"
    ;;
  ps)
    compose ps "$@"
    ;;
  logs)
    compose logs --follow "$@"
    ;;
  smoke)
    python3 "$ROOT/tools/dev/smoke.py" "$@"
    ;;
  help | -h | --help)
    sed -n '4,15p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
    ;;
  *)
    echo "unknown command: $cmd (try: up, down, reset, ps, logs, smoke)" >&2
    exit 2
    ;;
esac
