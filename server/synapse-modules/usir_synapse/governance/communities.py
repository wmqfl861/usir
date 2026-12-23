# SPDX-License-Identifier: AGPL-3.0-only
"""Closing a community created on this server (admin-governance.yaml, ``closeCommunity``).

``POST /communities/{space_id}/closure`` fires ``hooks.close_community`` and answers once
the community is marked dissolved. WP2's reconciler does the rest in the background: has
the directory delist it, takes the right to write in its channels from everyone, removes
the members and stops rebuilding it; the channels are deleted minutes later, the space
some days later. It cannot be undone. Which rooms are this server's communities comes from
``ctx.rooms`` (WP2's classifier answers for the spaces its reconciler keeps, so for a
closed one until everybody is out). A space this server knows that was created by an
account of another server answers ``USIR_GOVERNANCE_NOT_LOCAL``: it can only be blocked
here. Anything else, a channel, a private chat or a room this server does not know, is
``USIR_COMMUNITY_NOT_FOUND``. The closure goes to the governance log.
"""

from __future__ import annotations

import re
from collections.abc import Mapping
from typing import TYPE_CHECKING, Any

from usir_synapse.common.error_codes import USIR_COMMUNITY_NOT_FOUND, USIR_GOVERNANCE_NOT_LOCAL
from usir_synapse.common.errors import UsirError
from usir_synapse.common.rooms import RoomKind
from usir_synapse.common.router import Access, Call, Group
from usir_synapse.governance.admin import OWNER, actor, invalid, note_of
from usir_synapse.governance.guard import CREATE, server_of

if TYPE_CHECKING:
    from synapse.module_api import ModuleApi

    from usir_synapse.common.hooks import Hooks
    from usir_synapse.common.rooms import RoomKinds
    from usir_synapse.common.router import Router
    from usir_synapse.governance.actions import ActionLog

#: ``RoomId`` of contracts/http/common.yaml.
ROOM_ID_RE = re.compile(r"![A-Za-z0-9._~+/=:-]+")
SPACE_TYPE = "m.space"


def valid_room_id(room_id: str) -> bool:
    return len(room_id) <= 255 and ROOM_ID_RE.fullmatch(room_id) is not None


class CommunitiesAdmin:
    def __init__(self, api: ModuleApi, rooms: RoomKinds, hooks: Hooks, log: ActionLog) -> None:
        self._api = api
        self._rooms = rooms
        self._hooks = hooks
        self._log = log

    def register(self, router: Router) -> None:
        router.add(
            Group.ADMIN,
            "POST",
            "/communities/{space_id}/closure",
            self.close,
            access=Access.ADMIN,
            owner=OWNER,
        )

    async def close(self, call: Call) -> tuple[int, dict[str, Any]]:
        who = actor(call)
        space_id = call.params["space_id"]
        if not valid_room_id(space_id):
            raise invalid("space_id")
        note = note_of(call)
        kind = await self._rooms.classify(space_id)
        if kind.kind is not RoomKind.SPACE:
            if await self._space_of_another_server(space_id):
                raise UsirError(USIR_GOVERNANCE_NOT_LOCAL)
            raise UsirError(USIR_COMMUNITY_NOT_FOUND)
        await self._hooks.close_community(space_id)
        await self._log.record(who, "community.close", space_id, note)
        return 200, {"v": 1}

    async def _space_of_another_server(self, room_id: str) -> bool:
        """A space this server has, created by an account of another server."""
        state = await self._api.get_room_state(room_id, [(CREATE, "")])
        create = state.get((CREATE, ""))
        if create is None:
            return False
        # Synapse's event content is an immutable mapping, not a dict.
        content = create.content if isinstance(create.content, Mapping) else {}
        creator = server_of(str(create.sender))
        return content.get("type") == SPACE_TYPE and creator != self._api.server_name
