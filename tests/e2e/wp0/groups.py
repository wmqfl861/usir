# SPDX-License-Identifier: AGPL-3.0-only
"""Several groups of the three phones of tests/e2e/wp8/three_phones, which go through the
same at the same time. For older_app.py, older_server.py and full_disks.py.
"""

import sys
import threading
import traceback
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "tests/e2e/wp8/three_phones"))

from walk import Walk  # noqa: E402

COMPOSE = ["docker", "compose", "-f", str(ROOT / "server/deploy/dev/compose.yaml")]
PRINTS = threading.Lock()


def say(text):
    with PRINTS:
        print(text, flush=True)


class Group:
    """Three phones in a world of their own, and what went wrong there."""

    def __init__(self, world, seed, steps):
        self.world, self.seed, self.steps = world, seed, steps
        self.problems, self.messages, self.has_failed = [], 0, False
        #: What the apps refused, by the code that they gave.
        self.refusals = Counter()

    def attempt(self, step, *arguments):
        try:
            step(self, *arguments)
        except Exception:
            # Whatever it is: the others go on, and this is a failure.
            self.has_failed = True
            self.wrong(traceback.format_exc())

    def wrong(self, what):
        self.problems.append(f"seed {self.seed}: {what}")
        say(self.problems[-1])

    def open(self):
        self.world.open()

    def walk(self, how, number, kind=Walk):
        """Does things at random; in the end everybody has to show the same."""
        walk = kind(self.world, self.seed * 10 + number, self.steps)
        problems = walk.go()
        self.messages += len(walk.messages)
        self.refusals += walk.refusals
        refused = f", refused: {dict(walk.refusals)}" if walk.refusals else ""
        say(f"seed {self.seed}: {how}: {len(walk.messages)} messages{refused}")
        for problem in problems:
            self.wrong(f"{how}: {problem}")
        if problems:
            say("\n".join(walk.log))

    def close(self):
        self.world.close()


def begin(groups, step, *arguments):
    """All of them at the same time, but for those where something went wrong."""
    threads = [
        threading.Thread(target=group.attempt, args=(step, *arguments), daemon=True)
        for group in groups
        if not group.has_failed
    ]
    for thread in threads:
        thread.start()
    return threads


def everybody(groups, step, *arguments):
    """The same, until the last one is through."""
    for thread in begin(groups, step, *arguments):
        thread.join()


def outcome(groups):
    """Ends the phones, sums up and gives the exit code."""
    for group in groups:
        for phone in group.world.phones.values():
            phone.kill()
    problems = [problem for group in groups for problem in group.problems]
    say(f"{sum(group.messages for group in groups)} messages, {len(problems)} problems")
    for problem in problems:
        say(f"  {problem.splitlines()[-1][:300]}")
    return 1 if problems else 0
