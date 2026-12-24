# SPDX-License-Identifier: AGPL-3.0-only
"""Rooms that nobody of this server is in any more: private chats that were deleted, and
requests for one that were declined or taken back.

Their messages go by time like all others. The rest of a room Synapse keeps for good, and
that tells who had a chat with whom, from when until when. So the whole room goes
``LEFT_DAYS`` after the last user of this server got out of it. Until then it is of use:

- By the room this server knows a report of what somebody did in there, or in a request, from
  one that was made up (``governance``). Nobody is to get out of a report by leaving, also not
  when the other one takes some weeks.
- If the server of whoever is still in the room was off, Synapse tells it that the user left
  when it is back, but only while the room is here. Without that they would go on writing to
  someone who gets nothing of it.
- A phone that was off learns from it how the chat ended. One that was off for longer finds
  the room gone, and takes that for the end (``GET /joined_rooms``).

The rooms of communities stay (``copies``). So does what became of an application to one, but
for the answer in it (``community.knocks``), or of an invitation there: a phone learns from
nothing else that it was refused.

Not part of the module API: pinned together with Synapse (requirements-dev.txt).
"""

from __future__ import annotations

import enum
from collections.abc import Awaitable, Callable, Iterable, Mapping
from typing import Any

from synapse.module_api import ModuleApi

CREATE = "m.room.create"
LEFT_DAYS = 90
#: Memberships of those who are out of a room.
OUT = frozenset({"leave", "ban"})
#: What the server of a room says about it with an invitation, or to someone who applies.
SAID = ("invite_room_state", "knock_room_state")


class Verdict(enum.Enum):
    #: It is of a community, or nobody of this server was ever in it.
    STAYS = enum.auto()
    #: Somebody of this server is in it or invited, or was so until lately.
    WAITS = enum.auto()
    GOES = enum.auto()


def localpart_of(user_id: str) -> str:
    return user_id[1:].split(":", 1)[0]


class LeftRooms:
    def __init__(
        self,
        api: ModuleApi,
        service_localpart: str,
        *,
        creator_of: Callable[[str], Awaitable[str]],
        day_ms: Callable[[], int],
        clock_ms: Callable[[], int],
    ) -> None:
        self._api = api
        self._service_localpart = service_localpart
        self._creator_of = creator_of
        self._day_ms = day_ms
        self._clock_ms = clock_ms

    @property
    def _store(self) -> Any:
        return self._api._hs.get_datastores().main

    async def verdict(self, room_id: str) -> Verdict:
        members = dict(await self._store.get_local_users_related_to_room(room_id))
        if not members or await self._of_community(room_id, members):
            return Verdict.STAYS
        if not OUT.issuperset(members.values()):
            return Verdict.WAITS
        since = await self._last_left(room_id, members)
        due = self._clock_ms() - since >= LEFT_DAYS * self._day_ms()
        return Verdict.GOES if due else Verdict.WAITS

    async def _of_community(self, room_id: str, user_ids: Iterable[str]) -> bool:
        """Every U社 server names its service account alike, and nobody else can be that."""
        creator = await self._creator_of(room_id) or await self._said_creator(room_id, user_ids)
        return localpart_of(creator) == self._service_localpart

    async def _said_creator(self, room_id: str, user_ids: Iterable[str]) -> str:
        """Who created a room that nobody of this server was in, by what its server said."""
        for user_id in user_ids:
            ids = await self._store.get_membership_event_ids_for_user(user_id, room_id)
            for event in (await self._store.get_events(ids)).values():
                for entry in (entry for name in SAID for entry in event.unsigned.get(name) or ()):
                    if isinstance(entry, Mapping) and entry.get("type") == CREATE:
                        return str(entry.get("sender"))
        return ""

    async def _last_left(self, room_id: str, user_ids: Iterable[str]) -> int:
        """When the last of these users got out of the room, by the clock of this server."""
        membership_of = self._store.get_local_current_membership_for_user_in_room
        ids = [(await membership_of(user_id, room_id))[1] for user_id in user_ids]
        events = (await self._store.get_events(ids)).values()
        return max(int(event.internal_metadata.received_ts) for event in events)
