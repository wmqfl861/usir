# SPDX-License-Identifier: AGPL-3.0-only
"""In which hours each room got events, so that a purge round leaves alone the rooms where
nothing came due since the last one.

Asking Synapse to purge a room costs it about 40 ms, whether or not there is anything to
delete, and most rooms, private chats above all, get no message for days. With tens of
thousands of them a round every hour would keep Synapse busy for much of that hour.

``note`` is called for every event Synapse is about to store that passes the spam check
(``guard``): one row for each room and hour, and only the first event of an hour goes to
the database. A room is due once the start of an hour it has a row for lies before its cut,
which is never later than the first of those events. The rows of an hour go when the room
was purged up to a cut well after it: Synapse goes by the time it stored an event, a little
after ``note``.

Some events never come by here: this server's own joins and leaves, and what Synapse stored
while the module was switched off. So the first round after a start and one round a day ask
about every room (``Retention.round``). A room can also be due for another reason
(``again``): its purge failed, or it got an expired event back from another server.
"""

from __future__ import annotations

import logging
from collections.abc import Callable, Container

from usir_synapse.retention.store import Store

logger = logging.getLogger(__name__)

HOUR_MS = 3_600_000
#: An hour's rows stay until the cut is this much after its start.
SETTLED_HOURS = 2


class Hours:
    def __init__(self, store: Store, clock_ms: Callable[[], int]) -> None:
        self._store = store
        self._clock_ms = clock_ms
        self._hour = 0
        #: Rooms already written down for ``_hour``.
        self._noted: set[str] = set()
        #: The oldest hour written down for each room, as the round found it.
        self._oldest: dict[str, int] = {}
        #: Rooms the running round asks about in any case, and those for the next one.
        self._asked: set[str] = set()
        self._again: set[str] = set()

    async def note(self, room_id: str) -> None:
        """An event of the room is about to be stored. Never raises."""
        hour = self._clock_ms() // HOUR_MS
        if hour != self._hour:
            self._hour = hour
            self._noted = set()
        if room_id in self._noted:
            return
        try:
            await self._store.add_hour(room_id, hour)
        except Exception as e:  # the event goes on regardless; the daily round covers it
            logger.warning("could not write down the hour of an event (%s)", type(e).__name__)
            return
        if hour == self._hour:
            self._noted.add(room_id)

    def again(self, room_id: str) -> None:
        """The next round asks about this room in any case."""
        self._again.add(room_id)

    async def load(self) -> None:
        """A round begins."""
        self._oldest = await self._store.oldest_hours()
        self._asked, self._again = self._again, set()

    def due(self, room_id: str, before_ms: int) -> bool:
        """Whether the room may have events older than the cut."""
        oldest = self._oldest.get(room_id)
        return room_id in self._asked or (oldest is not None and oldest * HOUR_MS < before_ms)

    async def purged(self, room_id: str, before_ms: int) -> None:
        """The room has no events older than the cut any more."""
        settled = before_ms // HOUR_MS - SETTLED_HOURS
        oldest = self._oldest.get(room_id)
        if oldest is not None and oldest <= settled:
            await self._store.forget_hours([room_id], settled)

    async def forget_others(self, room_ids: Container[str]) -> None:
        """Forget every room but these. What was written down today stays: a new room may
        not be in the list the round went by."""
        yesterday = self._clock_ms() // HOUR_MS - 24
        await self._store.forget_hours(
            (r for r, hour in self._oldest.items() if hour <= yesterday and r not in room_ids),
            yesterday,
        )
