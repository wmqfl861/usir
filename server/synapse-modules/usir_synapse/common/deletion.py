# SPDX-License-Identifier: AGPL-3.0-only
"""Deletes a room with everything in it, its members included.

The admin API and the module API first take this server's users out of a room, one after
another. Each removal costs Synapse a tenth of a second and more in a big room, so the
channels of a community of thousands would take it hours. ``delete_room`` deletes the room
as it is, with everyone still in it. It says nothing about it to anyone, so it is for rooms
that nobody can use any more and whose members learn that from something else.

Of a room that it purges, Synapse leaves one thing that names people: its log of the changes of
every room's state, which says who came and went, and when. That goes as well here, straight
from Synapse's table, as Synapse has nothing that does it. What it keeps the log for, telling a
client what is new, is over with the room.
"""

from __future__ import annotations

from synapse.module_api import ModuleApi

#: Synapse's log of the changes of state (``storage/databases/main/state_deltas.py``).
STATE_LOG = "current_state_delta_stream"


async def delete_room(api: ModuleApi, room_id: str) -> None:
    """Delete the room, if it is there. Not part of the module API: pinned together with
    Synapse (requirements-dev.txt)."""
    hs = api._hs
    store = hs.get_datastores().main
    members = await store.get_users_in_room(room_id)
    # First, as whoever deletes a room tries again only while it is there.
    await store.db_pool.simple_delete(STATE_LOG, {"room_id": room_id}, "usir_delete_state_log")
    await hs.get_pagination_handler().purge_room(room_id, force=True)
    # What Synapse does itself when someone leaves: the servers of people this one shares
    # no room with any more stop telling it about their new devices, so what it knows of
    # them must not count once they meet again in another room. Missed if Synapse stops
    # right here: the next run finds nobody in the room.
    await store.handle_potentially_left_users({user for user in members if not api.is_mine(user)})
