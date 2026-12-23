# SPDX-License-Identifier: AGPL-3.0-only
"""Where Synapse lets the module keep blocked and non-interoperating servers out (WP10).

- Messages and other events whose sender is on such a server are not shown to this
  server's users, on every path, pushed by that server or fetched from another one:
  ``check_event_for_spam`` makes Synapse soft-fail them. Its users' joins, invites
  and knocks are soft-failed too, so they do not become members here; their other
  state events (leaving, bans, names) pass, so that the room's state stays the same
  as on the other servers.
- Invites from there are refused, and this server's users cannot invite accounts
  there: ``user_may_invite`` and ``federated_user_may_invite``.
- This server's users cannot join rooms created there (the creator is known from
  the create event): ``user_may_join_room`` when this server already has the room,
  otherwise right after the join, by leaving again, with the reason in the event
  (``causes``).

Refusals carry ``USIR_GOVERNANCE_SERVER_BLOCKED``. What this cannot stop is
written up in docs/adr/0004-server-blocking.md.
"""

from __future__ import annotations

import logging
from typing import TYPE_CHECKING, Any

from synapse.api.errors import Codes

from usir_synapse.common.error_codes import USIR_GOVERNANCE_SERVER_BLOCKED
from usir_synapse.common.errors import callback_rejection
from usir_synapse.governance.causes import leave

if TYPE_CHECKING:
    from synapse.module_api import ModuleApi

    from usir_synapse.common.tasks import Tasks
    from usir_synapse.governance.servers import ServerPolicy

logger = logging.getLogger(__name__)

NOT_SPAM = "NOT_SPAM"
CREATE = "m.room.create"
MEMBER = "m.room.member"
REFUSED = callback_rejection(USIR_GOVERNANCE_SERVER_BLOCKED)
JOINS_TASK = "governance_join_checks"
# Memberships that would bring a blocked server's user (further) into a room.
ENTERING = frozenset({"join", "invite", "knock"})


def server_of(user_id: str) -> str:
    return user_id.split(":", 1)[1] if ":" in user_id else ""


def localpart_of(user_id: str) -> str:
    return user_id.split(":", 1)[0].removeprefix("@")


async def creator_of(api: ModuleApi, room_id: str) -> str | None:
    """Who created the room; None while nobody from here is in it."""
    create = (await api.get_room_state(room_id, [(CREATE, "")])).get((CREATE, ""))
    return None if create is None else str(create.sender)


class ServerGuard:
    def __init__(self, api: ModuleApi, policy: ServerPolicy, tasks: Tasks) -> None:
        self._api = api
        self._policy = policy
        self._tasks = tasks
        self._server = policy.server_name
        self._joins: set[tuple[str, str]] = set()

    def register(self) -> None:
        self._api.register_spam_checker_callbacks(
            check_event_for_spam=self.check_event_for_spam,
            user_may_invite=self.user_may_invite,
            federated_user_may_invite=self.federated_user_may_invite,
            user_may_join_room=self.user_may_join_room,
        )
        self._api.register_third_party_rules_callbacks(on_new_event=self.on_new_event)

    async def check_event_for_spam(self, event: Any) -> Any:
        """Synapse soft-fails what this refuses: kept in the room's graph, never shown
        and never part of the room's state here. Other state events of the blocked
        server pass, so that this server still sees its users leave, be banned or lose
        power, and its view of the room's state does not drift from everyone else's."""
        server = server_of(event.sender)
        await self._policy.ready(server)
        if self._policy.allowed(server):
            return NOT_SPAM
        if event.is_state() and not (
            event.type == MEMBER and event.content.get("membership") in ENTERING
        ):
            return NOT_SPAM
        return Codes.FORBIDDEN

    async def user_may_invite(self, inviter: str, invitee: str, room_id: str) -> Any:
        for user in (inviter, invitee):
            if not await self._policy.allowed_now(server_of(user)):
                return REFUSED
        return NOT_SPAM

    async def federated_user_may_invite(self, event: Any) -> Any:
        return await self.user_may_invite(event.sender, event.state_key, event.room_id)

    async def _creator_server(self, room_id: str) -> str | None:
        creator = await creator_of(self._api, room_id)
        return None if creator is None else server_of(creator)

    async def user_may_join_room(self, user_id: str, room_id: str, is_invited: bool) -> Any:
        creator = await self._creator_server(room_id)
        if creator is not None and not await self._policy.allowed_now(creator):
            return REFUSED
        return NOT_SPAM

    async def on_new_event(self, event: Any, *args: Any) -> None:
        """A local account joined a room it could not be checked for beforehand."""
        if event.type != MEMBER or event.content.get("membership") != "join":
            return
        user_id = event.state_key
        if not isinstance(user_id, str) or server_of(user_id) != self._server:
            return
        self._joins.add((user_id, str(event.room_id)))
        # One task for all joins: task names end up in Synapse's metrics labels.
        self._tasks.later(JOINS_TASK, 0, self._recheck_joins)

    async def _recheck_joins(self) -> None:
        while self._joins:
            user_id, room_id = self._joins.pop()
            try:
                creator = await self._creator_server(room_id)
                if creator is None or await self._policy.allowed_now(creator):
                    continue
                await leave(self._api, user_id, room_id, USIR_GOVERNANCE_SERVER_BLOCKED)
                logger.info("left a room created on a blocked or non-interoperating server")
            except Exception:
                logger.exception("could not check a join against the server policy")
