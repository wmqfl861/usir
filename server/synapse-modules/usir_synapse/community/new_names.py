# SPDX-License-Identifier: AGPL-3.0-only
"""A new name or picture brings nobody back into a room that they are out of.

When an account gets another display name or picture, Synapse 1.167 lists the rooms it is in
and joins each of them once more, with the new name, one after another in the background. For
somebody in many channels that takes a while. Whoever left a community meanwhile, or was
removed from it, was let in again as anybody is who joins an open community, and whoever left
a channel was back in there: everybody in the space may join it.

``install`` has Synapse look whether the user is still in the room once it is its turn, where
nobody else can change that at the same time.

Written against Synapse 1.167.1; ``tests/community/test_new_names.py`` keeps the names that
this needs across an upgrade.
"""

from __future__ import annotations

from contextvars import ContextVar
from typing import Any

from synapse.api.errors import Codes, SynapseError
from synapse.handlers.profile import UPDATE_JOIN_STATES_ACTION_NAME

#: Whether Synapse is going through the rooms of an account, and not yet at work in one.
_going_through: ContextVar[bool] = ContextVar("usir_going_through_rooms", default=False)


class _NewName(dict[str, Any]):
    """The content of a join that only says the new name: Synapse adds that."""


def install(api: Any) -> None:
    hs = getattr(api, "_hs", None)
    if hs is None:
        return  # a test double of ModuleApi
    store = hs.get_datastores().main
    members, profiles = hs.get_room_member_handler(), hs.get_profile_handler()
    go_through = profiles._update_join_states_task
    change, change_locked = members.update_membership, members.update_membership_locked

    async def _update_join_states_task(task: Any) -> Any:
        _going_through.set(True)
        try:
            return await go_through(task)
        finally:
            _going_through.set(False)

    async def update_membership(*args: Any, **more: Any) -> Any:
        if not _going_through.get():
            return await change(*args, **more)
        # What a join gives rise to, such as the reconciler's work, goes on from here.
        _going_through.set(False)
        try:
            return await change(*args, **{**more, "content": _NewName(more.get("content") or {})})
        finally:
            _going_through.set(True)

    async def update_membership_locked(
        requester: Any, target: Any, room_id: str, action: str, *args: Any, **more: Any
    ) -> Any:
        # Synapse took its list of rooms from there, too, but some time ago.
        if isinstance(more.get("content"), _NewName) and room_id not in (
            await store.get_rooms_for_user(target.to_string())
        ):
            raise SynapseError(403, "not in this room any more", Codes.FORBIDDEN)
        return await change_locked(requester, target, room_id, action, *args, **more)

    profiles._update_join_states_task = _update_join_states_task
    hs.get_task_scheduler().register_action(
        _update_join_states_task, UPDATE_JOIN_STATES_ACTION_NAME
    )
    members.update_membership = update_membership
    members.update_membership_locked = update_membership_locked
