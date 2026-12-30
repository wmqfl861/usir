# SPDX-License-Identifier: AGPL-3.0-only
"""Whether what is written here arrives at other servers (R10-11).

A private chat with somebody elsewhere needs it, and so does a community that people from
elsewhere are in. Once the network that this server is in lets it out nowhere, or its name
server has stopped, all of that waits, while everything between the people of this server
works as ever.

Synapse keeps account of it: in ``destinations``, since when it has not got through to a
server, when it tries again and which event was the last to arrive there, and in
``destination_rooms`` and ``device_federation_outbox`` what is for it. What it does not keep is
since when nothing has arrived. It takes a server that calls here for reachable, tries it at
once and counts anew, so behind a firewall that lets calls in but none out each would seem to
have failed only just now. That is noted down here (``NOTES``).

A server that does not answer is the business of its own operator. This one sees it on the
overview, for somebody may ask what became of their message. It is this one's once nothing
arrives anywhere any more: something waits that was written later than all that has, and for a
day no server gets any further. Then the operator is told (governance/condition.py). However
few wait, for a server may have to do with one other only: then nobody here can tell which of
the two it is, and the operator is told that as well.

While it is so, Synapse is to try all of them again every hour, and once more when the first
of them has got something. By itself it waits twice as long after each time that it did not
get through, up to a week, and what was written in the meantime would wait for as long after
the network is back.
"""

from __future__ import annotations

import json
import logging
from collections.abc import Awaitable, Callable
from dataclasses import asdict, dataclass
from typing import Any

from usir_synapse.common.migrations import DatabaseRunner

logger = logging.getLogger(__name__)

DAY_MS = 24 * 60 * 60 * 1000
FAILING_MS = DAY_MS
#: Seen again at the next hourly look, it was not one event that nobody has got just then.
AGAIN_MS = 30 * 60 * 1000
#: The overview has room for so many, those first that failed last.
SHOWN = 20
#: And so many are tried again at once.
RETRIED = 100
#: In ``usir_governance_meta``. ``servers``: by name, since when nothing has arrived there, the
#: last event that did, and the first message that waits for a device there, if one does.
#: ``still``, while nothing arrives anywhere: how far all of them are together, and when that
#: was seen first and last. ``again``: whether it has ended without all of them having been
#: tried once more.
NOTES = "reach"


@dataclass(frozen=True)
class Waiting:
    """A server that something waits for."""

    server_name: str
    #: Since when nothing has arrived there.
    since_ts: int
    #: When Synapse tries it again by itself.
    next_ts: int


@dataclass(frozen=True)
class Others:
    """How it goes with all of them."""

    #: Of when the last event is that has arrived at any.
    arrived_ts: int | None = None
    #: Those first that failed last.
    waiting: tuple[Waiting, ...] = ()
    #: Since when nothing has arrived at any, though something is there for one.
    cut_off_ts: int | None = None
    #: Whether to try all of them again by now: it has been so for a while, or was until now.
    again: bool = False

    @property
    def due_ts(self) -> int | None:
        """From when on the operator has to do something about it, if nothing arrives until
        then."""
        return self.cut_off_ts + FAILING_MS if self.cut_off_ts is not None else None

    def as_json(self) -> dict[str, Any]:
        """``OtherServers`` of admin-governance.yaml."""
        body: dict[str, Any] = {
            "waiting": [asdict(server) for server in self.waiting[:SHOWN]],
            "more": len(self.waiting[SHOWN:]),
        }
        if self.arrived_ts is not None:
            body["arrived_ts"] = self.arrived_ts
        return body


class Reach:
    def __init__(
        self,
        db: DatabaseRunner,
        clock_ms: Callable[[], int],
        is_blocked: Callable[[str], bool],
        retry: Callable[[str], Awaitable[bool]],
    ) -> None:
        """``is_blocked``: the servers that this one has nothing to do with. ``retry``: has
        Synapse try one again at once; False where it does already."""
        self._db = db
        self._clock_ms = clock_ms
        self._is_blocked = is_blocked
        self._retry = retry

    async def look(self) -> Others | None:
        """None where nothing was ever for another server, or nobody can tell now."""
        try:
            others: Others | None = await self._db.run_db_interaction(
                "usir_governance_reach", _look_txn, self._clock_ms(), self._is_blocked
            )
        except Exception as e:
            logger.warning("cannot tell whether other servers are reached: %s", type(e).__name__)
            return None
        return others

    async def retry(self) -> int:
        """Has Synapse try those again now for which something waits. How many it would have
        tried later."""
        others = await self.look() or Others()
        tried = sum([await self._retry(server.server_name) for server in others.waiting[:RETRIED]])
        if others.again:
            await self._db.run_db_interaction("usir_governance_reach_tried", _tried_txn)
        return tried


#: The servers that something waits for, with the first event and the first message that do.
_WAITING = """
SELECT destination, failure_ts, next_ts, latest, event, message FROM (
    SELECT destination, failure_ts, retry_last_ts + retry_interval AS next_ts,
        last_successful_stream_ordering AS latest,
        (SELECT MIN(stream_ordering) FROM destination_rooms
            WHERE destination_rooms.destination = destinations.destination
            AND stream_ordering > COALESCE(last_successful_stream_ordering, 0)) AS event,
        (SELECT MIN(stream_id) FROM device_federation_outbox
            WHERE device_federation_outbox.destination = destinations.destination) AS message
    FROM destinations
) AS servers WHERE event IS NOT NULL OR message IS NOT NULL
"""


def _look_txn(txn: Any, now: int, is_blocked: Callable[[str], bool]) -> Others | None:
    txn.execute(
        "SELECT COUNT(*), MAX(last_successful_stream_ordering),"
        " COALESCE(SUM(last_successful_stream_ordering), 0) FROM destinations"
    )
    known, arrived, progress = txn.fetchone()
    if not known:
        return None
    notes = _notes_txn(txn)
    before, servers = notes.get("servers", {}), {}
    waiting, stuck = [], False
    txn.execute(_WAITING)
    for name, failed_ts, next_ts, latest, event, message in txn.fetchall():
        if is_blocked(name):
            continue
        times = [failed_ts] if failed_ts else []
        since_ts, last, first = before.get(name, (None, None, None))
        if since_ts is not None and last == latest and first in (None, message):
            times.append(since_ts)
        if not times:
            continue  # it is on its way
        since_ts = min(*times, now)
        servers[name] = [since_ts, latest, message]
        waiting.append(Waiting(name, since_ts, max(next_ts or now, now)))
        stuck = stuck or (event is not None and event > (arrived or 0))
    still, again = notes.get("still"), notes.get("again", False)
    if still is not None and not (stuck and still[0] == int(progress)):
        still, again = None, again or _for_a_while(still)
    if stuck:
        still = [int(progress), min(still[1], now) if still is not None else now, now]
    after = {"servers": servers, "still": still, "again": again}
    if after != notes:
        _note_txn(txn, after)
    waiting.sort(key=lambda server: (-server.since_ts, server.server_name))
    return Others(
        _received_ts(txn, arrived),
        tuple(waiting),
        still[1] if still is not None else None,
        again or (still is not None and _for_a_while(still)),
    )


def _for_a_while(still: list[int]) -> bool:
    _, first_ts, last_ts = still
    return last_ts - first_ts >= AGAIN_MS


def _notes_txn(txn: Any) -> dict[str, Any]:
    txn.execute("SELECT value FROM usir_governance_meta WHERE name = ?", (NOTES,))
    row = txn.fetchone()
    return json.loads(row[0]) if row is not None else {}


def _note_txn(txn: Any, notes: dict[str, Any]) -> None:
    txn.execute(
        "INSERT INTO usir_governance_meta (name, value) VALUES (?, ?)"
        " ON CONFLICT (name) DO UPDATE SET value = excluded.value",
        (NOTES, json.dumps(notes)),
    )


def _tried_txn(txn: Any) -> None:
    _note_txn(txn, _notes_txn(txn) | {"again": False})


def _received_ts(txn: Any, arrived: int | None) -> int | None:
    """Of when the event is, or the last one before it, should it be deleted by now."""
    if arrived is None:
        return None
    txn.execute(
        "SELECT received_ts FROM events WHERE stream_ordering <= ?"
        " ORDER BY stream_ordering DESC LIMIT 1",
        (arrived,),
    )
    row = txn.fetchone()
    return row[0] if row is not None else None
