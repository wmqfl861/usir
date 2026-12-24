# SPDX-License-Identifier: AGPL-3.0-only
"""Joins of channels: who stands for them, without reading the event of every member.

A community's channels are ``restricted``: whoever is in the space may join, and the join
names someone in the channel who may invite, which stands for the invitation. Synapse
1.167 looks for that user among all members and reads the member event of each, twice for
a join of this server's users and once for one of another server's. In a community of 5000
members and 30 channels these events do not fit the event cache, so a new member's joins
read most of them from the database.

Only users with power in the room can invite, unless its power levels let everybody: its
creators and those the power levels name. ``install`` leaves the other members out of the
state that Synapse searches, so it finds the same users.

Synapse names any of them. An admin of today may not be one tomorrow, and when a late event
has the state of the channel worked out from both sides again (``merges``), a join that such
an admin stands for does not count any more. Nobody can take the power to invite from whoever
created the room, so here it is always them: in a community's channels the service account.
On a server that the creator is not of, it is as Synapse has it.

Written against Synapse 1.167.1; ``tests/community/test_synapse_community.py`` joins channels
there.
"""

from __future__ import annotations

from collections.abc import Awaitable, Callable, Mapping
from typing import Any

CREATE = ("m.room.create", "")
POWER_LEVELS = ("m.room.power_levels", "")
MEMBER = "m.room.member"

StateIds = Mapping[tuple[str, str], str]


async def relevant(
    state_ids: StateIds, get_event: Callable[[str], Awaitable[Any]], *also: str
) -> StateIds:
    """The room's state without the members who cannot invite, except ``also``. The whole
    state where everybody may, or where the room's events are not as they should be."""
    if CREATE not in state_ids or POWER_LEVELS not in state_ids:
        return state_ids
    create = await get_event(state_ids[CREATE])
    levels = (await get_event(state_ids[POWER_LEVELS])).content
    invite, default = levels.get("invite", 0), levels.get("users_default", 0)
    named, creators = levels.get("users", {}), create.content.get("additional_creators", [])
    if not (isinstance(invite, int) and isinstance(default, int) and default < invite):
        return state_ids
    if not (isinstance(named, Mapping) and isinstance(creators, list | tuple)):
        return state_ids
    return {
        key: event_id
        for key, event_id in state_ids.items()
        if key[0] != MEMBER
        or key[1] in named
        or key[1] in (create.sender, *also)
        or key[1] in creators
    }


async def lasting(
    state_ids: StateIds,
    get_event: Callable[[str], Awaitable[Any]],
    is_mine_id: Callable[[str], bool],
) -> str | None:
    """Whoever created the room, if they are in it, are of this server, and nobody can take
    their power from them."""
    if CREATE not in state_ids:
        return None
    create = await get_event(state_ids[CREATE])
    member = state_ids.get((MEMBER, create.sender))
    if not create.room_version.msc4289_creator_power_enabled or member is None:
        return None
    if not is_mine_id(create.sender) or (await get_event(member)).membership != "join":
        return None
    return str(create.sender)


def install(api: Any) -> None:
    hs = getattr(api, "_hs", None)
    if hs is None:
        return  # a test double of ModuleApi
    get_event = hs.get_datastores().main.get_event
    members, auth = hs.get_room_member_handler(), hs.get_event_auth_handler()
    goes_through_another_server = members._should_perform_remote_join
    who_could_invite = auth.get_user_which_could_invite

    async def _should_perform_remote_join(
        user_id: str,
        room_id: str,
        remote_room_hosts: list[str],
        content: dict[str, Any],
        is_partial_state_room: bool,
        is_host_in_room: bool,
        partial_state_before_join: StateIds,
    ) -> tuple[bool, list[str]]:
        if is_host_in_room and not is_partial_state_room:
            partial_state_before_join = await relevant(
                partial_state_before_join, get_event, user_id
            )
        remote, hosts = await goes_through_another_server(
            user_id,
            room_id,
            remote_room_hosts,
            content,
            is_partial_state_room,
            is_host_in_room,
            partial_state_before_join,
        )
        return bool(remote), list(hosts)

    async def get_user_which_could_invite(room_id: str, current_state_ids: StateIds) -> str:
        creator = await lasting(current_state_ids, get_event, hs.is_mine_id)
        if creator is not None:
            return creator
        return str(await who_could_invite(room_id, await relevant(current_state_ids, get_event)))

    members._should_perform_remote_join = _should_perform_remote_join
    auth.get_user_which_could_invite = get_user_which_could_invite
