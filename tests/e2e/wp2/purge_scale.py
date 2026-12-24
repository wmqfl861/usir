# SPDX-License-Identifier: AGPL-3.0-only
"""Measurement for verification report 06: how long the module's purge rounds take on
the two development servers, the 5000-member community of report 04 included.

    python3 purge_scale.py --out purge.jsonl          # compress days, read three rounds
    python3 purge_scale.py --keep --out purge.jsonl   # leave the compressed days set

Days are compressed to one second (``retention.day_ms``) and the round runs every five
seconds, so the first round after the restart purges everything older than 90 seconds
in chat channels and 3 seconds in other rooms: for the big community, every join of
its 5000 members lies before the cut. That round asks Synapse about every room, the later
ones only about those where something came due. The rounds' numbers come from the module's
own log line. Every measurement is printed as one JSON line and appended to ``--out``.
"""

from __future__ import annotations

import argparse
import json
import re
import time
from pathlib import Path
from typing import Any

from harness import HS1, HS2, Homeserver, compose, set_tunables, sql

COMPRESSED = {"retention.day_ms": 1000, "retention.interval_s": 5}
ROUND_RE = re.compile(
    r"purge round over (?P<rooms>\d+) rooms took (?P<took_ms>\d+) ms, the slowest"
    r" (?P<slowest_ms>\d+) ms, (?P<heavy>\d+) rooms of a second or more (?P<heavy_ms>\d+) ms"
    r" together: (?P<purged>\d+) purged, (?P<empty>\d+) with nothing to purge,"
    r" (?P<quiet>\d+) with nothing due, (?P<kept>\d+) kept, (?P<deleted>\d+) copies deleted,"
    r" (?P<left>\d+) deleted that nobody here was in any more, (?P<failed>\d+) failed;"
    r" (?P<stripped>\d+) messages that no purge gets to lost their content;"
    r" (?P<refused>\d+) expired events"
)
OUT: Path | None = None


def record(name: str, **values: Any) -> None:
    line = json.dumps({"name": name, **values}, ensure_ascii=False)
    print(line, flush=True)
    if OUT is not None:
        with OUT.open("a", encoding="utf-8") as fh:
            fh.write(line + "\n")


def big_rooms(server: Homeserver) -> list[dict[str, Any]]:
    """Rooms with more than 1000 joined members: their kind, members and events."""
    rows = sql(
        server,
        "SELECT s.room_id, s.joined_members,"
        " (SELECT count(*) FROM events e WHERE e.room_id = s.room_id),"
        " (SELECT count(*) FROM events e WHERE e.room_id = s.room_id AND NOT e.outlier),"
        " (SELECT j.json::json->'content'->>'kind' FROM current_state_events c"
        "  JOIN event_json j ON j.event_id = c.event_id"
        "  WHERE c.room_id = s.room_id AND c.type = 'org.usir.channel')"
        " FROM room_stats_current s WHERE s.joined_members > 1000 ORDER BY s.room_id",
    )
    rooms = []
    for line in rows.splitlines():
        room_id, members, events, in_timeline, kind = line.split("|")
        rooms.append(
            {
                "room": room_id[:8],
                "kind": kind or "space",
                "members": int(members),
                "events": int(events),
                "not_outliers": int(in_timeline),
            }
        )
    return rooms


def rounds(server: Homeserver, since: str, count: int, timeout_s: float) -> list[dict[str, int]]:
    deadline = time.monotonic() + timeout_s
    while True:
        logs = compose("logs", "--no-color", "--since", since, server.service).stdout
        found = [{k: int(v) for k, v in m.groupdict().items()} for m in ROUND_RE.finditer(logs)]
        if len(found) >= count or time.monotonic() > deadline:
            return found
        time.sleep(2)


def measure(server: Homeserver, keep: bool) -> None:
    rooms = int(sql(server, "SELECT count(*) FROM rooms"))
    events = int(sql(server, "SELECT count(*) FROM events"))
    record("before", server=server.name, rooms=rooms, events=events, big=big_rooms(server))
    since = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
    set_tunables(server, COMPRESSED)
    found = rounds(server, since, 3, timeout_s=1800)
    for i, numbers in enumerate(found[:3]):
        record("round", server=server.name, round=i + 1, **numbers)
    events = int(sql(server, "SELECT count(*) FROM events"))
    record("after", server=server.name, events=events, big=big_rooms(server))
    if not keep:
        set_tunables(server, dict.fromkeys(COMPRESSED))


def main() -> None:
    global OUT
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--out", type=Path)
    parser.add_argument("--keep", action="store_true", help="leave the compressed days set")
    parser.add_argument("--server", choices=["hs1", "hs2", "both"], default="both")
    args = parser.parse_args()
    OUT = args.out
    servers = {"hs1": [HS1], "hs2": [HS2], "both": [HS1, HS2]}[args.server]
    for server in servers:
        measure(server, args.keep)


if __name__ == "__main__":
    main()
