# SPDX-License-Identifier: AGPL-3.0-only
"""Applicants hear when their application ends without letting them in.

An application is a knock on the space. Synapse sends the event that ends it, the kick
with which an owner or admin refuses it or a ban, only to the servers with members in
the room, and Matrix leaves telling the knocking server out (MSC2403): an applicant on
a server with nobody in the space would wait for an answer that never comes. The
community's server sees every membership change of its spaces, so it sends the
applicant ``org.usir.community.application_closed`` (C4) from the service account: a
to-device message to every device, which reaches a server that shares no room with
the sender. It is not encrypted, the service account's device has no keys. Applicants
of this server get it too, so that the app has one signal for every applicant.

- Refused or banned: ``member_event`` sees a member event of a local space that moves
  someone else's membership to leave or ban, from an owner or admin of any server.
  Whether the event it replaced (``unsigned.replaces_state``) was a knock is looked up
  afterwards, outside Synapse's event notification, and so is the sending.
- Dissolved: the service account takes waiting applicants out like everyone else, and the
  reconciler calls ``dissolved`` for each of them.
- In vain: somebody applied in the same moment as they were banned, or as the community
  stopped taking applications. Synapse stored the application and answered that it is there,
  and yet it never holds: nobody can see it, and no event ends it. ``member_event`` has every
  new application looked at again ``AGAIN_MS`` later, and the message names the ban, or else
  the application itself.
- Invited in the same moment: the invitation holds. But the applicant's own server, when it
  has nobody in the space, goes by whichever of the two it stored last, and can show for ever
  that they still wait. So the service account invites them once more. Likewise when somebody
  of another server took the application back in that moment, or declined an earlier
  invitation: they see neither, and the community goes on showing them as invited.

Best effort: Synapse keeps a message for another server until that server takes it,
but a restart between the event and the send loses it, and a device the applicant
adds later does not get it. The app keeps showing when it applied and lets the
applicant withdraw or apply again. Servers this one does not deal with (governance)
get nothing. Logs name the outcome only, never the account or the community.
"""

from __future__ import annotations

import logging
from collections.abc import Awaitable, Callable, Mapping
from typing import Any

from usir_synapse.community import events as ev
from usir_synapse.community.matrix import ActionFailed, Rooms, StateEvent, state_event
from usir_synapse.community.plan import MEMBER

logger = logging.getLogger(__name__)

#: By then, what happened in the same moment as an application or a leave has got here as well.
AGAIN_MS = 5_000

#: The event of a room as the admin API's room context gives it (client format), or
#: None when the room has no such event.
EventLookup = Callable[[str, str], Awaitable[Mapping[str, Any] | None]]
Later = Callable[[str, int, Callable[[], Awaitable[None]]], None]


class ApplicationNotices:
    def __init__(
        self,
        rooms: Rooms,
        lookup: EventLookup,
        *,
        service_user_id: str,
        server_allowed: Callable[[str], bool],
        joining: Callable[[str, str], int],
        later: Later,
    ) -> None:
        self._rooms = rooms
        self._lookup = lookup
        self._service = service_user_id
        self._server_allowed = server_allowed
        #: How long a join that is under way may still take (``crossings.JoinsUnderWay``).
        self._joining = joining
        self._later = later
        #: What users last did, by space and user: the applications of the last moments, and
        #: the leaves of users of other servers, that nobody who had seen them has done
        #: anything about.
        self._new: dict[tuple[str, str], str] = {}

    def member_event(self, event: Any) -> None:
        """A member event of a local space, once stored (``on_new_event``)."""
        target = event.get_state_key() or ""
        membership = event.content.get("membership")
        replaced = event.unsigned.get("replaces_state")
        place = (event.room_id, target)
        if replaced == self._new.get(place):
            self._new.pop(place, None)
        gone = membership == "leave" and event.sender == target
        if membership == "knock" or (gone and not self._rooms.is_mine(target)):
            answered = state_event(event)

            async def look_again() -> None:
                await self._look_again(event.room_id, answered)

            self._new[place] = event.event_id
            self._later(f"community_application_{event.event_id}", AGAIN_MS, look_again)
            return
        if membership not in ("leave", "ban") or event.sender in (target, self._service):
            return  # withdrawn by the applicant, or the reconciler's (``dissolved``)
        if not isinstance(replaced, str):
            return  # no membership before
        reason = event.content.get("reason")
        closed = ev.ApplicationClosed(
            server_name=self._rooms.server_name,
            space_id=event.room_id,
            outcome="banned" if membership == "ban" else "refused",
            event_id=event.event_id,
            ts=int(event.origin_server_ts),
            reason=reason if isinstance(reason, str) else None,
        )

        async def after_a_knock() -> None:
            before = await self._lookup(closed.space_id, replaced)
            content = before.get("content") if before is not None else None
            if isinstance(content, Mapping) and content.get("membership") == "knock":
                await self.send(target, closed)

        self._later(f"community_application_{event.event_id}", 0, after_a_knock)

    async def _look_again(self, space_id: str, last: StateEvent) -> None:
        """Whether an application, or a leave, holds about which nobody has done anything since
        it came."""
        user_id, marker = last.state_key, (ev.DISSOLVED, "")
        if self._new.get((space_id, user_id)) != last.event_id:
            return
        del self._new[(space_id, user_id)]
        state = await self._rooms.state(space_id, [(MEMBER, user_id), marker])
        now = state.get((MEMBER, user_id))
        if now is not None and now.membership == "invite":
            await self._invite_again(space_id, user_id, now)
        elif last.membership == "leave":
            return  # they are out, as they wanted
        elif now is not None and now.membership == "ban":
            await self._tell(space_id, user_id, "banned", now, now.content.get("reason"))
        elif now is None or now.membership == "leave":
            outcome = "dissolved" if marker in state else "refused"
            await self._tell(space_id, user_id, outcome, last)

    async def _invite_again(self, space_id: str, user_id: str, invitation: StateEvent) -> None:
        if self._rooms.is_mine(user_id) or self._joining(space_id, user_id) > 0:
            return
        content = {key: invitation.content.get(key) for key in ("displayname", "avatar_url")}
        content[ev.CAUSE_FIELD] = ev.cause(invitation.event_id)
        try:
            await self._rooms.set_membership(self._service, user_id, space_id, "invite", content)
        except ActionFailed as e:
            logger.warning("could not invite an applicant again: %s", e)

    async def dissolved(self, space_id: str, user_id: str, removal: StateEvent) -> None:
        """The reconciler removed a waiting applicant from a dissolved community."""
        await self._tell(space_id, user_id, "dissolved", removal)

    async def _tell(
        self, space_id: str, user_id: str, outcome: str, by: StateEvent, reason: Any = None
    ) -> None:
        closed = ev.ApplicationClosed(
            server_name=self._rooms.server_name,
            space_id=space_id,
            outcome=outcome,
            event_id=by.event_id,
            ts=by.origin_server_ts,
            reason=reason if isinstance(reason, str) else None,
        )
        await self.send(user_id, closed)

    async def send(self, user_id: str, closed: ev.ApplicationClosed) -> None:
        if not self._rooms.is_mine(user_id) and not self._server_allowed(ev.user_server(user_id)):
            logger.info("not telling an applicant of a server this one does not deal with")
            return
        try:
            await self._rooms.send_to_device(
                self._service, user_id, ev.APPLICATION_CLOSED, closed.content()
            )
        except ActionFailed as e:
            outcome = closed.outcome
            logger.warning("could not tell an applicant the application was %s: %s", outcome, e)
            return
        logger.info("told an applicant the application was %s", closed.outcome)
