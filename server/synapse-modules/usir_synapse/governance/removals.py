# SPDX-License-Identifier: AGPL-3.0-only
"""After a block: the blocked server's users are removed from this server's communities.

A block keeps out what their server sends. While they are members, though, this server
goes on sending them what its own users write, and it does not hear of it when they
leave (docs/adr/0004-server-blocking.md). So the sweep (``sweep``) has the service
account remove them: from a community's space everyone who is in it, invited to it or
waiting for an answer to an application, and then from its channels.

- It is a removal, not a ban. Nobody is brought back when the entry is taken off the
  list; they can join again themselves, on the terms the community has for everyone.
- The owner of a community is always on its own server. An admin on the blocked server
  is removed like everyone else but stays on the owner's list of admins, as when an
  admin leaves: who joins again has the role again unless the owner took it away.
- WP2's reconciler keeps the channels in line with the space, but it takes what the
  service account does for its own work and would only find these removals in its next
  full pass, up to half an hour later. The messages are in the channels, so they are
  done here too, right after the space. What fails there is left to that pass; what
  fails in the space, to the next sweep.

The event in the space says that it undoes a join because of the block (``causes``), so
the app can tell the user why. Who was only invited or waiting has no join to undo:
without a cause apps show it as done by the server's operator. The events in the channels
name the one in the space, as the reconciler's do.
"""

from __future__ import annotations

import logging
from collections.abc import Callable, Iterable
from dataclasses import dataclass
from typing import TYPE_CHECKING, Any

from usir_synapse.common.error_codes import USIR_GOVERNANCE_SERVER_BLOCKED
from usir_synapse.common.rooms import RoomKind
from usir_synapse.governance.causes import because_of, undoing
from usir_synapse.governance.guard import ENTERING, MEMBER, server_of

if TYPE_CHECKING:
    from synapse.module_api import ModuleApi

    from usir_synapse.common.rooms import RoomKinds

logger = logging.getLogger(__name__)

SPACE_CHILD = "m.space.child"


@dataclass
class RemovalResult:
    #: How often a user was removed from a community, its channels not counted.
    removed: int = 0
    #: Removals that did not work, in a space or in a channel.
    failed: int = 0


class Removals:
    def __init__(
        self,
        api: ModuleApi,
        rooms: RoomKinds,
        service_user_id: str,
        is_blocked: Callable[[str], bool],
    ) -> None:
        self._api = api
        self._rooms = rooms
        self._service_user_id = service_user_id
        self._is_blocked = is_blocked

    async def run(self, room_id: str) -> RemovalResult:
        """``room_id``: a room the service account created. Only a community's space is
        looked at; its channels are found through it."""
        result = RemovalResult()
        if (await self._rooms.classify(room_id)).kind is not RoomKind.SPACE:
            return result
        causes: dict[str, str] = {}
        for user_id, member in (await self._members(room_id, [None])).items():
            if not self._is_blocked(server_of(user_id)):
                continue
            cause = {}
            if member.content.get("membership") == "join":
                cause = undoing(str(member.event_id), USIR_GOVERNANCE_SERVER_BLOCKED)
            event_id = await self._remove(room_id, user_id, member, cause, result)
            if event_id is not None:
                result.removed += 1
                causes[user_id] = event_id
        if not causes:
            return result
        for channel in await self._channels(room_id):
            for user_id, member in (await self._members(channel, causes)).items():
                await self._remove(channel, user_id, member, because_of(causes[user_id]), result)
        return result

    async def _members(self, room_id: str, users: Iterable[str | None]) -> dict[str, Any]:
        """The member events of those who are in the room, invited to it or knocking."""
        state = await self._api.get_room_state(room_id, [(MEMBER, user) for user in users])
        return {
            user_id: event
            for (_, user_id), event in state.items()
            if event.content.get("membership") in ENTERING
        }

    async def _channels(self, space_id: str) -> list[str]:
        """What the space lists as its channels, as far as they are this community's."""
        state = await self._api.get_room_state(space_id, [(SPACE_CHILD, None)])
        return [
            room_id
            for _, room_id in state
            if (await self._rooms.classify(room_id)).space_id == space_id
        ]

    async def _remove(
        self,
        room_id: str,
        user_id: str,
        member: Any,
        content: dict[str, Any],
        result: RemovalResult,
    ) -> str | None:
        """The ID of the event that removed the user, None if there is none."""
        # Name and picture as the room has them. Synapse would ask the blocked server for
        # what is missing here, and wait for its answer.
        profile = {key: member.content.get(key) for key in ("displayname", "avatar_url")}
        try:
            # Not "leave": that would end a ban if one came in between. A kick is refused.
            event = await self._api.update_room_membership(
                self._service_user_id, user_id, room_id, "kick", {**profile, **content}
            )
            return str(event.event_id)
        except Exception as e:
            if user_id not in await self._members(room_id, [user_id]):
                return None  # left or was banned meanwhile
            result.failed += 1
            logger.warning(
                "could not remove a blocked server's user from a community (%s)", type(e).__name__
            )
            return None
