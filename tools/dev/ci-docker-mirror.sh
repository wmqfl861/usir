#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# For CI on GitHub's hosted runners only, before tools/dev/env.sh up: pull the
# Docker Hub images anonymously and through mirror.gcr.io, Google's public
# mirror of Docker Hub.
#
# The runners carry Docker Hub credentials in ~/.docker/config.json. When Docker
# Hub rejects them, every pull fails, through the mirror too: "unauthorized:
# incorrect username or password", and after a while "toomanyrequests: too many
# failed login attempts for username or IP address" (as on 2026-12-16 from
# about 20:20 UTC). The dev environment needs no account, so this logs the
# runner's Docker out of Docker Hub, for the runner's user and for root (jobs
# that run Docker through sudo, such as server/deploy/install.sh), and puts the
# mirror in front of Docker Hub so that anonymous pulls are not rate limited. Every image of the dev
# environment is pinned by digest, so the mirror serves exactly the same
# content; Docker falls back to Docker Hub for anything the mirror lacks, and
# BuildKit pulls the base images of the directory build the same way.
#
#   tools/dev/ci-docker-mirror.sh
#
# It rewrites /etc/docker/daemon.json, keeping the runner's other settings, and
# restarts Docker, so run it before the job starts any container.

set -euo pipefail

MIRROR="https://mirror.gcr.io"
CONFIG=/etc/docker/daemon.json

if [ "${GITHUB_ACTIONS:-}" != "true" ]; then
  echo "error: only for GitHub Actions runners: it rewrites $CONFIG and restarts Docker" >&2
  exit 2
fi

current='{}'
if sudo test -s "$CONFIG"; then
  current="$(sudo cat "$CONFIG")"
fi
sudo mkdir -p "$(dirname "$CONFIG")"
printf '%s' "$current" | python3 -c '
import json
import sys

config = json.load(sys.stdin)
mirrors = config.setdefault("registry-mirrors", [])
if sys.argv[1] not in mirrors:
    mirrors.insert(0, sys.argv[1])
print(json.dumps(config, indent=2))
' "$MIRROR" | sudo tee "$CONFIG.new" >/dev/null
sudo mv "$CONFIG.new" "$CONFIG"
sudo systemctl restart docker

if ! docker info --format '{{range .RegistryConfig.Mirrors}}{{.}} {{end}}' | grep -q 'mirror\.gcr\.io'; then
  echo "error: Docker did not take the mirror; $CONFIG is now:" >&2
  sudo cat "$CONFIG" >&2
  exit 1
fi
docker logout >/dev/null
sudo docker logout >/dev/null
echo "Docker Hub images now come anonymously and through $MIRROR first"
