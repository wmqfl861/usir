# SPDX-License-Identifier: AGPL-3.0-only
"""One of the two servers is an older version, and is upgraded while people use it.
Started by tests/e2e/wp0/older_server.sh, which has more about it.
"""

# Chance decides what happens, and docker comes from the PATH.
# ruff: noqa: S311, S603

import argparse
import json
import random
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from groups import COMPOSE, ROOT, Group, begin, everybody, outcome, say
from world import World

RELEASE = "server/synapse-modules/usir_synapse/release.json"


def release(behind):
    """What the server says that it runs."""
    command = [*COMPOSE, "exec", "-T", behind, "cat", "/modules/usir_synapse/release.json"]
    return json.loads(subprocess.run(command, check=True, capture_output=True).stdout)["release"]


def upgrade(behind):
    """The server goes away and comes back with the version of this checkout."""
    began = time.monotonic()
    # Without the variable compose.yaml takes the modules and the settings from here.
    subprocess.run([str(ROOT / "tools/dev/env.sh"), "up"], check=True, capture_output=True)
    newest = json.loads((ROOT / RELEASE).read_text())["release"]
    if (now := release(behind)) != newest:
        raise SystemExit(f"{behind} runs version {now} after the upgrade to {newest}")
    say(f"{behind} is upgraded to version {now} after {time.monotonic() - began:.0f} s")


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--phone", type=Path, required=True, help="the program of a phone")
    parser.add_argument("--library", type=Path, required=True, help="the core library")
    parser.add_argument("--behind", choices=("hs1", "hs2"), required=True)
    parser.add_argument("--home", type=Path, help="where the phones keep their data")
    parser.add_argument("--seed", type=int, default=random.randrange(1_000_000))
    parser.add_argument("--worlds", type=int, default=3, help="how many go on side by side")
    parser.add_argument("--steps", type=int, default=100, help="the steps of each walk")
    options = parser.parse_args()
    say(f"--seed {options.seed}, {options.behind} runs version {release(options.behind)}")
    with tempfile.TemporaryDirectory(prefix="older-server-") as home:
        home = options.home or Path(home)
        groups = [
            Group(
                World(options.phone, options.library, home / f"world-{number}"),
                options.seed * 10 + number,
                options.steps,
            )
            for number in range(options.worlds)
        ]
        everybody(groups, Group.open)
        everybody(groups, Group.walk, "with a server that is behind", 0)
        walks = begin(groups, Group.walk, "while it is upgraded", 1)
        time.sleep(10)
        upgrade(options.behind)
        for walk in walks:
            walk.join()
        everybody(groups, Group.walk, "after the upgrade", 2)
        everybody(groups, Group.close)
        return outcome(groups)


if __name__ == "__main__":
    sys.exit(main())
