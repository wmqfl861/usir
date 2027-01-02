# SPDX-License-Identifier: AGPL-3.0-only
"""An invitation must neither cross with the invited user's own join nor hold up the others.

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
- So does a server that asks for a leave (make_leave), because its user declines the
  invitation or takes an application back. Synapse would say that they are not invited, or
  hand out a leave that the invitation crosses with; their own server then has them out, and
  this one goes on showing them as invited.
- While a join is under way, the reconciler sends that user no invitation to that room. It
  looks again when the join has had its time (``JoinsUnderWay.wait_ms``).

While Synapse waits for the server of the invited user, nobody else can join or leave the
room or be removed from it. It waits for up to four times a minute, and that server can be
anybody's: one that takes requests and never answers would keep a community from removing
anyone. So for the rooms of communities

- it waits ``ANSWER_S`` for the signature, and asks once. An answer that comes later still
  shows that the server is up: Synapse holds back everything else for minutes that it has
  to send to a server which did not answer a request.
- it asks for the name and picture of the invited user before it holds the room, not after.

On the other side, a user of this server who answers an invitation of another server's
community can be faster than the invitation: they hear of it when this server signs it, and
only then does the room's own server store it and send it to everyone in the room. As long as
it is not part of the room here, Synapse takes them for somebody without an invitation. It has
the other server let them in, which takes many seconds in a room of thousands, and refuses to
let them decline. So their answer waits ``ANSWERED_S`` for it, in rooms that this server is in;
the first one of a server has to go that way in any case.

Written against Synapse 1.167; tests/e2e/wp2/test_federation.py runs it on two servers.
"""

from __future__ import annotations

import logging
from collections.abc import Callable, Mapping
from typing import Any
from urllib.parse import quote

from synapse.api.errors import HttpResponseException, RequestSendFailed
from synapse.logging.context import make_deferred_yieldable, run_in_background
from synapse.types.state import StateFilter
from synapse.util.async_helpers import Linearizer, timeout_deferred
from synapse.util.duration import Duration
from twisted.internet import defer

from usir_synapse.community.answers import SmallObject
from usir_synapse.community.remote import server_of

logger = logging.getLogger(__name__)

#: A join that is not here this long after its template was asked for counts as given up.
JOIN_MS = 30_000
#: How long the room waits for the server of an invited user to sign the invitation. In a
#: community of 5000 members and 30 channels, a busy server needed up to 5.5 seconds.
ANSWER_S = 8
#: How long a server that asks for a join or a leave waits for an invitation that is on its
#: way: a little longer, so that by then it is stored or was given up.
INVITATION_S = 10
#: How long a user of this server who answers an invitation waits for it to become part of
#: the room here, and how often this looks for it.
ANSWERED_S = 3
LOOK_AGAIN = Duration(milliseconds=100)
MEMBER = "m.room.member"
#: What an invitation says about the invited user.
PROFILE = ("displayname", "avatar_url")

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

    def end(self, room_id: str, user_id: str) -> bool:
        """The join is here, or there will be none. Whether one was under way."""
        return self._since.pop((room_id, user_id), None) is not None

    def wait_ms(self, room_id: str, user_id: str) -> int:
        """How long the user's join of the room may still take; 0 when none is under way."""
        since = self._since.get((room_id, user_id))
        return max(0, since + JOIN_MS - self._clock_ms()) if since is not None else 0


def _refusal(e: RequestSendFailed) -> HttpResponseException | None:
    """The answer of a server that said it is overloaded, broken or asked too often."""
    return e.inner_exception if isinstance(e.inner_exception, HttpResponseException) else None


def install(api: Any, joins: JoinsUnderWay, ours: Callable[[str], bool]) -> None:
    """``ours``: whether a room is a space or channel of a community of this server."""
    hs = getattr(api, "_hs", None)
    if hs is None:
        return  # a test double of ModuleApi
    clock = hs.get_clock()
    store, states = hs.get_datastores().main, hs.get_storage_controllers().state
    members, federation = hs.get_room_member_handler(), hs.get_federation_handler()
    transport, profiles = hs.get_federation_transport_client(), hs.get_profile_handler()
    change, join_template = members.update_membership, federation.on_make_join_request
    leave_template = federation.on_make_leave_request
    ask_to_sign = transport.send_invite_v2
    #: Held while an invitation is on its way.
    invitations = Linearizer(name="usir_community_invitations", clock=clock)

    async def within[T](seconds: float, deferred: defer.Deferred[T]) -> T:
        """The result, or ``defer.TimeoutError``."""
        limited = timeout_deferred(deferred=deferred, timeout=seconds, clock=clock)
        return await make_deferred_yieldable(limited)

    async def invitation_is_here(room_id: str, user_id: str) -> None:
        if not await store.is_host_joined(room_id, hs.hostname):
            return
        if await store.is_partial_state_room(room_id):
            return  # Synapse asks the other server until it knows the whole room
        key = (MEMBER, user_id)
        only = StateFilter.from_types([key])
        until_ms = clock.time_msec() + ANSWERED_S * 1000
        while clock.time_msec() < until_ms:
            known = await store.get_local_current_membership_for_user_in_room(user_id, room_id)
            membership, invitation = known
            if membership != "invite":
                return
            in_the_room = await states.get_current_state_ids(room_id, only)
            if in_the_room.get(key) == invitation:
                return
            await clock.sleep(LOOK_AGAIN)
        logger.info("an answer to an invitation did not wait any longer for it to arrive")

    async def update_membership(
        requester: Any, target: Any, room_id: str, action: str, *args: Any, **kwargs: Any
    ) -> tuple[str, int]:
        if action in ("join", "leave") and hs.is_mine(target) and not ours(room_id):
            await invitation_is_here(room_id, target.to_string())
        if action != "invite" or hs.is_mine(target) or not ours(room_id):
            event_id, position = await change(requester, target, room_id, action, *args, **kwargs)
            return str(event_id), int(position)
        content = dict(kwargs.pop("content", None) or {})
        if any(key not in content for key in PROFILE):
            try:
                profile = dict(await profiles.get_profile(target.to_string()))
            except Exception:  # Synapse, too, invites them without it
                profile = {}
            for key in PROFILE:
                value = profile.get(key)
                content.setdefault(key, value if isinstance(value, str) else None)
        async with invitations.queue((room_id, target.to_string())):
            event_id, position = await change(
                requester, target, room_id, action, *args, content=content, **kwargs
            )
        return str(event_id), int(position)

    async def send_invite_v2(
        destination: str, room_id: str, event_id: str, content: Mapping[str, Any]
    ) -> Any:
        if not ours(room_id):
            return await ask_to_sign(destination, room_id, event_id, content)
        room, event = quote(room_id, safe=""), quote(event_id, safe="")
        path = f"/_matrix/federation/v2/invite/{room}/{event}"
        answer: defer.Deferred[Any] = defer.Deferred()

        async def ask() -> Any:
            # Synapse's usual time limit; it tries once because the limit is given.
            limit_ms = int(transport.client.default_timeout_seconds * 1000)
            return await transport.client.put_json(
                destination,
                path,
                data=content,
                ignore_backoff=True,
                timeout=limit_ms,
                parser=SmallObject(),
            )

        async def ask_in_background() -> None:
            try:
                try:
                    signed = await ask()
                except RequestSendFailed as e:
                    if answer.called or _refusal(e) is not None or not e.can_retry:
                        raise
                    signed = await ask()  # the connection was cut
            except Exception as e:
                answer.errback(e)
            else:
                answer.callback(signed)

        hs.run_as_background_process("usir_community_invitation", ask_in_background)
        try:
            return await within(ANSWER_S, answer)
        except defer.TimeoutError as e:
            raise RequestSendFailed(e, can_retry=False) from e
        except RequestSendFailed as e:
            refusal = _refusal(e)
            if refusal is not None and refusal.code == 429:
                raise refusal from e  # too many invitations, not a server that is down
            raise

    async def stored(key: _Key) -> None:
        async with invitations.queue(key):
            pass

    async def after_the_invitation(room_id: str, user_id: str) -> None:
        """Waits for one that is on its way."""
        try:
            await within(INVITATION_S, run_in_background(stored, (room_id, user_id)))
        except defer.TimeoutError:
            logger.info("another server did not wait any longer for an invitation on its way")

    async def on_make_join_request(origin: str, room_id: str, user_id: str) -> Any:
        if server_of(user_id) != origin or not ours(room_id):
            return await join_template(origin, room_id, user_id)
        joins.begin(room_id, user_id)  # from here on, no other invitation starts
        try:
            await after_the_invitation(room_id, user_id)
            return await join_template(origin, room_id, user_id)
        except Exception:
            joins.end(room_id, user_id)
            raise

    async def on_make_leave_request(origin: str, room_id: str, user_id: str) -> Any:
        if server_of(user_id) == origin and ours(room_id):
            await after_the_invitation(room_id, user_id)
        return await leave_template(origin, room_id, user_id)

    members.update_membership = update_membership
    transport.send_invite_v2 = send_invite_v2
    federation.on_make_join_request = on_make_join_request
    federation.on_make_leave_request = on_make_leave_request
