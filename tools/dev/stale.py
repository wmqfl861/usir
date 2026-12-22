#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Names the services of the dev environment that still run on old files.

    docker inspect CONTAINER... | stale.py

The services read what compose.yaml mounts from the working tree only when they
start: Synapse its configuration and the modules, Caddy its Caddyfile, the
stand-ins their program. Prints the running services that started before one of
those files changed, on one line; env.sh restarts them.
"""

from __future__ import annotations

import json
import os
import sys
from datetime import datetime
from typing import Any

# Folders inside a mounted one that no service reads.
UNREAD = {"__pycache__", "tests"}


def changed_since(source: str, started: float) -> bool:
    """Whether the file ``source``, or one in the folder ``source``, is newer."""
    if os.path.isfile(source):
        return os.stat(source).st_mtime > started
    for folder, inner, names in os.walk(source):
        inner[:] = [name for name in inner if name not in UNREAD]
        if any(os.stat(os.path.join(folder, name)).st_mtime > started for name in names):
            return True
    return False


def stale_services(containers: list[dict[str, Any]]) -> list[str]:
    """The services among ``containers``, as ``docker inspect`` prints them."""
    found = set()
    for container in containers:
        started = datetime.fromisoformat(container["State"]["StartedAt"]).timestamp()
        mounted = [mount["Source"] for mount in container["Mounts"] if mount["Type"] == "bind"]
        if container["State"]["Running"] and any(changed_since(m, started) for m in mounted):
            found.add(container["Config"]["Labels"]["com.docker.compose.service"])
    return sorted(found)


if __name__ == "__main__":
    print(" ".join(stale_services(json.load(sys.stdin))))
