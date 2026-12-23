# SPDX-License-Identifier: AGPL-3.0-only
"""What came due in the history of a room, and having Synapse delete it.

Synapse deletes the history of a room up to a depth: every message goes that lies less
deep, however old it is. An event says itself how deep it lies, one deeper than what it
follows, so whoever runs a server that takes part in the room can claim any depth. Synapse
1.167 does not check that, and builds on it:

- After an event as deep as can be, all later ones are as deep as that, on every server.
  No purge gets to them any more.
- After an event less deep than the one it follows, so are all later ones. They would go
  days early, with the older messages that they are less deep than.
- An event that Synapse keeps out of the history, because its sender may not write or
  because it is expired (``guard``), has a depth as well. Synapse's admin API purges up to
  the last event before a time, also when it is one of those.

So the purge goes up to the first event of the history, in the order of depth, that is not
due yet, and never deletes what is not due (``purge``). What came due and lies deeper is
where it is because of a server that lied, or of one that was cut off for a while and wrote
on from where it was. Those messages lose their content one by one (``strip``), as Synapse
does it for messages with an expiry of their own. Who wrote when stays, until a purge gets
there. Not taking such events in the first place would be worse: it cannot be told from
other events which came first, so a server that sends one to some servers and not to others
could have them refuse each other's messages.

An event is due by the time this server got it, as for Synapse's own retention jobs, and one
that was fetched later from the past (backfilled) by the time it was sent (``sent_ms``). Those
are in no order of time, so for the ones that no purge gets to each has to be looked at
(``strip_fetched``). The last event of a room stays, and so does all room state (a limitation
the requirements state).

None of this is part of the module API: pinned together with Synapse
(requirements-dev.txt).
"""

from __future__ import annotations

from typing import Any

from synapse.api.constants import MAX_DEPTH, Direction
from synapse.module_api import ModuleApi
from synapse.storage.databases.main.events_worker import EventRedactBehaviour
from synapse.types import RoomStreamToken

#: Events looked at in one go.
PAGE = 200
#: Later than every event.
LATEST = 2**63 - 1
#: Answers of ``_arrived_since`` that are kept: more than there can be different times in a
#: round, one for each number of days that a community may choose.
TIMES = 500


def sent_ms(event: Any) -> int:
    """When an event was sent, as far as this server can tell: its own server says when, and
    could name a time years ahead. No later than it got here, anyway."""
    here = event.internal_metadata.received_ts
    claimed = int(event.origin_server_ts)
    return claimed if here is None else min(claimed, int(here))


class History:
    def __init__(self, api: ModuleApi) -> None:
        self._api = api
        self._arrived: dict[int, int] = {}
        #: Rooms where no purge gets to some of the messages: up to which event, in the
        #: order of arrival, those that came due have no content any more.
        self._stripped: dict[str, int] = {}

    @property
    def _store(self) -> Any:
        return self._api._hs.get_datastores().main

    async def _arrived_since(self, ts: int) -> int:
        """Where the events that came since ``ts`` begin, in the order of arrival."""
        if ts not in self._arrived:
            if len(self._arrived) >= TIMES:
                self._arrived.clear()
            self._arrived[ts] = await self._store.find_first_stream_ordering_after_ts(ts)
        return self._arrived[ts]

    async def purge(self, room_id: str, before: int) -> str | None:
        """Have Synapse purge what is older than ``before``. The answer is the ID of the
        purge, or None when it would delete nothing."""
        cut = await self._cut(room_id, before)
        if cut is None:
            return None
        purge_id = await self._api._hs.get_pagination_handler().start_purge_history(
            room_id, f"t{cut}-0", delete_local_events=True
        )
        return str(purge_id)

    async def _cut(self, room_id: str, before: int) -> int | None:
        """How deep the first event of the history lies that is not older than ``before``;
        None if nothing older lies less deep. At most where the history ends: the next
        event follows on that, so Synapse purges no further."""
        ends = await self._store.get_forward_extremities_for_room(room_id)
        cut = max((depth for _, _, depth, _ in ends), default=MAX_DEPTH)
        since = await self._arrived_since(before)
        oldest: int | None = None
        place = RoomStreamToken(topological=-1, stream=0)
        end = RoomStreamToken(topological=cut - 1, stream=LATEST)
        more = True
        while more:
            rows, place, more = await self._store.db_pool.runInteraction(
                "usir_retention_cut",
                self._store._paginate_room_events_by_topological_ordering_txn,
                room_id,
                place,
                end,
                Direction.FORWARDS,
                PAGE,
            )
            fetched = await self._sent([row.event_id for row in rows if row.stream_ordering < 0])
            due, others = [], []
            for row in rows:
                if row.stream_ordering < 0:  # fetched later, from the past
                    old = fetched.get(row.event_id, 0) < before
                else:
                    old = row.stream_ordering < since
                (due if old else others).append(row)
            if due and oldest is None:
                oldest = due[0].topological_ordering
            # Nearly always the first one is in the history. Looked at one by one, a flood of
            # messages from someone who may not write would cost a query each.
            for some in (others[:1], others[1:]):
                here = await self._in_history([row.event_id for row in some])
                first = next((row for row in some if row.event_id in here), None)
                if first is not None:
                    cut, more = first.topological_ordering, False
                    break
        return cut if oldest is not None and oldest < cut else None

    async def _sent(self, event_ids: list[str]) -> dict[str, int]:
        """When the events were sent, without those that Synapse rejected."""
        events = await self._events(event_ids)
        return {event_id: sent_ms(event) for event_id, event in events.items()}

    async def _in_history(self, event_ids: list[str]) -> set[str]:
        """Those that Synapse neither rejected nor keeps out of the history."""
        events = await self._events(event_ids)
        return {e for e, event in events.items() if not event.internal_metadata.is_soft_failed()}

    async def _events(self, event_ids: list[str]) -> dict[str, Any]:
        if not event_ids:
            return {}
        as_is = EventRedactBehaviour.as_is
        return dict(await self._store.get_events(event_ids, redact_behaviour=as_is))

    async def strip(self, room_id: str, before: int) -> int:
        """Delete the content of the messages older than ``before`` that a purge left here.
        The answer is how many there were."""
        place = RoomStreamToken(stream=self._stripped.get(room_id, 0))
        end = RoomStreamToken(stream=await self._arrived_since(before) - 1)
        stripped, more = 0, True
        last: str | None = None
        while more:
            events, place, more = await self._arrivals(room_id, place, end)
            for event in events:
                if event.is_state() or not event.content:
                    continue
                if last is None:
                    last = await self._last(room_id)
                if event.event_id == last:
                    return stripped  # the next round finds it again
                await self._store.expire_event(event.event_id)
                stripped += 1
            if stripped:
                self._stripped[room_id] = place.stream
        return stripped

    async def strip_fetched(self, room_id: str, before: int) -> int:
        """The same for the messages that were fetched later. It loads every one that is still
        here, also those that are not due: for the round that asks about every room."""
        place, end = RoomStreamToken(stream=-LATEST), RoomStreamToken(stream=-1)
        stripped, more = 0, True
        while more:
            events, place, more = await self._arrivals(room_id, place, end)
            for event in events:
                if not event.is_state() and event.content and sent_ms(event) < before:
                    await self._store.expire_event(event.event_id)
                    stripped += 1
        return stripped

    async def _arrivals(
        self, room_id: str, after: RoomStreamToken, until: RoomStreamToken
    ) -> tuple[list[Any], RoomStreamToken, bool]:
        """Up to a page of events in the order in which they came, where to go on, and
        whether there are more. Below zero are those that were fetched later."""
        events, place, more = await self._store.paginate_room_events_by_stream_ordering(
            room_id=room_id,
            from_key=after,
            to_key=until,
            direction=Direction.FORWARDS,
            limit=PAGE,
        )
        return events, place, more

    async def _last(self, room_id: str) -> str:
        """The event that came last into the history of the room."""
        ends = await self._store.get_forward_extremities_for_room(room_id)
        return str(max(ends, key=lambda end: end[3] or 0)[0]) if ends else ""
