# SPDX-License-Identifier: AGPL-3.0-only
"""Which community an ID stands for, and which ones an account owns (admin-governance.yaml,
``getCommunity`` and ``listOwnedCommunities``).

An operator who handles a report, or is about to close or block a community, has an ID
that says nothing about it. This says what this server knows, from its copy of the space:
the name and the description, the owner, the server it is on, how many are in it, and
whether it is being closed or blocked already. An operator has all of that on their server
as it is (docs/privacy/points.md); next to the button it keeps them from closing the wrong
one. Who suspended an account finds its communities the same way: they have to be closed
before it can be deactivated. Neither the governance log nor ours hears of it.

There is an answer only for the space of a community: one of this server, a dissolved one
too for the days that its space stays, or one of another server that somebody from here is
in. What is said of that one is the word of its server. For anything else, a channel, a
private chat or a room this server does not know, it is ``USIR_COMMUNITY_NOT_FOUND``, the
same for all of them: that a private chat exists is not to be learned here.
"""

from __future__ import annotations

from collections.abc import Callable, Collection, Mapping
from typing import TYPE_CHECKING, Any, Protocol

from usir_synapse.common.error_codes import USIR_COMMUNITY_NOT_FOUND, USIR_GOVERNANCE_NOT_LOCAL
from usir_synapse.common.errors import UsirError
from usir_synapse.common.rooms import RoomKind
from usir_synapse.common.router import Access, Call, Group
from usir_synapse.governance.accounts import USER_ID_RE
from usir_synapse.governance.admin import OWNER, invalid
from usir_synapse.governance.communities import (
    DISSOLVED,
    FROZEN,
    NAME,
    SPACE_TYPE,
    is_frozen,
    name_of,
    valid_room_id,
)
from usir_synapse.governance.guard import CREATE, localpart_of, server_of
from usir_synapse.governance.reports import LISTING, SETTINGS, is_listed
from usir_synapse.governance.texts import to_store

if TYPE_CHECKING:
    from synapse.module_api import ModuleApi

    from usir_synapse.common.rooms import RoomKinds
    from usir_synapse.common.router import Router

ROUTE = "/communities/{space_id}"
OWNED_ROUTE = "/accounts/{user_id}/communities"
TOPIC = "m.room.topic"
KEYS = tuple((kind, "") for kind in (CREATE, NAME, TOPIC, SETTINGS, LISTING, FROZEN, DISSOLVED))
#: ``description`` of CommunityCard in common.yaml.
DESCRIPTION_MAX = 1000
JOIN_MODES = frozenset({"open", "approval", "invite"})
#: ``TsMs`` of common.yaml.
TS_MAX = 2**53 - 1


class Joined(Protocol):
    async def users(self, room_id: str) -> Collection[str]: ...

    async def rooms(self, user_id: str) -> Collection[str]: ...


class StoredJoined:
    """Who is in which room. Not part of the module API: pinned together with Synapse
    (requirements-dev.txt)."""

    def __init__(self, api: ModuleApi) -> None:
        self._api = api

    async def users(self, room_id: str) -> Collection[str]:
        return await self._api._hs.get_datastores().main.get_users_in_room(room_id)

    async def rooms(self, user_id: str) -> Collection[str]:
        return await self._api._hs.get_datastores().main.get_rooms_for_user(user_id)


def _content(state: Mapping[Any, Any], event_type: str) -> Mapping[str, Any]:
    content = getattr(state.get((event_type, "")), "content", None)
    return content if isinstance(content, Mapping) else {}


def _time(value: Any) -> int | None:
    """A time that another server may have written."""
    if not isinstance(value, int) or isinstance(value, bool):
        return None
    return value if 0 <= value <= TS_MAX else None


def _user_id(value: Any) -> str | None:
    if not isinstance(value, str) or len(value) > 255:
        return None
    return value if USER_ID_RE.fullmatch(value) else None


def _description(content: Mapping[str, Any]) -> str | None:
    topic = content.get("topic")
    if not isinstance(topic, str) or not topic.strip():
        return None
    return to_store(topic.strip()[:DESCRIPTION_MAX])


class KnownCommunities:
    def __init__(
        self,
        api: ModuleApi,
        rooms: RoomKinds,
        service_user_id: str,
        is_blocked: Callable[[str], bool],
        joined: Joined,
    ) -> None:
        self._api = api
        self._rooms = rooms
        self._service = service_user_id
        self._is_blocked = is_blocked
        self._joined = joined

    def register(self, router: Router) -> None:
        router.add(Group.ADMIN, "GET", ROUTE, self.get, access=Access.ADMIN, owner=OWNER)
        router.add(Group.ADMIN, "GET", OWNED_ROUTE, self.owned, access=Access.ADMIN, owner=OWNER)

    async def get(self, call: Call) -> tuple[int, dict[str, Any]]:
        space_id = call.params["space_id"]
        if not valid_room_id(space_id):
            raise invalid("space_id")
        community = await self.read(space_id)
        if community is None:
            raise UsirError(USIR_COMMUNITY_NOT_FOUND)
        return 200, {"v": 1, "community": community}

    async def owned(self, call: Call) -> tuple[int, dict[str, Any]]:
        user_id = _user_id(call.params["user_id"])
        if user_id is None:
            raise invalid("user_id")
        if server_of(user_id) != self._api.server_name:
            raise UsirError(USIR_GOVERNANCE_NOT_LOCAL)
        # Every owner is in the space: they cannot leave without giving it away.
        found = [await self.read(room_id) for room_id in await self._joined.rooms(user_id)]
        items = [c for c in found if c is not None and c.get("owner") == user_id]
        # Those of this server first, which stand in the way of deactivating the account.
        items.sort(key=lambda community: (not community["local"], community["space_id"]))
        return 200, {"v": 1, "items": items}

    async def _is_space(self, space_id: str) -> bool:
        return (await self._rooms.classify(space_id)).kind is RoomKind.SPACE

    async def read(self, space_id: str) -> dict[str, Any] | None:
        """``KnownCommunity`` of admin-governance.yaml, or None if it is none."""
        state = await self._api.get_room_state(space_id, KEYS)
        create = state.get((CREATE, ""))
        if create is None or _content(state, CREATE).get("type") != SPACE_TYPE:
            return None
        creator = str(create.sender)
        local = server_of(creator) == self._api.server_name
        dissolved = (DISSOLVED, "") in state
        # WP2 no longer classes a dissolved one.
        ours = dissolved and creator == self._service
        if local and not ours and not await self._is_space(space_id):
            return None
        settings = _content(state, SETTINGS)
        body: dict[str, Any] = {
            "space_id": space_id,
            "server_name": server_of(creator),
            "local": local,
            "state": "active",
            "listed": is_listed(state),
            "blocked": self._is_blocked(space_id),
        }
        if dissolved:
            body["state"] = "dissolved"
        elif is_frozen(state.get((FROZEN, ""))):
            body["state"] = "closing"
            body["dissolves_ts"] = _time(_content(state, FROZEN).get("dissolves_ts"))
        body["name"] = name_of(state.get((NAME, "")))
        body["description"] = _description(_content(state, TOPIC))
        body["owner"] = _user_id(settings.get("owner"))
        mode = settings.get("join_mode")
        body["join_mode"] = mode if isinstance(mode, str) and mode in JOIN_MODES else None
        body["created_ts"] = _time(create.origin_server_ts)
        # The service account is in every community of its server, and no member of it.
        service = creator if localpart_of(creator) == localpart_of(self._service) else None
        members = [user for user in await self._joined.users(space_id) if user != service]
        body["member_count"] = len(members)
        body["local_member_count"] = sum(
            1 for user in members if server_of(user) == self._api.server_name
        )
        return {key: value for key, value in body.items() if value is not None}
