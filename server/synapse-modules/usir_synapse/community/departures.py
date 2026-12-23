# SPDX-License-Identifier: AGPL-3.0-only
"""Who is out of another server's community leaves its channels as well.

The community's server takes people out of the channels once they left the space or were
removed from it (``plan``). A user of this server stays in a channel if that does not arrive:

- this server was down for longer than the channel keeps its messages. Those from before the
  removal are deleted by then, and Synapse takes no event without the ones before it
  (docs/verification/04-community-consistency.md, finding 19);
- the community's server is down, maybe for good.

Nobody gets what they write there. And if they ever come back to the community, the channel
stays dead for them: they are in it here already, so joining it again does nothing.

So this server has them leave the channels that they are still in ``GRACE_MS`` after they are
out of the space. A restart in between loses that; the community's server still does its part.
"""

from __future__ import annotations

import logging
from collections.abc import Awaitable, Callable
from dataclasses import dataclass

from usir_synapse.common.rooms import RoomClass
from usir_synapse.community import events as ev
from usir_synapse.community import plan
from usir_synapse.community.matrix import ActionFailed, Rooms

logger = logging.getLogger(__name__)

#: How long the community's server has for it. It needs seconds, in a community of thousands
#: as well.
GRACE_MS = 60_000

Later = Callable[[str, int, Callable[[], Awaitable[None]]], None]


@dataclass(frozen=True)
class _Departure:
    due_ms: int
    #: What took them out of the space.
    event_id: str


class Departures:
    def __init__(
        self,
        rooms: Rooms,
        classify: Callable[[str], Awaitable[RoomClass | None]],
        *,
        clock_ms: Callable[[], int],
        later: Later,
    ) -> None:
        """``classify``: what a room of a community on another server is (``remote``)."""
        self._rooms = rooms
        self._classify = classify
        self._clock_ms = clock_ms
        self._later = later
        #: By space and user.
        self._gone: dict[tuple[str, str], _Departure] = {}
        self._working = False

    def out(self, space_id: str, user_id: str, event_id: str) -> None:
        """A user of this server is no longer in the space of a community on another one."""
        self._gone[(space_id, user_id)] = _Departure(self._clock_ms() + GRACE_MS, event_id)
        self._plan()

    def _plan(self) -> None:
        if self._gone and not self._working:
            first = min(departure.due_ms for departure in self._gone.values())
            self._later("community_departures", max(0, first - self._clock_ms()), self._work)

    async def _work(self) -> None:
        self._working = True
        try:
            now = self._clock_ms()
            for key in [key for key, departure in self._gone.items() if departure.due_ms <= now]:
                departure = self._gone.pop(key)
                try:
                    await self._leave_channels(*key, departure.event_id)
                except Exception:
                    logger.exception("could not see to the channels of a community someone left")
        finally:
            self._working = False
            self._plan()

    async def _leave_channels(self, space_id: str, user_id: str, event_id: str) -> None:
        member = (await self._rooms.state(space_id, [(plan.MEMBER, user_id)])).values()
        if any(event.content.get("membership") == "join" for event in member):
            return  # they are back
        left = 0
        for room_id in sorted(await self._rooms.rooms_of(user_id)):
            room = await self._classify(room_id)
            if room is None or room.space_id != space_id:
                continue
            content = {ev.CAUSE_FIELD: ev.cause(event_id)}
            try:
                await self._rooms.set_membership(user_id, user_id, room_id, "leave", content)
            except ActionFailed as e:
                logger.warning("a channel of a community someone left keeps them: %s", e)
            else:
                left += 1
        if left:
            logger.info("someone who is out of a community elsewhere left %d channels of it", left)
