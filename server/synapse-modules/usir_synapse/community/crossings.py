# SPDX-License-Identifier: AGPL-3.0-only
"""An invitation and the invited user's own join must not cross.

A member of another server is invited to the channels by the service account (``plan``)
while their app starts joining them by itself. Synapse makes both events here, neither at
once: it has the user's server sign the invitation before it stores it, and hands that
server a template of the join (make_join) that comes back signed (send_join). Made from the
same state of the room, the two leave its history with two ends, and the next event names
both. The user's server cannot know the invitation as part of the history, since it was not
in the room when that was sent. It asks for it, which works while one of its users is in the
room. If the next event is what took the last of them out, it is refused, and Synapse 1.167
there drops the event: on their own server the user stays in the channel, and can neither
use it nor ever join it again (docs/verification/04-community-consistency.md, finding 13).

So one waits for the other:

- A server that asks for a join gets the template once an invitation that is on its way to
  the same user is stored. The join then follows it. This also helps a user who accepts an
  invitation so fast that it is not stored here yet: Synapse would refuse them.
- While a join is under way, the reconciler sends that user no invitation to that room. It
  looks again when the join has had its time (``JoinsUnderWay.wait_ms``).

Written against Synapse 1.167.0; tests/e2e/wp2/test_federation.py runs it on two servers.
"""

from __future__ import annotations

import logging
from collections.abc import Callable
from contextlib import nullcontext
from typing import Any

from synapse.logging.context import make_deferred_yieldable, run_in_background
from synapse.util.async_helpers import Linearizer, timeout_deferred
from twisted.internet import defer

from usir_synapse.community.remote import server_of

logger = logging.getLogger(__name__)

#: A join that is not here this long after its template was asked for counts as given up.
JOIN_MS = 30_000
#: How long a server that asks for a join waits for an invitation that is on its way.
INVITATION_S = 10

#: A room and a user of another server.
_Key = tuple[str, str]


class JoinsUnderWay:
    """The joins that other servers asked a template for and that are not here yet."""

    def __init__(self, clock_ms: Callable[[], int]) -> None:
        self._clock_ms = clock_ms
        #: When the template was asked for.
        self._since: dict[_Key, int] = {}

    def begin(self, room_id: str, user_id: str) -> None:
        now = self._clock_ms()
        self._since = {key: at for key, at in self._since.items() if now - at < JOIN_MS}
        self._since[(room_id, user_id)] = now

    def end(self, room_id: str, user_id: str) -> None:
        """The join is here, or there will be none."""
        self._since.pop((room_id, user_id), None)

    def wait_ms(self, room_id: str, user_id: str) -> int:
        """How long the user's join of the room may still take; 0 when none is under way."""
        since = self._since.get((room_id, user_id))
        return max(0, since + JOIN_MS - self._clock_ms()) if since is not None else 0


def install(api: Any, joins: JoinsUnderWay, ours: Callable[[str], bool]) -> None:
    """``ours``: whether a room is a space or channel of a community of this server."""
    hs = getattr(api, "_hs", None)
    if hs is None:
        return  # a test double of ModuleApi
    clock = hs.get_clock()
    members, federation = hs.get_room_member_handler(), hs.get_federation_handler()
    change, join_template = members.update_membership, federation.on_make_join_request
    #: Held while an invitation is on its way.
    invitations = Linearizer(name="usir_community_invitations", clock=clock)

    async def update_membership(
        requester: Any, target: Any, room_id: str, action: str, *args: Any, **kwargs: Any
    ) -> tuple[str, int]:
        invites = action == "invite" and not hs.is_mine(target) and ours(room_id)
        on_its_way = invitations.queue((room_id, target.to_string())) if invites else nullcontext()
        async with on_its_way:
            event_id, position = await change(requester, target, room_id, action, *args, **kwargs)
        return str(event_id), int(position)

    async def stored(key: _Key) -> None:
        async with invitations.queue(key):
            pass

    async def on_make_join_request(origin: str, room_id: str, user_id: str) -> Any:
        if server_of(user_id) != origin or not ours(room_id):
            return await join_template(origin, room_id, user_id)
        joins.begin(room_id, user_id)  # from here on, no other invitation starts
        try:
            try:
                invitation = run_in_background(stored, (room_id, user_id))
                await make_deferred_yieldable(
                    timeout_deferred(deferred=invitation, timeout=INVITATION_S, clock=clock)
                )
            except defer.TimeoutError:
                logger.info("a join did not wait any longer for an invitation on its way")
            return await join_template(origin, room_id, user_id)
        except Exception:
            joins.end(room_id, user_id)
            raise

    members.update_membership = update_membership
    federation.on_make_join_request = on_make_join_request
