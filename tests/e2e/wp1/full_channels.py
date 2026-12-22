#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Verification 14: a community whose 30 channels are all full, at a smaller scale.

A community at its limits, 5000 members in the space and in 30 channels, has 155,000
state events: three times what the event cache of the configuration baseline holds
(``event_cache_size: 100K``, of which Synapse uses half: 51,200 events). Filling it takes
150,000 joins, many hours on one core. What matters is how the state of all its rooms
compares with the caches, so this script fills the same community at a tenth of the size
(``--members 500``: 31 rooms, 15,500 state events), and the caches that hold room state
are made a tenth as large for the measurement.

``build`` makes the community on ``--server`` (hs2 by default, which leaves hs1 free for
something else): the space, 30 channels and every member, whom the module's reconciler
brings into each channel. It prints ``space`` and ``stamp`` for the second step.

``measure`` takes that community and measures, with the caches the server has now,

- messages in one channel, one after another: its state is in the cache;
- one message in each chat channel in turn, twice: every message meets a channel whose
  state was last read when all the others had their turn;
- new members, one after another: from joining the space to being in every channel;
- new members on the other server (``--remote``): their app joins the space and then one
  channel after another, each join through this server;

each as the time the client waits and as the CPU time of the server's Synapse and
PostgreSQL (``other_``: of the server the member is on), and at the end the memory of
Synapse. Restart the server with other caches and measure again. For the tenth-size
community, in ``server/deploy/dev/synapse/hs2.yaml`` (not to be committed)::

    event_cache_size: 10K          # the baseline's 100K
    caches:
      per_cache_factors:
        stateGroupMembersCache: 0.05   # Synapse's default is 0.5

Usage (the standard library is enough)::

    USIR_DEV_LIMITS=baseline tools/dev/env.sh up
    python3 tests/e2e/wp1/full_channels.py build --members 500 --out full.jsonl
    python3 tests/e2e/wp1/full_channels.py measure --space '!…' --stamp 1234 --out full.jsonl

Every record is a JSON line, on the standard output and in ``--out``. The accounts and
messages are made up.
"""

from __future__ import annotations

import argparse
import re
import statistics
import sys
import time
import urllib.parse
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import Any

from federation_burst import HS1, HS2, call, login
from resources import MIB, SERVICES, Recorder, container, psql, run, storage, synapse_rss

BASES = {"hs1": HS1, "hs2": HS2}
CHANNELS = "org.usir.community.channels"
#: the limit on the channels of one community (requirements, section on usage limits)
CHANNEL_COUNT = 30


def q(value: str) -> str:
    return urllib.parse.quote(value, safe="")


class Server:
    """One development server: requests, its database and the CPU time it has used."""

    def __init__(self, which: str) -> None:
        self.which = which
        self.name, self.base = BASES[which]
        self.synapse, self.db = (container(service) for service in SERVICES[which])

    def ok(self, method: str, path: str, token: str, body: Any = None) -> Any:
        """A request that has to succeed; waits out the rate limits."""
        while True:
            status, answer = call(self.base, method, path, body, token)
            if status == 200:
                return answer
            if status != 429:
                raise RuntimeError(f"{method} {path.split('?')[0][:40]}: {status} {answer}")
            time.sleep(max(int(answer.get("retry_after_ms", 1000)), 50) / 1000)

    def rows(self, query: str) -> list[list[str]]:
        return [line.split("|") for line in psql(self.db, query).splitlines()]

    def cpu(self) -> tuple[float, float]:
        """Seconds of CPU the containers of Synapse and PostgreSQL have used so far."""
        return cpu_seconds(self.synapse), cpu_seconds(self.db)


def cpu_seconds(cid: str) -> float:
    text = run(
        "docker",
        "exec",
        cid,
        "sh",
        "-c",
        # cgroup v1, else v2
        "cat /sys/fs/cgroup/cpuacct/cpuacct.usage 2>/dev/null || cat /sys/fs/cgroup/cpu.stat",
    )
    first = text.split()
    return int(first[0]) / 1e9 if first[0].isdigit() else int(first[1]) / 1e6


def channel_rooms(server: Server, space: str) -> dict[str, str]:
    """The channels of the community that have a room, from the reconciler's table."""
    return {
        key: room
        for key, room in server.rows(
            "SELECT channel_key, room_id FROM usir_community_channels"  # noqa: S608
            f" WHERE space_id = '{space}' AND room_id IS NOT NULL"
        )
    }


def joins(server: Server, rooms: list[str], user_id: str | None = None) -> int:
    """How many joined memberships those rooms have, of everyone or of one account."""
    listed = ", ".join(f"'{room}'" for room in rooms)
    query = (
        "SELECT count(*) FROM current_state_events WHERE type = 'm.room.member'"  # noqa: S608
        f" AND membership = 'join' AND room_id IN ({listed})"
    )
    if user_id is not None:
        query += f" AND state_key = '{user_id}'"
    return int(server.rows(query)[0][0])


def build(server: Server, record: Recorder, stamp: str, members: int) -> None:
    owner = login(server.base, f"fullowner{stamp}")
    space = server.ok(
        "POST",
        "/_usir/client/v1/communities",
        owner,
        {"v": 1, "name": "频道全满", "join_mode": "open"},
    )["space_id"]
    begin = time.monotonic()
    while len(channel_rooms(server, space)) < 3:  # the default channels
        time.sleep(0.5)
    path = f"/_matrix/client/v3/rooms/{q(space)}/state/{q(CHANNELS)}/"
    listing = server.ok("GET", path, owner)
    present = listing["channels"]
    extra = [
        {"key": f"f{i:02d}", "name": f"满员{i:02d}", "kind": "chat", "order": 100 + i}
        for i in range(CHANNEL_COUNT - len(present))
    ]
    server.ok("PUT", path, owner, {**listing, "channels": [*present, *extra]})
    while len(channel_rooms(server, space)) < CHANNEL_COUNT:
        time.sleep(0.5)
    rooms = [space, *channel_rooms(server, space).values()]
    record("build.channels", space=space, channels=len(rooms) - 1, s=since(begin))

    names = [f"full{stamp}x{i}" for i in range(members - 1)]
    begin = time.monotonic()
    with ThreadPoolExecutor(max_workers=8) as pool:
        tokens = list(pool.map(lambda name: login(server.base, name), names))
        record("build.logins", members=len(tokens), s=since(begin))
        begin, before = time.monotonic(), server.cpu()
        list(
            pool.map(
                lambda token: server.ok("POST", f"/_matrix/client/v3/join/{q(space)}", token),
                tokens,
            )
        )
    record("build.space_joined", members=members, s=since(begin))
    wanted = (members + 1) * len(rooms)  # and the service account
    noted = begin
    while (joined := joins(server, rooms)) < wanted:
        if time.monotonic() - noted > 60:
            noted = time.monotonic()
            record("build.progress", joined=joined, of=wanted, s=since(begin))
        time.sleep(5)
    after = server.cpu()
    record(
        "build.full",
        space=space,
        stamp=stamp,
        rooms=len(rooms),
        members=members,
        joins=joined,
        s=since(begin),
        synapse_cpu_s=round(after[0] - before[0], 1),
        db_cpu_s=round(after[1] - before[1], 1),
    )
    record("build.storage", **storage(server.which))


def since(begin: float) -> float:
    return round(time.monotonic() - begin, 2)


def send(server: Server, record: Recorder, name: str, senders: list[str], rooms: list[str]) -> None:
    """One message in each of ``rooms``, one after another."""
    before = server.cpu()
    took = []
    for i, room in enumerate(rooms):
        path = f"/_matrix/client/v3/rooms/{q(room)}/send/m.room.message/full{time.monotonic_ns()}"
        begin = time.monotonic()
        # The module lets an account send a burst of 10 messages: many senders.
        server.ok("PUT", path, senders[i % len(senders)], {"msgtype": "m.text", "body": "测量"})
        took.append((time.monotonic() - begin) * 1000)
    after = server.cpu()
    ordered = sorted(took)
    record(
        name,
        messages=len(rooms),
        median_ms=round(statistics.median(took), 1),
        p90_ms=round(ordered[min(int(len(ordered) * 0.9), len(ordered) - 1)], 1),
        synapse_cpu_ms=round((after[0] - before[0]) * 1000 / len(rooms), 1),
        db_cpu_ms=round((after[1] - before[1]) * 1000 / len(rooms), 1),
    )


def remote_newcomers(
    server: Server, record: Recorder, stamp: str, space: str, channels: list[str], count: int
) -> None:
    """New members on the other server, one after another. Before the first of them that
    server is in none of the rooms."""
    other = Server("hs1" if server.which == "hs2" else "hs2")

    def join(room: str, token: str) -> None:
        path = f"/_matrix/client/v3/join/{q(room)}?server_name={server.name}"
        other.ok("POST", path, token)

    for _ in range(count):
        name = f"fullremote{stamp}x{time.monotonic_ns()}"
        token = login(other.base, name)
        before = (*server.cpu(), *other.cpu())
        start = time.monotonic()
        join(space, token)
        # Until this server has heard of it, it refuses the member in every channel.
        while not joins(server, [space], f"@{name}:{other.name}"):
            time.sleep(0.1)
        took = []
        for room in channels:
            begin = time.monotonic()
            join(room, token)
            took.append(time.monotonic() - begin)
        total = since(start)
        used = [b - a for a, b in zip(before, (*server.cpu(), *other.cpu()), strict=True)]
        record(
            "measure.remote_newcomer",
            channels=len(took),
            s=total,
            channel_median_s=round(statistics.median(took), 2),
            channel_slowest_s=round(max(took), 2),
            synapse_cpu_s=round(used[0], 2),
            db_cpu_s=round(used[1], 2),
            other_synapse_cpu_s=round(used[2], 2),
            other_db_cpu_s=round(used[3], 2),
            other_synapse_rss_mib=round(synapse_rss(other.synapse) / MIB, 1),
        )


def measure(
    server: Server, record: Recorder, stamp: str, space: str, newcomers: int, remote: int
) -> None:
    channels = channel_rooms(server, space)
    rooms = [space, *channels.values()]
    members = joins(server, [space])
    listed = ", ".join(f"'{room}'" for room in rooms)
    counted = server.rows(
        f"SELECT count(*) FROM current_state_events WHERE room_id IN ({listed})"  # noqa: S608
    )
    state_events = int(counted[0][0])
    record("measure.community", rooms=len(rooms), members=members, state_events=state_events)
    senders = [
        login(server.base, f"full{stamp}x{i}")
        for i in range(20)
        if joins(server, [channels["general"]], f"@full{stamp}x{i}:{server.name}")
    ]
    owner = login(server.base, f"fullowner{stamp}")
    listing = server.ok("GET", f"/_matrix/client/v3/rooms/{q(space)}/state/{q(CHANNELS)}/", owner)
    # Members only write in chat channels: not in the announcements, for example.
    in_turn = [channels[c["key"]] for c in listing["channels"] if c["kind"] == "chat"]
    send(server, record, "measure.one_channel", senders, [channels["general"]] * 30)
    send(server, record, "measure.each_channel_first", senders, in_turn)
    send(server, record, "measure.each_channel_again", senders, in_turn)
    for _ in range(newcomers):
        name = f"fullnew{stamp}x{time.monotonic_ns()}"
        token = login(server.base, name)
        before = server.cpu()
        begin = time.monotonic()
        server.ok("POST", f"/_matrix/client/v3/join/{q(space)}", token)
        while joins(server, rooms, f"@{name}:{server.name}") < len(rooms):
            time.sleep(0.2)
        took = since(begin)
        after = server.cpu()
        record(
            "measure.newcomer",
            s=took,
            synapse_cpu_s=round(after[0] - before[0], 2),
            db_cpu_s=round(after[1] - before[1], 2),
        )
    remote_newcomers(server, record, stamp, space, rooms[1:], remote)
    record("measure.memory", synapse_rss_mib=round(synapse_rss(server.synapse) / MIB, 1))


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("step", choices=["build", "measure"])
    parser.add_argument("--server", choices=sorted(BASES), default="hs2")
    parser.add_argument("--members", type=int, default=500, help="build: with the owner")
    parser.add_argument("--space", help="measure: the space that build printed")
    parser.add_argument("--stamp", help="measure: the stamp that build printed")
    parser.add_argument("--newcomers", type=int, default=3, help="measure: on the same server")
    parser.add_argument("--remote", type=int, default=0, help="measure: on the other server")
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    if args.step == "measure" and not (args.space and args.stamp):
        parser.error("measure needs the --space and --stamp that build printed")
    # Both end up in queries.
    if args.space and not re.fullmatch(r"![A-Za-z0-9_:.-]+", args.space):
        parser.error("--space is not a room ID")
    if args.stamp and not re.fullmatch(r"[a-z0-9]+", args.stamp):
        parser.error("--stamp has only lower-case letters and digits")
    server = Server(args.server)
    record = Recorder(args.out)
    if args.step == "build":
        stamp = args.stamp or f"{time.time_ns() // 1_000_000 % 10**10}"
        build(server, record, stamp, args.members)
    else:
        measure(server, record, args.stamp, args.space, args.newcomers, args.remote)
    return 0


if __name__ == "__main__":
    sys.exit(main())
