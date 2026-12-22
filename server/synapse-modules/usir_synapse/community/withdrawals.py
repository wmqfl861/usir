# SPDX-License-Identifier: AGPL-3.0-only
"""Taking back an application to a community on another server.

An application is a knock on the community's space. When the applicant leaves again while
nobody of this server is in the space, Synapse 1.167 keeps that to itself, because it does
not know which server to tell ("we don't know which homeserver to send it to"), and the
community's owner and admins go on seeing the application. For a community the server is
known: the answer to the knock names the space's creator, the service account of the
community's server. ``install`` tells that server first, with the requests by which Synapse
declines an invitation (make_leave, send_leave), and then has Synapse take the knock back
here as before. A server that cannot be reached in time is not told.

Pinned to Synapse 1.167; tests/e2e/wp2/test_federation.py runs it on two servers.
"""

from __future__ import annotations

import logging
from collections.abc import Callable, Mapping
from typing import Any

from synapse.logging.context import make_deferred_yieldable, run_in_background
from synapse.util.async_helpers import timeout_deferred

from usir_synapse.community import events as ev

logger = logging.getLogger(__name__)

#: The applicant's app waits for the answer while the community's server is told.
TIMEOUT_S = 10


def community_server(knock: Any, service_user_id: str) -> str | None:
    """The server of the community whose space this knock went to; None for other rooms.
    What the knock says about the room comes from another server."""
    localpart = service_user_id.split(":", 1)[0]
    state = knock.unsigned.get("knock_room_state")
    for event in state if isinstance(state, list | tuple) else ():
        if not isinstance(event, Mapping) or event.get("type") != "m.room.create":
            continue
        creator = event.get("sender")
        if ev.is_user_id(creator) and str(creator).startswith(f"{localpart}:"):
            return ev.user_server(str(creator))
    return None


def install(api: Any, service_user_id: str, server_allowed: Callable[[str], bool]) -> None:
    hs = getattr(api, "_hs", None)
    if hs is None:
        return  # a test double of ModuleApi
    members, federation = hs.get_room_member_handler(), hs.get_federation_handler()
    client, store = hs.get_federation_client(), hs.get_datastores().main
    take_back_here = members.remote_rescind_knock

    async def tell(server: str, room_id: str, user_id: str, content: dict[str, Any]) -> None:
        # Checks that the other server made the event of this user's leave, nothing else.
        _, event, _ = await federation._make_and_verify_event(
            [server], room_id, user_id, "leave", content=content
        )
        await client.send_leave([server], event)

    async def remote_rescind_knock(
        knock_event_id: str, txn_id: str | None, requester: Any, content: dict[str, Any]
    ) -> tuple[str, int]:
        knock = await store.get_event(knock_event_id)
        server = community_server(knock, service_user_id)
        if server is not None and server != hs.hostname and server_allowed(server):
            telling = run_in_background(tell, server, knock.room_id, knock.sender, content)
            try:
                await make_deferred_yieldable(
                    timeout_deferred(deferred=telling, timeout=TIMEOUT_S, clock=hs.get_clock())
                )
                logger.info("told a community's server that an application was taken back")
            except Exception as e:
                logger.info(
                    "could not tell a community's server that an application was taken back: %s",
                    type(e).__name__,
                )
        event_id, position = await take_back_here(knock_event_id, txn_id, requester, content)
        return str(event_id), int(position)

    members.remote_rescind_knock = remote_rescind_knock
