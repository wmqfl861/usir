# SPDX-License-Identifier: AGPL-3.0-only
"""Reads a page of a room's history, and tells where something is missing (``older_messages``).

A server that was away for an hour or more is not sent all that it missed. It gets the latest
message of each room, asks for the ten before that, and leaves a gap. What is in the gap it gets
from another server once somebody pages back there. In two ways a phone does not hear of that:

* It asks for what one of its syncs left out: from there back to the token of the sync before,
  which is a place in the order in which this server got its messages. What fills a gap Synapse
  takes for history from before all others. So nothing of it comes after that token, the page is
  empty, and the phone takes that for all there is. Here such a message counts as having come
  where its gap is (``_came_late``), and is on the page (``_between``).
* Synapse asks the other server before it answers only if it finds too few messages for the page,
  or none for some depth on it. If there is a page full of messages from before the gap, or if
  this server's own people went on writing while it was cut off from the others, it finds enough.
  It asks afterwards, and the phone has gone on by then. ``_missing`` tells where a page has such
  a hole.

What came late is found by going back from the gap, from each message to those that it names. The
way ends at one that this server has rejected, since Synapse does not keep what such a message
names, and at an invitation that this server signed before the phone's last sync.

Not part of the module API: it reads tables of Synapse, pinned together with Synapse 1.167.1.
``tests/common/test_missed_messages.py`` runs Synapse's own queries next to these.
"""

from __future__ import annotations

from collections import defaultdict
from collections.abc import Awaitable, Callable
from dataclasses import dataclass
from typing import Any

from synapse.types import RoomStreamToken

#: Where a message is in a room: how deep, and among those the place in the stream.
Place = tuple[int, int]
#: What Synapse gives for a page: the messages, the latest first, where the next one begins, and
#: whether there are more.
Page = tuple[list[Any], RoomStreamToken, bool]

LAST = 2**63 - 1

#: What came late since a place in the stream, each with a message that names it as one of those
#: before it. What comes as history has a place below zero. The way goes on through an invitation
#: that this server got by itself, before the messages around it: that kept its place from then,
#: and ``ex_outlier_stream`` has the one it would have got with them.
CAME_LATE = """
    WITH RECURSIVE path(event_id) AS (
        SELECT event.event_id
        FROM timeline_gaps AS gap
        INNER JOIN events AS event ON event.stream_ordering = gap.stream_ordering
        WHERE gap.room_id = ? AND gap.stream_ordering > ?
        UNION
        SELECT event.event_id
        FROM timeline_gaps AS gap
        INNER JOIN ex_outlier_stream AS event ON event.event_stream_ordering = gap.stream_ordering
        WHERE gap.room_id = ? AND gap.stream_ordering > ?
        UNION
        SELECT event.event_id
        FROM path
        INNER JOIN event_edges AS edge ON edge.event_id = path.event_id
        INNER JOIN events AS event ON event.event_id = edge.prev_event_id
        WHERE event.room_id = ? AND NOT event.outlier AND (
            event.stream_ordering < 0
            OR (event.type = 'm.room.member' AND event.stream_ordering > ?)
        )
    )
    SELECT event.event_id, event.topological_ordering, event.stream_ordering,
        newer.event_id, newer.stream_ordering
    FROM path
    INNER JOIN events AS event ON event.event_id = path.event_id
    INNER JOIN event_edges AS edge ON edge.prev_event_id = path.event_id
    INNER JOIN events AS newer ON newer.event_id = edge.event_id
    WHERE event.stream_ordering < 0 AND NOT newer.outlier
"""

#: What is not here, each with a message that names it as one of those before it.
MISSING = """
    SELECT missing.event_id,
        newer.event_id, newer.topological_ordering, newer.stream_ordering
    FROM event_backward_extremities AS missing
    INNER JOIN event_edges AS edge ON edge.prev_event_id = missing.event_id
    INNER JOIN events AS newer ON newer.event_id = edge.event_id
    WHERE missing.room_id = ? AND newer.room_id = missing.room_id AND NOT newer.outlier
        AND newer.topological_ordering BETWEEN ? AND ?
"""


@dataclass(frozen=True)
class Late:
    """A message that came late."""

    place: Place
    #: The place in the stream of what came after the gap that it was in.
    came: int


@dataclass(frozen=True)
class Hole:
    """Where something is missing: right before the messages of this depth."""

    depth: int
    #: The event IDs that these name, and that are not here.
    names: frozenset[str]


class MissedMessages:
    def __init__(self, store: Any) -> None:
        self._store = store
        self._read: Callable[..., Awaitable[Page]] = (
            store.paginate_room_events_by_topological_ordering
        )

    async def page(
        self,
        *,
        room_id: str,
        from_key: RoomStreamToken,
        to_key: RoomStreamToken | None = None,
        limit: int,
        **asked: Any,
    ) -> tuple[Page, list[Hole]]:
        """The page that begins at ``from_key`` and goes back, as far as this server has it, and
        where something is missing there, the latest first."""
        asked.update(room_id=room_id, limit=limit)
        if to_key is None or to_key.topological is not None:
            late, since = {}, None
            page = await self._read(from_key=from_key, to_key=to_key, **asked)
        else:
            late, since = await self._came_late(room_id, to_key.stream), to_key.stream
            page = await self._between(late, from_key=from_key, to_key=to_key, **asked)
        _, end, more = page
        reached = end if more else to_key
        down_to = reached.topological if reached and reached.topological else 0
        return page, await self._missing(room_id, from_key, since, late, down_to)

    async def holes(self, room_id: str, down_to: int) -> list[Hole]:
        """Where something is missing in a room, from its latest message back to this depth."""
        return await self._missing(room_id, RoomStreamToken(stream=LAST), None, {}, down_to)

    async def _came_late(self, room_id: str, since: int) -> dict[str, Late]:
        """What has filled gaps that this server got after ``since``, by event ID."""

        def txn(txn: Any) -> list[tuple[str, int, int, str, int]]:
            txn.execute(CAME_LATE, (room_id, since) * 3)
            return txn.fetchall()  # type: ignore[no-any-return]

        rows = await self._store.db_pool.runInteraction("usir_came_late", txn)
        places = {event_id: (depth, stream) for event_id, depth, stream, _, _ in rows}
        before = defaultdict(list)
        named: list[tuple[int, str]] = []
        for event_id, _, _, newer, stream in rows:
            if newer in places:
                before[newer].append(event_id)
            else:
                named.append((stream, event_id))
        # Several can name the same one; it was missing since the first of them came.
        late: dict[str, Late] = {}
        for came, event_id in sorted(named):
            todo = [event_id]
            while todo:
                event_id = todo.pop()
                if event_id not in late:
                    late[event_id] = Late(places[event_id], came)
                    todo += before[event_id]
        return {event_id: one for event_id, one in late.items() if one.came > since}

    async def _between(
        self,
        late: dict[str, Late],
        *,
        from_key: RoomStreamToken,
        to_key: RoomStreamToken,
        limit: int,
        **asked: Any,
    ) -> Page:
        """The page that Synapse reads, together with those of ``late`` that belong on it."""
        start = from_key
        if from_key.topological is not None and from_key.stream <= to_key.stream:
            # The page before ended with a message that came late. Synapse takes that for a place
            # before ``to_key``, where nothing is left. None that came after it is as deep.
            start = RoomStreamToken(topological=from_key.topological - 1, stream=LAST)
        events, end, more = await self._read(from_key=start, to_key=to_key, limit=limit, **asked)
        found = sorted(
            ((one.place, event_id) for event_id, one in late.items() if _is_before(one, from_key)),
            reverse=True,
        )
        if not found:
            return events, end, more
        ends = [end.as_historical_tuple()] if end.topological is not None else []
        full = ends if more else []
        if len(found) > limit:
            found = found[:limit]
            full = [*full, _before(found[-1][0])]
        ends.append(_before(found[-1][0]))
        others = await self._store.get_events_as_list(
            [event_id for _, event_id in found], get_prev_content=True
        )
        page = sorted([*events, *others], key=place_of, reverse=True)
        if full:
            page = [event for event in page if place_of(event) > max(full)]
        if len(page) > limit:
            return page[:limit], _token(_before(place_of(page[limit - 1]))), True
        return page, _token(max(full) if full else min(ends)), bool(full)

    async def _missing(
        self,
        room_id: str,
        from_key: RoomStreamToken,
        since: int | None,
        late: dict[str, Late],
        down_to: int,
    ) -> list[Hole]:
        """Where something is missing, from ``from_key`` back to the depth ``down_to``. With
        ``since``, only what this server missed after that place in the stream counts."""
        depth, stream = LAST, LAST
        if from_key.topological is None:
            stream = from_key.stream + 1  # the gap is right before what came with it
        else:
            depth = from_key.topological

        def txn(txn: Any) -> list[tuple[str, str, int, int]]:
            txn.execute(MISSING, (room_id, down_to, depth))
            return txn.fetchall()  # type: ignore[no-any-return]

        holes = defaultdict(set)
        rows = await self._store.db_pool.runInteraction("usir_missing", txn)
        for name, event_id, at, came in rows:
            if event_id in late:
                came = late[event_id].came
            if (since is None or since < came) and came <= stream:
                holes[at].add(name)
        return [Hole(at, frozenset(holes[at])) for at in sorted(holes, reverse=True)]


def place_of(event: Any) -> Place:
    return event.depth, event.internal_metadata.stream_ordering


def cut(page: Page, hole: Hole) -> Page:
    """As much of ``page`` as is later than the hole."""
    events = [event for event in page[0] if event.depth >= hole.depth]
    return events, _token(_before(place_of(events[-1]))) if events else page[1], True


def _is_before(one: Late, from_key: RoomStreamToken) -> bool:
    """Whether a page that begins at ``from_key`` has it, or one of those after that."""
    if from_key.topological is None:
        return one.came <= from_key.stream + 1  # the gap is right before what came with it
    return one.place <= from_key.as_historical_tuple()


def _before(place: Place) -> Place:
    return place[0], place[1] - 1


def _token(place: Place) -> RoomStreamToken:
    return RoomStreamToken(topological=place[0], stream=place[1])
