# SPDX-License-Identifier: AGPL-3.0-only
"""Tells the other server that somebody here declined an invitation or took back an application,
and tells it later if it is away.

As long as nobody of this server is in a room, no server sends the others what its users do
there. To decline, this one asks a server that is in the room for a leave event, signs it and
hands it back (make_leave, send_leave). Synapse asks the server of whoever invited, once. If that
one is away it notes the leave here and never mentions it again, and whoever invited goes on
waiting for an answer. That an application (a knock) is taken back it tells nobody at all: "we
don't know which homeserver to send it to".

Here the server of whoever invited is told of the one, and that of whoever created the room, where
the applications to a community go, of the other. The app waits for that, for ``TIMEOUT_S`` at
most. After that the leave is noted here, as Synapse does it, and the other server is told once
Synapse does not leave it alone any more: it said hello (``common.reconnect``), or it is time to
try again. What is still to be told is in the database as well, for the next start.

What is not true any more is not told: somebody was invited again meanwhile, has applied again or
is in the room by now.

Where others of this server are in the room, a leave goes to everybody by itself, unless what it
follows is not part of the room here:

- an invitation, if the other server went away right after it. If they were in there before,
  Synapse takes their leave for the one from back then, and does nothing.
- an application, after the first of this server came in, until the other server has said who else
  is in there. If that room takes no applications any more, Synapse refuses the leave.

These leave as if nobody was in there. Whoever is told then passes that on to everybody but this
server, which has it; so here it is taken in as if it had come from there.

Not part of the module API: pinned together with Synapse 1.167.1 (requirements-dev.txt).
tests/community/test_synapse_two_servers.py and tests/e2e/wp2/test_federation.py run it on real
servers.
"""

from __future__ import annotations

import logging
from collections.abc import Mapping
from dataclasses import dataclass
from functools import partial
from typing import TYPE_CHECKING, Any
from urllib.parse import quote

from synapse.api.errors import HttpResponseException, RequestSendFailed
from synapse.events import make_event_from_dict
from synapse.http.matrixfederationclient import JsonParser
from synapse.logging.context import make_deferred_yieldable, run_in_background
from synapse.util.async_helpers import concurrently_execute, timeout_deferred
from synapse.util.retryutils import NotRetryingDestination

from usir_synapse.common.reconnect import server_that_answers

if TYPE_CHECKING:
    from usir_synapse.common.context import ModuleContext

logger = logging.getLogger(__name__)

TASK = "withdrawals"

#: The app waits while another server is told.
TIMEOUT_S = 10
#: How often it is looked whether one that was away is back, how long it has for an answer then,
#: and how many are asked at a time.
LOOK_MS = 10_000
ANSWER_MS = 10_000
AT_ONCE = 10
#: One that is there and still cannot be told is not asked more often than this.
MOST_TRIES = 5
#: What is older than this at a start is not told any more, and not kept.
KEPT_MS = 30 * 24 * 3_600_000


class _Template(JsonParser):
    """The leave event that the other server would take."""

    MAX_RESPONSE_SIZE = 256 * 1024


@dataclass
class _Leave:
    """One that is noted here only."""

    #: The invitation or the application that it follows.
    asked: str
    room_id: str
    user_id: str
    content: dict[str, Any]
    #: Whoever would take it, and was not there so far.
    server: str
    tries: int = 0


class Withdrawals:
    def __init__(self, ctx: ModuleContext) -> None:
        self._ctx = ctx
        self._hs: Any = getattr(ctx.api, "_hs", None)
        #: By the event's ID.
        self._untold: dict[str, _Leave] = {}
        self._looked_up = False

    def _is_in_use(self) -> bool:
        """Other processes leave this to the main one. Or it is a test double of ModuleApi."""
        return self._ctx.is_main_process and hasattr(self._hs, "should_send_federation")

    def install(self) -> None:
        if self._is_in_use():
            members = self._hs.get_room_member_handler()
            members.remote_reject_invite = members.remote_rescind_knock = self._decline
            members._get_out_of_band_invite = partial(
                self._not_in_the_room, members._get_out_of_band_invite
            )
            members._can_leave_with_room_event = partial(
                self._can_leave, members._can_leave_with_room_event
            )

    def start(self) -> None:
        if self._is_in_use():
            self._ctx.tasks.every(TASK, LOOK_MS, self.look)

    async def _decline(
        self, event_id: str, txn_id: str | None, requester: Any, content: dict[str, Any]
    ) -> tuple[str, int]:
        """Who was invited with this event, or applied with it, leaves."""
        asked = await self._hs.get_datastores().main.get_event(event_id)
        server = self._whom_to_tell(asked)
        if server is not None:
            tell = self._hs.get_federation_handler().do_remotely_reject_invite
            telling = run_in_background(tell, [server], asked.room_id, asked.state_key, content)
            try:
                told, position = await make_deferred_yieldable(
                    timeout_deferred(
                        deferred=telling, timeout=TIMEOUT_S, clock=self._hs.get_clock()
                    )
                )
                self._becomes_part_of_the_room(server, told)
                return str(told.event_id), int(position)
            except Exception as e:
                logger.info("another server is not told of a leave yet: %s", type(e).__name__)
        note = self._hs.get_room_member_handler()._generate_local_out_of_band_leave
        leave_id, position = await note(asked, txn_id, requester, content)
        if server is not None:
            leave = _Leave(event_id, asked.room_id, asked.state_key, content, server)
            self._untold[leave_id] = leave
            # The app does not wait for this, and it cannot undo what is done.
            self._ctx.api.run_as_background_process(
                "usir_withdrawals_write",
                self._write,
                "INSERT INTO usir_common_withdrawals VALUES (?, ?, ?)",
                leave_id,
                server,
                self._ctx.clock_ms(),
            )
        return str(leave_id), int(position)

    def _whom_to_tell(self, asked: Any) -> str | None:
        server = server_that_answers(asked)
        return server if server is not None and self._may_tell(server) else None

    def _may_tell(self, server: str) -> bool:
        return server != self._hs.hostname and self._ctx.policy.server_allowed(server)

    async def _not_in_the_room(self, find: Any, user_id: str, room_id: str) -> Any:
        """The invitation of this user that is not part of the room here, or their application."""
        if (invitation := await find(user_id, room_id)) is not None:
            return invitation
        store = self._hs.get_datastores().main
        last = store.get_local_current_membership_for_user_in_room
        membership, event_id = await last(user_id, room_id)
        if membership != "knock":
            return None
        knock = await store.get_event(event_id, allow_none=True)
        return knock if knock and knock.internal_metadata.is_out_of_band_membership() else None

    async def _can_leave(
        self, can: Any, user_id: str, room_id: str, state_ids: Mapping[Any, str], *args: Any
    ) -> bool:
        """Whether somebody leaves by themselves, since others of this server are in there."""
        before = state_ids.get(("m.room.member", user_id))
        if before is not None:
            event = await self._hs.get_datastores().main.get_event(before, allow_none=True)
            if event is not None and event.membership == "leave":
                return False
        return bool(await can(user_id, room_id, state_ids, *args))

    async def look(self) -> None:
        """Every ``LOOK_MS``: who of those that are still to be told is back?"""
        if not self._looked_up:
            await self._look_up()

        async def settle(leave_id: str) -> None:
            if await self._is_settled(leave_id, self._untold[leave_id]):
                await self._forget(leave_id)
                del self._untold[leave_id]

        await concurrently_execute(settle, list(self._untold), AT_ONCE)

    async def _look_up(self) -> None:
        """What was still to be told when this server was stopped."""

        def read(txn: Any) -> list[tuple[str, str]]:
            long_ago = self._ctx.clock_ms() - KEPT_MS
            txn.execute("DELETE FROM usir_common_withdrawals WHERE since_ts < ?", (long_ago,))
            txn.execute("SELECT event_id, server FROM usir_common_withdrawals")
            return list(txn.fetchall())

        rows = await self._ctx.api.run_db_interaction("usir_common_withdrawals", read)
        events = await self._hs.get_datastores().main.get_events([row[0] for row in rows])
        for leave_id, server in rows:
            if (event := events.get(leave_id)) is None:  # deleted: nothing says who it was
                await self._forget(leave_id)
                continue
            [asked] = event.prev_event_ids()
            self._untold[leave_id] = _Leave(
                asked, event.room_id, event.state_key, dict(event.content), server
            )
        self._looked_up = True

    async def _forget(self, leave_id: str) -> None:
        await self._write("DELETE FROM usir_common_withdrawals WHERE event_id = ?", leave_id)

    async def _write(self, sql: str, *args: Any) -> None:
        def write(txn: Any) -> None:
            txn.execute(sql, args)

        await self._ctx.api.run_db_interaction("usir_common_withdrawals", write)

    async def _is_settled(self, leave_id: str, leave: _Leave) -> bool:
        """Whether nobody is to be told any more, after the other server was asked."""
        if not await self._is_the_last(leave_id, leave):
            return True
        if not self._may_tell(leave.server):  # the operator has blocked it since
            return True
        try:
            await self._tell(leave_id, leave)
        except Exception as e:
            if _is_away(e):
                return False
            leave.tries += 1
            # The first is a refusal: there is nothing to decline any more, or that server does
            # not know the room.
            return isinstance(e, HttpResponseException) or leave.tries >= MOST_TRIES
        return True

    async def _is_the_last(self, leave_id: str, leave: _Leave) -> bool:
        """Whether nothing came after it. Synapse may have deleted all it had of the room."""
        store = self._hs.get_datastores().main
        find = store.get_local_current_membership_for_user_in_room
        _, last = await find(leave.user_id, leave.room_id)
        if last != leave.asked:
            return last in (None, leave_id)
        # Somebody else of this server came into the room, or the invitation did, and so this user
        # is invited as if they had not declined. Unless they have applied since.
        ids = await store.get_membership_event_ids_for_user(leave.user_id, leave.room_id)
        events = (await store.get_events(ids)).values()
        newest = max(events, key=lambda e: e.internal_metadata.stream_ordering or 0)
        return bool(newest.event_id == leave_id)

    async def _tell(self, leave_id: str, leave: _Leave) -> None:
        # Synapse's own request goes out even to a server that did not answer a moment ago, and
        # if this one does not either, nobody notes it. After this one Synapse leaves it alone,
        # each time for longer, and then does not even ask.
        whose = f"{quote(leave.room_id, '')}/{quote(leave.user_id, '')}"
        await self._hs.get_federation_http_client().get_json(
            leave.server,
            f"/_matrix/federation/v1/make_leave/{whose}",
            timeout=ANSWER_MS,
            parser=_Template(),
        )
        _, event, _ = await self._hs.get_federation_handler()._make_and_verify_event(
            [leave.server], leave.room_id, leave.user_id, "leave", content=leave.content
        )
        if await self._is_the_last(leave_id, leave):  # they were not invited again just now
            await self._hs.get_federation_client().send_leave([leave.server], event)
            logger.info("another server is told of a leave now that it is back")
            self._becomes_part_of_the_room(leave.server, event)

    def _becomes_part_of_the_room(self, server: str, leave: Any) -> None:
        """Here, if others of this server are in there."""

        async def take_in() -> None:
            if await self._hs.get_datastores().main.is_host_joined(
                leave.room_id, self._hs.hostname
            ):
                event = make_event_from_dict(leave.get_pdu_json(), leave.room_version)
                await self._hs.get_federation_event_handler().on_receive_pdu(server, event)

        self._ctx.api.run_as_background_process("usir_withdrawals_take_in", take_in)


def _is_away(e: Exception) -> bool:
    """Synapse leaves that server alone for a while, from now on or already."""
    return isinstance(e, NotRetryingDestination) or (
        isinstance(e, RequestSendFailed) and e.can_retry
    )
