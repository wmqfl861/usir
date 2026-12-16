#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# For CI on GitHub's hosted runners only: let the runner's Docker pull Docker
# Hub images through mirror.gcr.io, Google's public mirror of Docker Hub, before
# tools/dev/env.sh up. Docker Hub at times refuses the runners' shared addresses
# ("toomanyrequests: too many failed login attempts for username or IP
# address"), and then every job that starts the dev environment fails. The dev
# environment pins every image by digest, so the mirror serves exactly the same
# content; Docker falls back to Docker Hub for anything the mirror lacks. Docker
# BuildKit pulls the base images of the directory build the same way.
#
#   tools/dev/ci-docker-mirror.sh
#
# It adds the mirror to /etc/docker/daemon.json, keeping the runner's other
# settings, and restarts Docker, so run it before the job starts any container.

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
echo "Docker Hub images now come through $MIRROR first"

# Diagnostics while Docker Hub refuses the runners (temporary): the client's
# registry settings, names only, and one pull by digest with and without them.
echo "docker $(docker version --format '{{.Server.Version}}'), $(docker info --format '{{.Driver}}')"
python3 - <<'PY'
import json
import os
import pathlib

path = pathlib.Path(os.environ.get("DOCKER_CONFIG", pathlib.Path.home() / ".docker")) / "config.json"
if not path.exists():
    print(f"{path}: none")
else:
    config = json.loads(path.read_text() or "{}")
    print(f"{path}: keys {sorted(config)}")
    print("  auths for:", sorted(config.get("auths", {})))
    print("  credsStore:", config.get("credsStore"), "credHelpers for:", sorted(config.get("credHelpers", {})))
PY
probe="axllent/mailpit:v1.35.1@sha256:1f1a10999bb1ff72519f4d2693b1e08d878dd90f3beeb6abb5ecf1889f960721"
if docker pull -q "$probe" >/dev/null 2>/tmp/probe.err; then
  echo "probe pull with the runner's Docker config: ok"
  docker image rm -f "$probe" >/dev/null
else
  echo "probe pull with the runner's Docker config: $(tail -1 /tmp/probe.err)"
  empty="$(mktemp -d)"
  if DOCKER_CONFIG="$empty" docker pull -q "$probe" >/dev/null 2>/tmp/probe.err; then
    echo "probe pull without credentials: ok"
    docker image rm -f "$probe" >/dev/null
  else
    echo "probe pull without credentials: $(tail -1 /tmp/probe.err)"
  fi
fi
