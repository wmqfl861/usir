# SPDX-License-Identifier: AGPL-3.0-only
"""An experiment, not to be merged: hours in the same process. Does an app that nobody
kills take more and more memory, threads or files, and which code has it? Three phones do
things at random as in tests/e2e/wp8/three_phones, but for the kills. After every walk it
prints what each of them takes, and in the end what has grown, by the code that asked for it.
"""

import argparse
import collections
import os
import subprocess
import sys
import tempfile
import threading
import time
import traceback
from pathlib import Path

import who

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tests/e2e/wp8/three_phones"))

from walk import Walk  # noqa: E402
from world import World  # noqa: E402

PRINTS = threading.Lock()
BEGAN = time.monotonic()
#: So many walks that went wrong tell all that happened.
LOGS = 12

Walk._kill = lambda self, phone: None
Walk._open_again = lambda self: None


def say(text):
    with PRINTS:
        print(f"{(time.monotonic() - BEGAN) / 60:6.1f} {text}", flush=True)


def takes(phone):
    """Memory of its own in MB, threads, open sockets and other files, and MB on the disk."""
    pid = phone._process.pid
    status = dict(
        line.split(":", 1) for line in Path(f"/proc/{pid}/status").read_text().splitlines()
    )
    kinds = collections.Counter()
    for fd in os.listdir(f"/proc/{pid}/fd"):
        try:
            kinds[os.readlink(f"/proc/{pid}/fd/{fd}").startswith("socket:")] += 1
        except OSError:
            pass
    disk = sum(f.stat().st_size for f in phone.home.rglob("*") if f.is_file())
    return (
        f"{int(status['RssAnon'].split()[0]) / 1024:.0f} MB, {status['Threads'].strip()} threads, "
        f"{kinds[True]} sockets, {kinds[False]} files, disk {disk / 1e6:.0f} MB"
    )


def profile(phone):
    """Has the allocator of the phone write down who holds what."""
    call = 'call (int)mallctl("prof.dump", 0, 0, 0, 0)'
    command = ["sudo", "gdb", "-p", str(phone._process.pid), "-batch", "-ex", call]
    subprocess.run(command, capture_output=True, timeout=300, check=False)


def profiles(number, name):
    where = Path(os.environ["PROFILES"])
    found = where.glob(f"{number}-{name}.*.heap")
    return sorted(found, key=lambda it: int(it.name.split(".")[2]))


def live(number, options, home, outcome):
    world, sent, walks = World(options.phone, options.library, home / str(number)), 0, 0
    logs, profiled = 0, 0
    try:
        world.open()
        while time.monotonic() - BEGAN < options.minutes * 60:
            walk = Walk(world, options.seed + walks * 100 + number, options.steps)
            problems = walk.go()
            walks += 1
            sent += len(walk.messages)
            for name, phone in world.phones.items():
                say(f"world {number} walk {walks} messages {sent} {name}: {takes(phone)}")
            for problem in problems:
                say(f"world {number} walk {walks} PROBLEM {problem[:700]}")
                outcome.append(problem)
            if problems and logs < LOGS:
                logs += 1
                say(f"world {number} walk {walks} did\n" + "\n".join(line[:500] for line in walk.log))
            if walks == 2 or time.monotonic() - profiled > options.every * 60:
                profiled = time.monotonic()
                for phone in world.phones.values():
                    profile(phone)
            if options.rest and walks % 10 == 0:
                time.sleep(options.rest)
                for name, phone in world.phones.items():
                    say(f"world {number} after {options.rest} s of rest {name}: {takes(phone)}")
    except Exception:
        say(f"world {number}: {traceback.format_exc()}")
        outcome.append("broke off")
    for name, phone in world.phones.items():
        try:
            profile(phone)
            heaps = profiles(number, name)
            # What starts the program is next to it.
            program = options.phone.with_name("real")
            first, last = who.sums(program, heaps[0]), who.sums(program, heaps[-1])
            say(f"world {number} {name} since walk 2: " + who.grew(first, last))
            say(f"world {number} {name} now: " + who.holds(last))
        except Exception:
            say(f"world {number} {name}: {traceback.format_exc()}")
        phone.kill()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--phone", type=Path, required=True)
    parser.add_argument("--library", type=Path, required=True)
    parser.add_argument("--minutes", type=float, default=10)
    parser.add_argument("--worlds", type=int, default=2)
    parser.add_argument("--steps", type=int, default=120)
    parser.add_argument("--rest", type=int, default=0)
    parser.add_argument("--every", type=float, default=30, help="minutes between two profiles")
    parser.add_argument("--seed", type=int, default=int(time.time()) % 1_000_000 * 1000)
    options = parser.parse_args()
    outcome = []
    with tempfile.TemporaryDirectory() as home:
        threads = [
            threading.Thread(target=live, args=(number, options, Path(home), outcome))
            for number in range(options.worlds)
        ]
        for thread in threads:
            thread.start()
        for thread in threads:
            thread.join()
    return 1 if outcome else 0


if __name__ == "__main__":
    sys.exit(main())
