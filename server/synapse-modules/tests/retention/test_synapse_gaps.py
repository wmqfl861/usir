# SPDX-License-Identifier: AGPL-3.0-only
"""A server was away, and then deletes old messages before anybody reads what it missed
(``retention/gaps.py``): on two real servers, with everything else that has a part in this."""

from __future__ import annotations

import sqlite3
from contextlib import closing
from pathlib import Path

import pytest
from two_synapses import HS1, HS2, Server, servers
from wp2_synapse import User, create, login, module_errors, q, wait_for

pytestmark = pytest.mark.integration

V3 = "/_matrix/client/v3"
#: More than a server asks for by itself: that is the ten before the one that it is sent.
MISSED = 25
#: Longer ago than any community keeps its messages.
LONG_MS = 400 * 86_400_000
TUNABLES = {"retention.interval_s": 5, "common.messages_per_minute": 0}


def comes_in(user: User, room_id: str) -> None:
    status, answer = user.call("POST", f"{V3}/join/{q(room_id)}?server_name={HS1}", {})
    assert status == 200, answer
    # This is answered once their server has all of the room.
    assert user.call("GET", f"{V3}/rooms/{q(room_id)}/members")[0] == 200


def writes(user: User, room_id: str, text: str, count: int) -> list[str]:
    """Returns the IDs of the messages."""
    sent = []
    for n in range(count):
        status, answer = user.send_text(room_id, f"{text} {n}")
        assert status == 200, answer
        sent.append(str(answer["event_id"]))
    return sent


def reads_all(user: User, room_id: str) -> list[str]:
    """The messages that somebody finds who pages back to the beginning, the latest first."""
    found, start = [], ""
    while True:
        status, page = user.call("GET", f"{V3}/rooms/{q(room_id)}/messages?dir=b&limit=50{start}")
        assert status == 200, page
        found += [e["event_id"] for e in page["chunk"] if e["type"] == "m.room.message"]
        if "end" not in page:
            return found
        start = f"&from={q(page['end'])}"


def here(server: Server, event_ids: list[str]) -> int:
    """How many of these the server has."""
    sql = f"SELECT count(*) FROM events WHERE event_id IN ({', '.join('?' * len(event_ids))})"  # noqa: S608
    with closing(sqlite3.connect(server.api.database, timeout=30)) as db:
        return int(db.execute(sql, event_ids).fetchone()[0])


def was_long_ago(server: Server, event_id: str) -> None:
    """Everything that the server, which is off, got up to this event."""
    sql = (
        "UPDATE events SET received_ts = received_ts - ?"
        " WHERE stream_ordering <= (SELECT stream_ordering FROM events WHERE event_id = ?)"
    )
    with closing(sqlite3.connect(server.api.database)) as db, db:
        db.execute(sql, (LONG_MS, event_id))


def test_what_a_server_missed_still_comes_after_it_deleted_what_is_old(tmp_path: Path) -> None:
    """In one channel there are recent messages from before it was away, in the other one all of
    those are old, and no server has them any more."""
    with servers(tmp_path, HS1, HS2, **TUNABLES) as (one, other):
        ann, bob = login(one.api, "ann"), login(other.api, "bob")
        rooms = []
        for _ in range(2):
            space_id, channels = create(ann)
            for room_id in (space_id, channels["general"]):
                comes_in(bob, room_id)
            rooms.append(channels["general"])
        old = [writes(ann, room_id, "很久以前", 3) for room_id in rooms]
        recent = [writes(ann, rooms[0], "不久以前", 3), []]
        for sent in (*old, recent[0]):
            wait_for("the messages to arrive", lambda sent=sent: here(other, sent) == 3 or None)

        other.stop()
        missed = [writes(ann, room_id, "他的服务器关着", MISSED) for room_id in rooms]
        one.stop()  # which is then sent only the latest of each room
        for server in (one, other):
            was_long_ago(server, old[1][-1])
            server.start()
        for sent in missed:
            wait_for("the latest one", lambda sent=sent: here(other, sent[-1:]) or None)
        for server in (one, other):
            wait_for(
                "the old ones to be deleted",
                lambda server=server: here(server, old[0] + old[1]) == 0 or None,
            )
        assert max(here(other, sent) for sent in missed) < MISSED  # nobody has read them yet

        for room_id, before, sent in zip(rooms, recent, missed, strict=True):
            assert reads_all(bob, room_id) == [*reversed(before + sent)]
        assert [module_errors(server.api) for server in (one, other)] == [[], []]
