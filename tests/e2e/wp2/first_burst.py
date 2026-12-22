# SPDX-License-Identifier: AGPL-3.0-only
"""Measurement for verification report 04, finding 11: how many removals from channels
never reach the other server when they are the first thing hs1 sends it after a restart.

    python3 first_burst.py --rounds 10

A member on hs2 joins a community of hs1 and its channels, hs1 restarts, and the member
leaves the space, so that hs1 removes them from every channel at once. Then hs2 is asked
which channels it still has them in. hs1 is busy meanwhile, because it compresses time as
``test_retention.py`` does and purges old messages in every room (``--idle``: it does
not). Each round restarts hs1, so nothing else may use the two servers.
"""

from __future__ import annotations

import argparse
import time

from harness import (
    CHANNELS,
    HS1,
    HS2,
    clear_backoff,
    compose,
    set_tunables,
    wait_for,
    wait_healthy,
)

#: One "day" of the retention package in the busy case, and how often it purges.
DAY_MS = 1000
PURGE_S = 5
#: From hs1's start until its first purge round is under way.
BUSY_AFTER_S = 8
#: How long a removal may take to reach hs2.
ARRIVE_S = 5


def measure(rounds: int, channels: int, busy: bool) -> tuple[int, int]:
    """(removals hs2 never heard of, all removals)."""
    stamp = str(int(time.time() * 10))[-9:]
    owner, member = HS1.login(f"boss{stamp}"), HS2.login(f"far{stamp}")
    space = owner.create_community()
    found = owner.channels(space)
    if (extra := channels - len(found)) > 0:
        listing = owner.content(space, CHANNELS)
        for n in range(extra):
            listing["channels"].append(
                {"key": f"x{n}", "name": f"x{n}", "kind": "chat", "order": 10 + n}
            )
        status, body = owner.put_state(space, CHANNELS, "", listing)
        assert status == 200, body
        found = owner.channels(space, count=channels)
    rooms = list(found.values())
    lost = 0
    for i in range(rounds):
        assert member.join(space, HS1.name)[0] == 200
        wait_for("the join", lambda: owner.membership(space, member.user_id) == "join" or None)
        for room in rooms:
            status, body = member.join(room, HS1.name)
            assert status == 200, body
        compose("restart", HS1.service)
        wait_healthy(HS1)
        clear_backoff(HS1)
        if busy:
            time.sleep(BUSY_AFTER_S)
        assert member.leave(space)[0] == 200
        wait_for(
            "hs1 to remove the member",
            lambda: all(owner.membership(r, member.user_id) == "leave" for r in rooms) or None,
        )
        time.sleep(ARRIVE_S)
        left = member.joined_rooms() & set(rooms)
        lost += len(left)
        print(f"round {i + 1}: still in {len(left)} of {len(rooms)} channels", flush=True)
        for room in left:
            member.leave(room)
    return lost, rounds * len(rooms)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rounds", type=int, default=10)
    parser.add_argument("--channels", type=int, default=3)
    parser.add_argument("--idle", action="store_true", help="hs1 has nothing else to do")
    args = parser.parse_args()
    keys = ("retention.day_ms", "retention.interval_s")
    if not args.idle:
        set_tunables(HS1, dict(zip(keys, (DAY_MS, PURGE_S), strict=True)))
    try:
        lost, removals = measure(args.rounds, args.channels, not args.idle)
    finally:
        if not args.idle:
            set_tunables(HS1, dict.fromkeys(keys))
    print(f"{lost} of {removals} removals never reached hs2")


if __name__ == "__main__":
    main()
