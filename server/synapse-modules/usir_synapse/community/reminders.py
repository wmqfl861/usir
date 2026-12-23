# SPDX-License-Identifier: AGPL-3.0-only
"""A server that does not know of the removal of its user is told once more.

Synapse sends a removal to the user's server until that server has taken the request, and not
again. The server may be without it all the same: its database was restored from the backup of
the night before, or it could not ask for what came before the removal (``removals``). If it
has nobody else in the room, nothing else will come from there that sets it right. The user
sees the community as it was, and nobody gets what they write.

But what they write arrives here, and shows that their server does not know: an event that they
sent after they were taken out of the room, while nobody of their server is in it. Their server
then gets the removal again, with those from the other rooms of the community. One that did know
passes over them.

Each server repeats what its own users did, since Synapse takes a removal from no other server:
the community's server the removals from the channels, all made by the service account, and the
server of the owner or admin who removed the user the one from the space.

Pinned to Synapse 1.167; tests/e2e/wp2/test_missed_removals.py runs it on two servers.
"""

from __future__ import annotations

import logging
from collections.abc import Awaitable, Callable, Iterable
from typing import Any

from synapse.module_api import NOT_SPAM
from synapse.types.state import StateFilter

from usir_synapse.community import plan
from usir_synapse.community.remote import server_of

logger = logging.getLogger(__name__)

#: A server is told about the same user in the same community at most this often.
AGAIN_MS = 600_000
#: Signs that wait to be looked at; more than this many at once are nobody's phone.
MAX_SIGNS = 1_000
#: How many changes of somebody's membership are looked through for the removal: they may
#: have been invited or banned since.
MAX_CHANGES = 20
#: Synapse's limit of events in one transaction.
MAX_EVENTS = 50
OUT = frozenset({"leave", "ban"})

Later = Callable[[str, int, Callable[[], Awaitable[None]]], None]


def install(
    api: Any,
    rooms_with: Callable[[str], Awaitable[Iterable[str]]],
    *,
    server_allowed: Callable[[str], bool],
    clock_ms: Callable[[], int],
    later: Later,
) -> None:
    hs = getattr(api, "_hs", None)
    if hs is None:
        return  # a test double of ModuleApi
    reminders = Reminders(
        hs, rooms_with, server_allowed=server_allowed, clock_ms=clock_ms, later=later
    )
    api.register_spam_checker_callbacks(check_event_for_spam=reminders.check_event_for_spam)


class Reminders:
    def __init__(
        self,
        hs: Any,
        rooms_with: Callable[[str], Awaitable[Iterable[str]]],
        *,
        server_allowed: Callable[[str], bool],
        clock_ms: Callable[[], int],
        later: Later,
    ) -> None:
        """``rooms_with(room_id)``: the space of the community that a room belongs to and
        those of its other rooms that this server's users remove people from; empty for the
        rooms of no community."""
        self._hs = hs
        self._server = hs.hostname
        self._store = hs.get_datastores().main
        self._states = hs.get_storage_controllers().state
        self._rooms_with = rooms_with
        self._server_allowed = server_allowed
        self._clock_ms = clock_ms
        self._later = later
        #: Room and user -> when they sent the latest event that may show it.
        self._signs: dict[tuple[str, str], int] = {}
        self._working = False
        #: Space and user -> until when their server is not told again.
        self._told: dict[tuple[str, str], int] = {}

    async def check_event_for_spam(self, event: Any) -> Any:
        """Synapse asks this for every event that another server sends. If it failed for one,
        this server would do without that event and those that come with it."""
        try:
            await self._note(event)
        except Exception as e:  # Synapse raises for what cannot be the name of a server
            logger.info("passed over an event of somebody who may be out: %s", type(e).__name__)
        return NOT_SPAM

    async def _note(self, event: Any) -> None:
        server = server_of(event.sender)
        if (
            event.type != plan.MEMBER
            and server != self._server
            and not await self._store.is_host_joined(event.room_id, server)
            and len(self._signs) < MAX_SIGNS
        ):
            key = (event.room_id, event.sender)
            self._signs[key] = max(int(event.origin_server_ts), self._signs.get(key, 0))
            if not self._working:
                self._later("community_reminders", 0, self._work)

    async def _work(self) -> None:
        if self._working:
            return
        self._working = True
        try:
            while self._signs:
                (room_id, user_id), sent_ms = self._signs.popitem()
                try:
                    await self._look(room_id, user_id, sent_ms)
                except Exception as e:
                    logger.warning(
                        "could not tell a server again that its member was removed: %s",
                        type(e).__name__,
                    )
        finally:
            self._working = False

    async def _look(self, room_id: str, user_id: str, sent_ms: int) -> None:
        server = server_of(user_id)
        here = await self._removal(room_id, user_id)
        if here is None or here.origin_server_ts >= sent_ms or not self._server_allowed(server):
            return
        rooms = list(await self._rooms_with(room_id))
        now = self._clock_ms()
        self._told = {key: until for key, until in self._told.items() if until > now}
        if not rooms or (rooms[0], user_id) in self._told:
            return
        self._told[(rooms[0], user_id)] = now + AGAIN_MS
        found = [await self._removal(room, user_id) for room in rooms]
        ours = [event for event in found if event and server_of(event.sender) == self._server]
        transactions = self._hs.get_federation_sender()._transaction_manager
        for start in range(0, len(ours), MAX_EVENTS):
            batch = ours[start : start + MAX_EVENTS]
            await transactions.send_new_transaction(server, batch, [])
        if ours:
            logger.info("told a server again that its member was removed, in %d rooms", len(ours))

    async def _removal(self, room_id: str, user_id: str) -> Any | None:
        """The event that took a user out of a room that nobody of their server is in now."""
        if await self._store.is_partial_state_room(room_id):
            return None  # it is not known yet who is in it
        if await self._store.is_host_joined(room_id, server_of(user_id)):
            return None
        key = (plan.MEMBER, user_id)
        ids = await self._states.get_current_state_ids(room_id, StateFilter.from_types([key]))
        event = await self._store.get_event(ids.get(key, ""), allow_none=True)
        if event is None or event.content.get("membership") not in OUT:
            return None  # never here, or invited again: the invitation has to stay
        for _ in range(MAX_CHANGES):
            replaced = event.unsigned.get("replaces_state") or ""
            before = await self._store.get_event(replaced, allow_none=True)
            if before is None:
                return None
            if before.content.get("membership") == "join":
                return event
            event = before
        return None
