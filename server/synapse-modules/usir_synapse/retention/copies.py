# SPDX-License-Identifier: AGPL-3.0-only
"""Copies of other servers' communities, written down while their state is there.

When a community is dissolved on its server, this server deletes its copy of every
room of the community (``purger``). By then the copies can usually not be told from
any other room any more: the community's server removes every member before it
deletes its rooms, and Synapse drops the current state of a room as soon as no user of
this server is in it. So what the deletion needs is written down beforehand (``store``):

- which community a copy belongs to: by every purge round, and when a user of this
  server is removed from the room by another server;
- that a community was dissolved, when its marker arrives from the community's server.

Both come from ``check_event_for_spam`` (``guard``), which Synapse runs on every event
it receives over federation before it stores the event: the room's state is still the
one before the removal. That is also before Synapse checks the event against the
room's rules, so a marker only counts when its sender is in the space and may write it
by the space's power levels.

Only dissolution deletes copies. A community that the users of this server merely
left keeps its copy here like any room Synapse was in: its messages go by time like
those of other rooms (the copy can no longer be classified), and the files its users
posted to it stay, as group files stay until the community deletes them.
"""

from __future__ import annotations

import logging
from collections.abc import Callable, Iterable, Mapping
from typing import Any, Protocol

from usir_synapse.common.rooms import RoomKind
from usir_synapse.retention.policy import COMMUNITY_KINDS
from usir_synapse.retention.store import Store

logger = logging.getLogger(__name__)

CREATE = "m.room.create"
MEMBER = "m.room.member"
POWER_LEVELS = "m.room.power_levels"
DISSOLVED = "org.usir.community.dissolved"
#: Memberships that take a user out of a room.
REMOVED = frozenset({"leave", "ban"})


class _Api(Protocol):
    async def get_room_state(
        self, room_id: str, event_filter: Iterable[tuple[str, str | None]] | None = None
    ) -> Mapping[tuple[str, str], Any]: ...


class _Kinds(Protocol):
    async def classify(self, room_id: str, *, remote: bool = False) -> Any: ...


def server_of(user_id: str) -> str:
    return user_id.split(":", 1)[1] if ":" in user_id else ""


def may_write(state: Mapping[tuple[str, str], Any], sender: str, event_type: str) -> bool:
    """Whether the sender may write a state event of this type, by the room's power
    levels; the room's creators (room version 12) may write anything."""
    create = state.get((CREATE, ""))
    if create is None:
        return False
    creators = {str(create.sender), *map(str, create.content.get("additional_creators", []))}
    if sender in creators:
        return True
    levels = state.get((POWER_LEVELS, ""))
    content = levels.content if levels is not None else {}
    try:
        users = content.get("users", {})
        level = int(users.get(sender, content.get("users_default", 0)))
        needed = int(content.get("events", {}).get(event_type, content.get("state_default", 50)))
    except (AttributeError, TypeError, ValueError):
        return False
    return level >= needed


class Copies:
    def __init__(
        self,
        api: _Api,
        kinds: _Kinds,
        store: Store,
        server_name: str,
        clock_ms: Callable[[], int],
    ) -> None:
        self._api = api
        self._kinds = kinds
        self._store = store
        self._server = server_name
        self._clock_ms = clock_ms

    async def seen(self, event: Any) -> None:
        """A state event is about to be stored: write down what the purge round will
        need once the room's state is gone. Never raises."""
        try:
            if event.type == MEMBER:
                target = str(event.state_key)
                membership = event.content.get("membership")
                if server_of(target) == self._server and membership in REMOVED:
                    await self.note(str(event.room_id))
            elif event.type == DISSOLVED and event.state_key == "":
                await self._dissolution(str(event.room_id), str(event.sender))
        except Exception as e:  # the event goes on regardless
            logger.warning("could not write down a copy of a community (%s)", type(e).__name__)

    async def note(self, room_id: str) -> str | None:
        """Write the room down if it is a copy of another server's community room;
        returns its space."""
        state = await self._api.get_room_state(room_id, [(CREATE, "")])
        create = state.get((CREATE, ""))
        if create is None or server_of(str(create.sender)) == self._server:
            return None
        room = await self._kinds.classify(room_id, remote=True)
        if room is None or room.kind not in COMMUNITY_KINDS or room.space_id is None:
            return None
        await self._store.add_copy(room_id, room.space_id, self._clock_ms())
        return str(room.space_id)

    async def _dissolution(self, space_id: str, sender: str) -> None:
        state = await self._api.get_room_state(
            space_id, [(CREATE, ""), (POWER_LEVELS, ""), (MEMBER, sender)]
        )
        create = state.get((CREATE, ""))
        if create is None or server_of(str(create.sender)) == self._server:
            return  # this server's own communities are the reconciler's
        room = await self._kinds.classify(space_id, remote=True)
        if room is None or room.kind is not RoomKind.SPACE:
            return
        member = state.get((MEMBER, sender))
        if member is None or member.content.get("membership") != "join":
            return
        if not may_write(state, sender, DISSOLVED):
            return
        now = self._clock_ms()
        await self._store.add_copy(space_id, space_id, now)
        await self._store.add_dissolved(space_id, now)
