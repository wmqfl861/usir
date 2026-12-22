# SPDX-License-Identifier: AGPL-3.0-only
"""Why someone is no longer in a room after a block, in the event that says so.

To Matrix a leave event is someone leaving, or being removed. Those that follow from a
block carry ``org.usir.cause`` (C4, ``field.org.usir.cause.schema.json``): the join they
undo, however long ago it was, and the error a join gets now. The app tells the user the
reason from it, and from the sender whose operator decided it: the user's own server
when the event is in the user's name (``leave``), the community's when it is from the
service account (``removals``).

Everyone in the room can read it. It gives away nothing that was secret: the blocked
server gets the same code for its invites and requests, and anyone can find out whether
a server is on the list (docs/adr/0004-server-blocking.md).
"""

from __future__ import annotations

from typing import TYPE_CHECKING, Any

from usir_synapse.common.constants import NAMESPACE

if TYPE_CHECKING:
    from synapse.module_api import ModuleApi

CAUSE_FIELD = f"{NAMESPACE}.cause"
MEMBER = "m.room.member"


def because_of(event_id: str) -> dict[str, Any]:
    """For an event that follows from the one with this ID."""
    return {CAUSE_FIELD: {"v": 1, "event_id": event_id}}


def undoing(event_id: str, errcode: str) -> dict[str, Any]:
    """For the leave event that undoes the join with this ID: ``errcode`` is what a join
    is answered with now."""
    return {CAUSE_FIELD: {"v": 1, "event_id": event_id, "error": {"errcode": errcode}}}


async def leave(api: ModuleApi, user_id: str, room_id: str, errcode: str) -> None:
    """``user_id``, an account of this server, leaves the room in their own name."""
    member = (await api.get_room_state(room_id, [(MEMBER, user_id)])).get((MEMBER, user_id))
    content = {}
    if member is not None and member.content.get("membership") == "join":
        content = undoing(str(member.event_id), errcode)
    await api.update_room_membership(user_id, user_id, room_id, "leave", content)
