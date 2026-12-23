# SPDX-License-Identifier: AGPL-3.0-only
"""What this server remembers of the devices of other servers' users.

A server tells another one about the new devices of its users only while they share a room
with someone there, and every server deletes rooms in its own time: the channels of a
dissolved community go ten to twenty minutes after the server learned of the end, which
one that was off may do days later. Someone who gets a new phone in between is not
reported to a server that still has the room and takes its list of their devices for
current. When the room goes there as well, Synapse throws such a list away, but not while
the two share another room: with a DM started in that time, or a community that both came
into, the old list stays, and nothing sent to the new phone can be read on it.

So the list is asked for anew when two people meet: in a DM (dm/rules.py), and when somebody
of another server comes into the space of a community (community/callbacks.py). It is not for
those who are in the community already when the first user of this server comes: that would
be up to thousands of questions, one by one. Whoever of them got the new phone in that time
cannot read what this server's users write in the channels until they write something
themselves: Synapse asks anew when a message comes from a device it does not know.
"""

from __future__ import annotations

from collections.abc import Iterable

from synapse.module_api import ModuleApi


async def recheck_devices(api: ModuleApi, user_ids: Iterable[str]) -> None:
    """Has the next question about the devices of these users go to their own servers, where
    this one takes its list for current. That is what Synapse itself does when it meets a
    device that is not on its list; if no app asks, Synapse does within 30 seconds. Not part
    of the module API: pinned together with Synapse (requirements-dev.txt)."""
    remote = [user_id for user_id in user_ids if not api.is_mine(user_id)]
    if not remote:
        return
    store = api._hs.get_datastores().main
    if known := await store.get_users_whose_devices_are_cached(remote):
        await store.mark_remote_users_device_caches_as_stale(known)
