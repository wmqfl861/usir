#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Starts again the containers of the U社 server that Docker stopped on an error. install.sh
# copies this to <USIR_HOME>/bin/restart-crashed and has systemd run it every few minutes
# (usir-restart.timer); run it by hand as root at any time:
#
#   /opt/usir/bin/restart-crashed
#
# Only the containers that stopped on an error are started, most often because the disk filled
# and Docker could not bring them back (docker inspect shows a non-empty State.Error). A
# container an operator stopped, or one that install.sh --restore is still working on, exited
# cleanly (no error) and is left alone. A whole `docker compose up -d` would disturb those, so
# each crashed container is started on its own.

set -euo pipefail
umask 077
# Whatever language the machine is set to (install.sh says why).
export LC_ALL=C.UTF-8

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
home=$(dirname "$here")
compose=(docker compose --project-directory "$home" -f "$home/compose.yaml")

# Each container of this server that Docker has stopped, and the error it recorded when it did:
# empty when it exited cleanly or an operator stopped it, non-empty (e.g. "no space left on
# device") when it crashed. Only the crashed ones are started again, each on its own.
restart_crashed() {
  local id error name started=""
  while read -r id; do
    [ -n "$id" ] || continue
    error=$(docker inspect -f '{{.State.Error}}' "$id" 2>/dev/null) || continue
    [ -n "$error" ] || continue
    name=$(docker inspect -f '{{.Name}}' "$id" 2>/dev/null || echo "$id")
    if docker start "$id" >/dev/null 2>&1; then started+=" ${name#/}"; fi
  done < <("${compose[@]}" ps --all --status exited --status dead --quiet 2>/dev/null || true)
  [ -z "$started" ] || echo "重新启动了停在错误里的容器：${started# }"
}

restart_crashed
