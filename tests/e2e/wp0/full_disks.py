# SPDX-License-Identifier: AGPL-3.0-only
"""The phones run out of space again and again while people use them.
Started by tests/e2e/wp0/full_disks.sh, which has more about it.
"""

# Chance decides what happens.
# ruff: noqa: S311

import argparse
import random
import sys
import tempfile
from pathlib import Path

from disks import Disk
from groups import Group, everybody, outcome, say

# groups.py knows where these are.
from phones import CoreError, Phone
from walk import Walk
from world import World

#: What the app says when it has no space for something.
FULL = "USIR_ARCHIVE_STORAGE_FULL"
#: What a phone has for the app, in megabytes.
SIZE = 400
#: What may be left of it, in bytes: nothing at all, or too little for all that is to be written.
LEFT = (0, 0, 0, 4_096, 16_384, 65_536, 300_000, 2_000_000)


class SmallPhone(Phone):
    """A phone with a small disk of its own."""

    def __init__(self, program, library, home, name, server):
        self.disk = Disk(home / name, SIZE)
        super().__init__(program, library, home, name, server)

    def start(self):
        try:
            super().start()
        except CoreError:
            # It has said why the app does not open, and ends.
            self.kill()
            raise


class SmallWorld(World):
    """Three people with such phones."""

    def __init__(self, program, library, home):
        super().__init__(program, library, home)
        self.phones = {
            name: SmallPhone(program, library, home, name, phone.server)
            for name, phone in self.phones.items()
        }

    def close_the_disks(self):
        for phone in self.phones.values():
            phone.kill()
            phone.disk.close()


class FullDisks(Walk):
    """Like any other walk, but that the phones run out of space, and get some again."""

    def __init__(self, world, seed, steps):
        super().__init__(world, seed, steps)
        self._steps[self._fill_the_disk] = 14

    def _fill_the_disk(self, phone):
        left = phone.disk.fill(self.random.choice(LEFT))
        self.say(f"the disk of {phone.name} has {left} bytes left")

    def _make_space(self, phone):
        phone.disk.free()
        self.say(f"the disk of {phone.name} has space again")

    def _step(self):
        for phone in self.world.phones.values():
            # Its user does something about it after a while, and sooner when the app does not
            # even open.
            if phone.disk.is_full and self.random.random() < (0.05 if phone.runs else 0.15):
                self._make_space(phone)
        try:
            super()._step()
        except CoreError as error:
            if error.code != FULL:
                raise
            self.say(f"  {error}")
            self.refusals[FULL] += 1

    def _do(self, phone, what, do, then=lambda _: None, **arguments):
        def came(outcome):
            # The server may have deleted it before the phone had no space to note that.
            then("cut off" if (do, outcome) == ("delete", "refused") else outcome)

        super()._do(phone, what, do, came, **arguments)

    def _begin(self):
        self._have_space()
        super()._begin()

    def _end(self):
        self._have_space()
        super()._end()

    def _have_space(self):
        for phone in self.world.phones.values():
            if phone.disk.is_full:
                self._make_space(phone)


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--phone", type=Path, required=True, help="the program of a phone")
    parser.add_argument("--library", type=Path, required=True, help="the core library")
    parser.add_argument("--seed", type=int, default=random.randrange(1_000_000))
    parser.add_argument("--worlds", type=int, default=3, help="how many go on side by side")
    parser.add_argument("--walks", type=int, default=3, help="one after the other in each")
    parser.add_argument("--steps", type=int, default=120, help="the steps of each walk")
    options = parser.parse_args()
    say(f"--seed {options.seed}")
    with tempfile.TemporaryDirectory(prefix="full-disks-") as home:
        worlds = [
            SmallWorld(options.phone, options.library, Path(home) / f"world-{number}")
            for number in range(options.worlds)
        ]
        groups = [
            Group(world, options.seed * 10 + number, options.steps)
            for number, world in enumerate(worlds)
        ]
        try:
            everybody(groups, Group.open)
            for number in range(options.walks):
                everybody(
                    groups, Group.walk, "with disks that are full at times", number, FullDisks
                )
            if not any(group.refusals[FULL] for group in groups):
                groups[0].wrong("no app has ever run out of space")
            return outcome(groups)
        finally:
            for world in worlds:
                world.close_the_disks()


if __name__ == "__main__":
    sys.exit(main())
