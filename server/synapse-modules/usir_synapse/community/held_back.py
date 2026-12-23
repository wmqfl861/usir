# SPDX-License-Identifier: AGPL-3.0-only
"""Events that waited for their turn are announced as soon as it comes.

Every new event takes a place in one queue for the whole server. Synapse 1.167 announces it
(to the other servers in the room, to the phones that are syncing, to the push gateway) when
nothing before it is under way any more. An event that is stored sooner than the one in front
of it waits, and the announcement of the one in front takes it along.

But a place may be taken without an event to announce: while Synapse completes a room that a
user of this server has joined on another one, seconds in a community of thousands, or when
storing an event fails. Whatever was sent here in the meantime, in any room, then stays here
until something else happens on this server. On a small one that can be hours
(docs/verification/04-community-consistency.md, finding 15).

Synapse tells its own parts whenever a place is given back. ``install`` has it announce
then what was waiting.
"""

from __future__ import annotations

from typing import Any


def install(api: Any) -> None:
    hs = getattr(api, "_hs", None)
    if hs is None:
        return  # a test double of ModuleApi
    notifier = hs.get_notifier()
    settled = hs.get_datastores().main.get_room_max_token

    def announce() -> None:
        if notifier.pending_new_room_events:
            notifier._notify_pending_new_room_events(settled())

    notifier.add_replication_callback(announce)
