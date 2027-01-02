# SPDX-License-Identifier: AGPL-3.0-only
"""Says hello to the other servers once this one is back, so that they send at once what was
written while it was away.

Whom a server cannot reach, it leaves alone for longer and longer: Synapse tries again after 10
minutes, then after another 20, 40, and so on. So a server that was off for a night may get
nothing for hours after it is up again. Its people see what they saw the evening before, and
nobody tells them. That is over as soon as one of them writes something: whatever another server
hears from this one, it goes on sending (``Authenticator.authenticate_request``). What this server
could not send waits in the same way, until it reaches the other one.

So it does not wait for somebody to write. It sends an empty transaction, which every Matrix
server takes, to each server that has somebody in a room with somebody of this one, or somebody
who is invited to such a room or has applied for it (``common.withdrawals``), or an answer for
somebody of this one who is invited to a room there or has applied for one

* soon after every start,
* once it was cut off from the others and is not any more. To find that out it says hello to one
  of them every few minutes, and if three do not answer, every minute until one does, and
* once its database was away or could not store what they sent (``common.unstored``), and that
  is over for a minute. Whoever sent something meanwhile was refused.

What was written here right before it stopped goes out as well. Synapse looks for that only when
somebody writes something else.

One thing more would keep them apart: where a server is, others read on its website
(``/.well-known/matrix/server``), and that they could not, as it was away or they had no network
themselves, Synapse remembers for an hour. Until then it tries another port, which our servers
do not listen on. Here it remembers that for two minutes only, as it does when it had read it
not long before.

Two things more go wrong in Synapse while another server is away:

* What this server sends to that one for the first time ever can get lost. Synapse notes up to
  where the other one has everything. Once it has given up on it for more than an hour, or was
  started again itself, it sends what came after that. But where nothing is noted yet, it takes
  it that nothing is missing. So the first message to somebody there, or that somebody has left
  a room there, arrives only when something else is written in the same room. Here it then sends
  everything from the first on.
* Who wants to join a room there, or applies for one, is refused without asking that server, for
  as long as this one leaves it alone. Here it is asked, after those that do answer: somebody
  waits for it.

Not part of the module API: pinned together with Synapse 1.167.1 (requirements-dev.txt).
tests/community/test_synapse_two_servers.py runs it on real servers.
"""

from __future__ import annotations

import logging
from collections import deque
from collections.abc import Awaitable, Callable, Iterable, Mapping
from copy import copy
from functools import partial
from typing import TYPE_CHECKING, Any

from synapse.api.errors import HttpResponseException
from synapse.http.federation import well_known_resolver
from synapse.http.matrixfederationclient import JsonParser
from synapse.storage.engines import PostgresEngine
from synapse.types import UserID
from synapse.util.async_helpers import concurrently_execute
from synapse.util.retryutils import filter_destinations_by_retry_limiter

from usir_synapse.common.policy import server_of

if TYPE_CHECKING:
    from usir_synapse.common.context import ModuleContext

logger = logging.getLogger(__name__)

TASK, AT_START, AGAIN = "reconnect", "reconnect_at_start", "reconnect_again"

#: Synapse has just begun to listen.
START_MS = 3_000
#: How often it is looked whether it is time to ask somebody. While nobody answers it is.
LOOK_MS = 60_000
#: How often one of the others is asked otherwise, how many if the first ones do not answer, and
#: how long each has for it.
ASK_MS = 5 * 60_000
MOST_ASKED = 3
ANSWER_MS = 10_000
#: Who did not answer when all were greeted is greeted again after this time, and after five
#: times as long each time, up to the last.
AGAIN_MIN_MS = 60_000
AGAIN_MAX_MS = 25 * 60_000
#: All of them begin to send at once. So many are greeted at a time, each with a pause after it:
#: twenty in a second.
AT_ONCE = 10
PAUSE_S = 0.5
#: While nobody of another server is in any room, how often it is looked for some.
NOBODY_MS = 3_600_000

#: The servers of all who are in a room with somebody of this one, or may come in.
OTHERS = """
    SELECT DISTINCT substr(state_key, %s(state_key, ':') + 1)
    FROM current_state_events
    WHERE type = 'm.room.member' AND membership IN ('join', 'invite', 'knock') AND room_id IN (
        SELECT room_id FROM local_current_membership WHERE membership = 'join'
    )
"""

#: The users of this server who are invited to a room or have applied for one, the last first.
WAITING = """
    SELECT event_id FROM local_current_membership WHERE membership IN ('invite', 'knock')
    ORDER BY event_stream_ordering DESC LIMIT 1000
"""

#: Synapse notes the newest event of each room that is for a server; the oldest of these.
FIRST = """
    SELECT stream_ordering, event_id FROM destination_rooms JOIN events USING (stream_ordering)
    WHERE destination = ? ORDER BY stream_ordering LIMIT 1
"""


class _Answer(JsonParser):
    """It says ``{"pdus": {}}``."""

    MAX_RESPONSE_SIZE = 64 * 1024


class _Insistent:
    """Synapse's client for other servers, which asks them even if they just did not answer."""

    def __init__(self, client: Any) -> None:
        self._client = client

    async def get_json(self, *args: Any, **options: Any) -> Any:
        return await self._client.get_json(*args, **{**options, "ignore_backoff": True})


def _say_something(txn: Any) -> None:
    txn.execute("SELECT 1")


def server_that_answers(event: Any) -> str | None:
    """That of whoever invited somebody of this server to a room or, for an application, that of
    whoever created the room, where it went. The second is only what another server says, unsigned
    and unchecked: nothing relies on it."""
    if event.membership == "invite":
        return server_of(event.sender)
    state = event.unsigned.get("knock_room_state")
    for stripped in state if isinstance(state, list | tuple) else ():
        if isinstance(stripped, Mapping) and stripped.get("type") == "m.room.create":
            creator = stripped.get("sender")
            if isinstance(creator, str) and UserID.is_valid(creator):
                return server_of(creator)
    return None


class Reconnect:
    def __init__(self, ctx: ModuleContext) -> None:
        self._ctx = ctx
        self._hs: Any = getattr(ctx.api, "_hs", None)
        #: Nobody answers, so far as it was asked.
        self._cut_off = False
        #: Who is asked whether this server is cut off, in turn: those who answered when all were
        #: greeted, or else all of them.
        self._in_turn: deque[str] = deque()
        #: When somebody is asked next.
        self._next_ts = 0
        #: The database failed since the last look, or at that one.
        self._failed, self._failing = False, False

    def install(self) -> None:
        if not hasattr(self._hs, "should_send_federation"):
            return  # a test double of ModuleApi
        a_while = well_known_resolver.WELL_KNOWN_DOWN_CACHE_PERIOD
        well_known_resolver.WELL_KNOWN_INVALID_CACHE_PERIOD = a_while
        federation = self._hs.get_federation_client()
        insistent = copy(federation.transport_layer)
        insistent.client = _Insistent(insistent.client)
        federation.transport_layer.make_membership_event = insistent.make_membership_event
        ask = federation.make_membership_event
        federation.make_membership_event = partial(self._ask_all, ask)
        if self._hs.should_send_federation():
            store = self._hs.get_datastores().main
            noted = store.get_destination_last_successful_stream_ordering
            store.get_destination_last_successful_stream_ordering = partial(self._sent, noted)

    def start(self) -> None:
        if not (self._ctx.is_main_process and hasattr(self._hs, "should_send_federation")):
            return
        if self._hs.should_send_federation():
            written = self._hs.get_datastores().main.get_room_max_token()
            self._hs.get_federation_sender().notify_new_events(written)
        self._ctx.tasks.every(TASK, LOOK_MS, self.look)
        self._ctx.tasks.later(AT_START, START_MS, self.greet_all)

    async def _ask_all(
        self, ask: Callable[..., Awaitable[Any]], servers: Iterable[str], *args: Any, **options: Any
    ) -> Any:
        """For a join, an application, a leave. Who did not answer last is asked last, and no more
        than ``MOST_ASKED`` of these: each may take 20 seconds."""
        servers = list(dict.fromkeys(servers))
        there = await filter_destinations_by_retry_limiter(
            servers, self._hs.get_clock(), self._hs.get_datastores().main
        )
        silent = [server for server in servers if server not in there]
        servers = [server for server in servers if server in there] + silent[:MOST_ASKED]
        return await ask(servers, *args, **options)

    async def _sent(self, noted: Callable[[str], Awaitable[int | None]], server: str) -> int | None:
        """Up to where another server was sent everything. None: it was sent nothing yet, and
        Synapse has in memory what it will send."""
        if (last := await noted(server)) is not None:
            return last

        def read(txn: Any) -> list[tuple[int, str]]:
            txn.execute(FIRST, (server,))
            return list(txn.fetchall())

        rows = await self._ctx.api.run_db_interaction("usir_common_first", read)
        queue = self._hs.get_federation_sender()._per_destination_queues.get(server)
        if not rows or (queue is not None and rows[0][1] in queue._pending_pdus):
            return None
        return rows[0][0] - 1

    def database_failed(self) -> None:
        """It could not store what another server sent."""
        self._failed = True

    async def _database_works(self) -> bool:
        """It did since the last look, and does now."""
        failed, self._failed = self._failed, False
        try:
            await self._ctx.api.run_db_interaction("usir_common_works", _say_something)
        except Exception as e:  # Synapse's own work will fail as well, and say more
            logger.info("the database is away: %s", type(e).__name__)
            return False
        return not failed

    async def look(self) -> None:
        """Every ``LOOK_MS``: is this server cut off from the others, or not any more? And did its
        database fail, and works again?"""
        if not await self._database_works():
            self._failing = True
            return
        if self._failing:
            await self.greet_all()
            self._failing = False
            return
        now = self._ctx.clock_ms()
        if now < self._next_ts:
            return
        if not self._in_turn:
            await self.greet_all()
            return
        self._next_ts = now + ASK_MS
        for _ in range(min(MOST_ASKED, len(self._in_turn))):
            server = self._in_turn[0]
            self._in_turn.rotate(-1)
            if await self._greet(server):
                if self._cut_off:
                    await self.greet_all()
                return
        if not self._cut_off:
            logger.info("no other server answers")
        self._cut_off, self._next_ts = True, now

    async def greet_all(self) -> None:
        self._next_ts = self._ctx.clock_ms() + NOBODY_MS  # not twice at the same time
        servers = await self._others()
        answered = await self._greet_each(servers)
        if servers:
            logger.info("said hello to %d servers, %d answered", len(servers), len(answered))
        self._cut_off = bool(servers) and not answered
        self._in_turn = deque(answered or servers)
        wait_ms = 0 if self._cut_off else ASK_MS if servers else NOBODY_MS
        self._next_ts = self._ctx.clock_ms() + wait_ms
        if answered:  # else ``look`` goes on
            self._later(servers, answered, AGAIN_MIN_MS)

    def _later(self, servers: list[str], answered: list[str], wait_ms: int) -> None:
        """The network may have come back just then, or theirs."""
        if (left := sorted(set(servers) - set(answered))) and wait_ms <= AGAIN_MAX_MS:
            self._ctx.tasks.later(AGAIN, wait_ms, partial(self._greet_again, left, wait_ms * 5))

    async def _greet_again(self, servers: list[str], next_ms: int) -> None:
        self._later(servers, await self._greet_each(servers), next_ms)

    async def _greet_each(self, servers: list[str]) -> list[str]:
        """Those who answered."""
        answered = []

        async def greet(server: str) -> None:
            if await self._greet(server):
                answered.append(server)
            await self._ctx.api.sleep(PAUSE_S)

        await concurrently_execute(greet, servers, AT_ONCE)
        return answered

    async def _greet(self, server: str) -> bool:
        """Whether it answered, and be it with a refusal. Its proxy may answer that it is not there
        (502), or it has too much to do (429): then Synapse raises the same as if nobody had.
        """
        now = self._ctx.clock_ms()
        hello = {"origin": self._hs.hostname, "origin_server_ts": now, "pdus": [], "edus": []}
        try:
            await self._hs.get_federation_http_client().put_json(
                server,
                # Synapse counts up from the time of its start: none of its own has such an ID.
                f"/_matrix/federation/v1/send/usir-hello-{now}",
                data=hello,
                timeout=ANSWER_MS,
                ignore_backoff=True,
                parser=_Answer(),
            )
        except HttpResponseException:
            return True
        except Exception as e:  # it cannot be reached
            logger.debug("no answer to a hello: %s", type(e).__name__)
            return False
        return True

    async def _others(self) -> list[str]:
        def read(txn: Any) -> tuple[list[str], list[str]]:
            postgres = isinstance(getattr(txn, "database_engine", None), PostgresEngine)
            txn.execute(OTHERS % ("strpos" if postgres else "instr"))
            servers = [row[0] for row in txn.fetchall()]
            txn.execute(WAITING)
            return servers, [row[0] for row in txn.fetchall()]

        servers, waiting = await self._ctx.api.run_db_interaction("usir_common_others", read)
        events = await self._hs.get_datastores().main.get_events_as_list(waiting)
        others = {*servers, *filter(None, map(server_that_answers, events))}
        allowed = self._ctx.policy.server_allowed
        return sorted(s for s in others if s != self._hs.hostname and allowed(s))
