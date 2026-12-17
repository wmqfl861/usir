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
- Dissolved: the reconciler removes waiting applicants before it deletes the rooms and
  calls ``dissolved`` for each one it removed; the event the look-up above needs would
  go with the room.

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
from usir_synapse.community.matrix import ActionFailed, Rooms, StateEvent

logger = logging.getLogger(__name__)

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
        later: Later,
    ) -> None:
        self._rooms = rooms
        self._lookup = lookup
        self._service = service_user_id
        self._server_allowed = server_allowed
        self._later = later

    def member_event(self, event: Any) -> None:
        """A member event of a local space, once stored (``on_new_event``)."""
        target = event.get_state_key() or ""
        membership = event.content.get("membership")
        if membership not in ("leave", "ban") or event.sender in (target, self._service):
            return  # withdrawn by the applicant, or the reconciler's (``dissolved``)
        replaced = event.unsigned.get("replaces_state")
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

    async def dissolved(self, space_id: str, user_id: str, removal: StateEvent) -> None:
        """The reconciler removed a waiting applicant from a dissolved community."""
        closed = ev.ApplicationClosed(
            server_name=self._rooms.server_name,
            space_id=space_id,
            outcome="dissolved",
            event_id=removal.event_id,
            ts=removal.origin_server_ts,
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
