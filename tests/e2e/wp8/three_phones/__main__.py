# SPDX-License-Identifier: AGPL-3.0-only
"""Walks of three phones, until the time is over. Started by
tests/e2e/wp8/three_phones.sh, which has more about it.
"""

# Chance decides what happens, and docker comes from the PATH.
# ruff: noqa: S311, S603, S607

from __future__ import annotations

import argparse
import random
import subprocess
import sys
import tempfile
import threading
import time
import traceback
from pathlib import Path

from walk import Walk
from world import World

COMPOSE = Path(__file__).resolve().parents[4] / "server/deploy/dev/compose.yaml"
#: One prints at a time.
PRINTS = threading.Lock()


def say(text: str) -> None:
    with PRINTS:
        print(text, flush=True)


class Outages(threading.Thread):
    """Nobody reaches one of the two servers for some seconds, now and then."""

    def __init__(self) -> None:
        super().__init__(daemon=True)
        self._is_over = threading.Event()

    def run(self) -> None:
        while not self._is_over.wait(random.uniform(8, 25)):
            server = random.choice(["hs1-ingress", "hs2-ingress"])
            self._ask("pause", server)
            self._is_over.wait(random.uniform(1, 9))
            self._ask("unpause", server)

    @staticmethod
    def _ask(do: str, server: str) -> None:
        subprocess.run(
            ["docker", "compose", "-f", str(COMPOSE), do, server], check=True, capture_output=True
        )

    def stop(self) -> None:
        self._is_over.set()
        self.join()


class Walker(threading.Thread):
    """One world, with one walk after the other in it."""

    def __init__(self, number: int, arguments: argparse.Namespace, end: float) -> None:
        super().__init__(daemon=True)
        self.arguments = arguments
        self.end = end
        self.seeds = range(arguments.seed + number, sys.maxsize, arguments.worlds)
        home = arguments.home / f"world-{number}"
        self.world = World(arguments.phone, arguments.library, home, has_lines=arguments.outages)
        self.walks = self.sent = 0
        self.problems: list[str] = []

    def run(self) -> None:
        try:
            self.world.open()
            for seed in self.seeds:
                self._walk(seed)
                if time.monotonic() > self.end or self.walks == self.arguments.walks:
                    break
            self.world.close()
        except Exception:
            # Whatever it is: the others go on, and this is a failure.
            self.problems.append(f"seed {self.seeds[self.walks]}: {traceback.format_exc()}")
            say(self.problems[-1])
        for phone in self.world.phones.values():
            phone.kill()

    def _walk(self, seed: int) -> None:
        walk = Walk(self.world, seed, self.arguments.steps)
        problems = walk.go()
        self.walks += 1
        self.sent += len(walk.messages)
        self.problems += (f"seed {seed}: {problem}" for problem in problems)
        what = "\n".join(
            [
                f"seed {seed}: {len(walk.messages)} messages, {len(problems)} problems, "
                f"refused: {dict(walk.refusals)}",
                *(f"  {problem}" for problem in problems),
                *(walk.log if problems or self.arguments.verbose else ()),
            ]
        )
        say(what)
        if problems:
            # The next walk begins with phones that hang on to nothing.
            for phone in self.world.phones.values():
                phone.kill()
                phone.start()


def main() -> int:
    parser = argparse.ArgumentParser(prog="three_phones.sh", description=__doc__)
    parser.add_argument("--phone", type=Path, required=True, help="the program of a phone")
    parser.add_argument("--library", type=Path, required=True, help="the core library")
    parser.add_argument("--home", type=Path, help="where the phones keep their data")
    parser.add_argument("--seed", type=int, default=random.randrange(1_000_000) * 100)
    parser.add_argument("--minutes", type=float, default=10, help="no walk begins after that")
    parser.add_argument("--walks", type=int, help="at most so many in each world")
    parser.add_argument("--worlds", type=int, default=3, help="how many go on side by side")
    parser.add_argument("--steps", type=int, default=120, help="the steps of a walk")
    parser.add_argument(
        "--outages",
        action="store_true",
        help="the servers are away at times, and the phones' lines are bad in every other walk",
    )
    parser.add_argument("--verbose", action="store_true", help="tell of every step")
    arguments = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="three-phones-") as home:
        arguments.home = arguments.home or Path(home)
        end = time.monotonic() + 60 * arguments.minutes
        walkers = [Walker(number, arguments, end) for number in range(arguments.worlds)]
        outages = Outages()
        if arguments.outages:
            outages.start()
        try:
            for walker in walkers:
                walker.start()
            for walker in walkers:
                walker.join()
        finally:
            # No server stays away, also when the user stops all this.
            if arguments.outages:
                outages.stop()
    walks = sum(walker.walks for walker in walkers)
    sent = sum(walker.sent for walker in walkers)
    problems = [problem for walker in walkers for problem in walker.problems]
    say(f"{walks} walks, {sent} messages, {len(problems)} problems")
    for problem in problems:
        say(f"  {problem.splitlines()[0][:300]}")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
