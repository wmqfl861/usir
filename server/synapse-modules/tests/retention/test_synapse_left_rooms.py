# SPDX-License-Identifier: AGPL-3.0-only
"""Rooms that nobody of this server is in any more, inside a real Synapse: nothing is left of
them, in none of its tables. Synapse is pinned (requirements-dev.txt): a table that a later
version adds would show up here."""

from __future__ import annotations

import sqlite3
from contextlib import closing
from dataclasses import replace
from pathlib import Path
from typing import Any

import pytest
from wp2_synapse import Synapse, User, login, module_errors, q, running, wait_for

from usir_synapse.retention.left import LEFT_DAYS
from usir_synapse.retention.policy import DAY_MS

pytestmark = pytest.mark.integration

#: Says for a day still in which hours something happened in a room, by its ID and nothing else.
HOURS = "usir_retention_hours"
TUNABLES = {
    "retention.interval_s": 5,
    "common.messages_per_minute": 0,
}


def ask(user: User, other: User) -> str:
    """A request for a private chat."""
    megolm = {"algorithm": "m.megolm.v1.aes-sha2"}
    template = {
        "preset": "trusted_private_chat",
        "is_direct": True,
        "invite": [other.user_id],
        "room_version": "12",
        "initial_state": [
            {"type": "m.room.encryption", "state_key": "", "content": megolm},
            {"type": "org.usir.dm", "state_key": "", "content": {"v": 1}},
        ],
    }
    status, body = user.call("POST", "/_matrix/client/v3/createRoom", template)
    assert status == 200, body
    return str(body["room_id"])


def act(user: User, room_id: str, action: str) -> tuple[int, Any]:
    return user.call("POST", f"/_matrix/client/v3/rooms/{q(room_id)}/{action}", {})


def sync(user: User, since: str = "") -> dict[str, Any]:
    query = f"&since={since}" if since else ""
    status, body = user.call("GET", f"/_matrix/client/v3/sync?timeout=0{query}")
    assert status == 200, body
    answer: dict[str, Any] = body
    return answer


def tables_with(database: Path, *texts: str) -> set[str]:
    """The tables in which one row says all of that."""
    found = set()
    with closing(sqlite3.connect(database, timeout=30)) as db:
        tables = db.execute("SELECT name FROM sqlite_master WHERE type = 'table'").fetchall()
        for (table,) in tables:
            for row in db.execute(f'SELECT * FROM "{table}"'):  # noqa: S608 - its own names
                if all(any(text in str(cell) for cell in row) for text in texts):
                    found.add(table)
    return found


def pass_days(database: Path, days: int, *room_ids: str) -> None:
    """What happened in these rooms was so many days earlier."""
    with closing(sqlite3.connect(database, timeout=30)) as db, db:
        db.executemany(
            "UPDATE events SET received_ts = received_ts - ? WHERE room_id = ?",
            [(days * DAY_MS, room_id) for room_id in room_ids],
        )


def rounds(synapse: Synapse) -> int:
    text = synapse.log.read_text(encoding="utf-8", errors="replace")
    return text.count("purge round over")


def test_nothing_tells_any_more_who_had_a_chat_with_whom(tmp_path: Path) -> None:
    with running(tmp_path, tunables=TUNABLES) as synapse:
        ann, bob, cat, dan, eve, fay = (
            login(synapse, name) for name in ("ann", "bob", "cat", "dan", "eve", "fay")
        )
        deleted, declined, lately = ask(ann, bob), ask(ann, cat), ask(ann, fay)
        kept, unanswered = ask(ann, dan), ask(ann, eve)
        for user, room_id in ((bob, deleted), (dan, kept)):
            assert act(user, room_id, "join")[0] == 200
            status, sent = ann.send_text(room_id, "hello")
            assert status == 200, sent
            assert act(user, room_id, f"receipt/m.read/{q(sent['event_id'])}")[0] == 200
        since = sync(bob)["next_batch"]
        for room_id in (deleted, declined, lately, kept, unanswered):
            assert act(ann, room_id, "leave") == (200, {})
        for user, room_id in ((bob, deleted), (cat, declined), (fay, lately)):
            assert act(user, room_id, "leave") == (200, {})
        for room_id, other in ((deleted, bob), (declined, cat)):
            assert {"events", "room_memberships"} <= tables_with(synapse.database, room_id)
            assert tables_with(synapse.database, ann.user_id, other.user_id)
        assert set(sync(bob, since)["rooms"]["leave"]) == {deleted}
    pass_days(synapse.database, LEFT_DAYS, deleted, declined, kept, unanswered)
    # The first round after a start looks for such rooms, and then one a day.
    before = rounds(synapse)
    with running(tmp_path, tunables=TUNABLES) as synapse:
        wait_for("the first round", lambda: rounds(synapse) > before or None)
        assert not module_errors(synapse)
        # What a phone goes by that was off all the time.
        bob = replace(bob, synapse=synapse)
        assert "leave" not in sync(bob, since).get("rooms", {})
        assert bob.joined_rooms() == set()
        for action in ("join", "leave"):
            assert act(bob, deleted, action)[0] == 404
    for room_id, other in ((deleted, bob), (declined, cat)):
        assert tables_with(synapse.database, room_id) <= {HOURS}
        assert tables_with(synapse.database, ann.user_id, other.user_id) == set()
    # The last one left just now, somebody is still in there or has not answered yet.
    for room_id, other in ((lately, fay), (kept, dan), (unanswered, eve)):
        assert {"events", "room_memberships"} <= tables_with(synapse.database, room_id)
        assert tables_with(synapse.database, ann.user_id, other.user_id)
