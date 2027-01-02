# SPDX-License-Identifier: AGPL-3.0-only
"""Servers whose first users come in at the same moment hear of each other.

Whoever joins a room that their server is not in yet comes in through the community's server.
That gives theirs a template of the join, which follows what was the latest in the room, and
stores the join when it comes back signed. Then it answers with the state of the room before
the join, and the newcomer's server takes the room in.

What is written in the meantime does not reach that server. Somebody else who joins just before
follows the same events as the newcomer, and is not in the answer. Synapse sees that, and adds
an event that follows both. But it sends it before it answers, when the newcomer's server does
not know the room yet and has no use for it; so goes whatever else is written in that moment.
The server hears of all this from the next event that it gets: it asks for what came before it.

In a chat that is the next message. But in a space there is nothing but the members and the
settings, and the next change of them can be days away. Until then the newcomer misses somebody
in the list of members, and in an encrypted community the other one cannot read what the
newcomer writes, because the app gives the keys only to the members of the space.

So a moment after such a join the newcomer's server gets the latest event of the room again, and
once more later, in case it was slow. If the history has more than one end, the service account
first adds an event that follows them all (``matrix.JOINT``). No app is shown it.

Somebody may also be taken out again in that moment: an admin bans them, or the community is full
(``joins``). That is the last thing that is sent to their server, and when it gets it, it has no
use for it either. The user would stay in the community there, and nobody would get what they
write. So their server gets the removal again in the same way (``removals`` answers what it asks
about it).
"""

from __future__ import annotations

from collections.abc import Awaitable, Callable
from functools import partial

from usir_synapse.community.crossings import MEMBER, JoinsUnderWay
from usir_synapse.community.matrix import Rooms, join_ends
from usir_synapse.community.remote import server_of

#: How long after the join the newcomer's server gets the latest event. It usually knows the room
#: within a second, and a busy one within half a minute.
LOOKS_MS = (2_000, 30_000)
OUT = frozenset({"leave", "ban"})

Later = Callable[[str, int, Callable[[], Awaitable[None]]], None]


class Introductions:
    def __init__(
        self, rooms: Rooms, joins: JoinsUnderWay, *, service_user_id: str, later: Later
    ) -> None:
        self._rooms = rooms
        self._joins = joins
        self._service = service_user_id
        self._later = later

    def joined(self, room_id: str, user_id: str, event_id: str) -> None:
        """Somebody is in a room of a community of this server now (``on_new_event``)."""
        if not self._joins.end(room_id, user_id):
            return  # made by this server, or by one that was in the room already
        for wait_ms in LOOKS_MS:
            tell = partial(self._tell, user_id, room_id, event_id)
            self._later(f"community_introduction_{event_id}_{wait_ms}", wait_ms, tell)

    async def _tell(self, user_id: str, room_id: str, join_id: str) -> None:
        server_name = server_of(user_id)
        if server_name in await self._rooms.servers_in(room_id):
            ends = await self._rooms.ends(room_id, self._rooms.last_stored() + 1)
            if ends in ([], [join_id]):
                return  # nothing came in the meantime, and nothing since
            latest = await join_ends(self._rooms, self._service, room_id, ends)
        else:
            removal = await self._removal(room_id, user_id, join_id)
            if removal is None:
                return  # they left, or were invited again, which has to stay
            latest = removal
        await self._rooms.send_again(server_name, latest)

    async def _removal(self, room_id: str, user_id: str, join_id: str) -> str | None:
        """What took them out again. If they were removed and then banned it is the removal:
        their server cannot take the ban without it."""
        key = (MEMBER, user_id)
        join = (await self._rooms.events([join_id]))[join_id]
        change = (await self._rooms.state(room_id, [key])).get(key)
        removal = None
        while (
            change is not None
            and change.membership in OUT
            and server_of(change.sender) != server_of(user_id)
            and (removal is None or change.stored > join.stored)
        ):
            removal = change.event_id
            before = change.replaced
            change = (await self._rooms.events([before])).get(before) if before else None
        return removal
