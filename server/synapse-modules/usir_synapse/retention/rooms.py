# SPDX-License-Identifier: AGPL-3.0-only
"""The retention of one room on this server: its kind (``common.rooms``) and, for a
chat channel, the days it states, kept for a while in memory.

Called for every purge and for every event of another server that is older than a day
(``guard``), so a channel's ``m.room.retention`` is read once per ``CACHE_MS``. A
change of the community's retention reaches the purge after that long at most.
"""

from __future__ import annotations

from collections import OrderedDict
from collections.abc import Callable, Iterable, Mapping
from typing import Any, Protocol

from usir_synapse.common.rooms import RoomClass, RoomKind, RoomKinds
from usir_synapse.retention.policy import CREATE, RETENTION, Days, community_days, keep_ms

CACHE_MS = 600_000
#: Channels whose stated days are remembered at most; the oldest entries go first.
CACHE_SIZE = 50_000


class _Api(Protocol):
    async def get_room_state(
        self, room_id: str, event_filter: Iterable[tuple[str, str | None]] | None = None
    ) -> Mapping[tuple[str, str], Any]: ...


class RoomPolicies:
    def __init__(
        self,
        api: _Api,
        kinds: RoomKinds,
        days: Callable[[], Days],
        clock_ms: Callable[[], int],
    ) -> None:
        self._api = api
        self._kinds = kinds
        self._days = days
        self._clock_ms = clock_ms
        #: Channel room ID -> (valid until, stated days).
        self._stated: OrderedDict[str, tuple[int, int | None]] = OrderedDict()

    def days(self) -> Days:
        return self._days()

    async def classify(self, room_id: str) -> RoomClass:
        """The kind of a room here, a copy of another server's room included."""
        return await self._kinds.classify(room_id, remote=True)

    async def keep_ms(self, room_id: str) -> tuple[RoomClass, int | None]:
        """The room's kind and how long its messages stay here (None: not by time)."""
        room = await self.classify(room_id)
        stated = await self._stated_days(room_id) if room.kind is RoomKind.CHAT else None
        return room, keep_ms(room.kind, stated, self._days())

    async def _stated_days(self, room_id: str) -> int | None:
        now = self._clock_ms()
        cached = self._stated.get(room_id)
        if cached is not None and cached[0] > now:
            return cached[1]
        state = await self._api.get_room_state(room_id, [(CREATE, ""), (RETENTION, "")])
        stated = community_days(state)
        self._stated[room_id] = (now + CACHE_MS, stated)
        self._stated.move_to_end(room_id)
        while len(self._stated) > CACHE_SIZE:
            self._stated.popitem(last=False)
        return stated

    def forget(self, room_id: str) -> None:
        self._stated.pop(room_id, None)
