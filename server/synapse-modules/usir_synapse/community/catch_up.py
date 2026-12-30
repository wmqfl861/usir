# SPDX-License-Identifier: AGPL-3.0-only
"""Get what other servers have of a room and this one has not (for ``recovery``).

Synapse does that itself, up to a point. When it is sent an event and does not know what came
before, it asks for the ten events before it and leaves a gap where they begin: it takes the
state of the room at that point from the other server and merges it with the state that it has.
What a merge takes back of a community, its server brings back (``merges``), but only what it
has seen in effect, and of what is in the gap it has seen nothing.

Here no gap is left: the others are asked for everything back to what is here, and Synapse
takes these events one by one, as if each had just been sent, in the order in which this server
had them at first (``CatchUp._in_order``). What none of them has any more, because the first of
its users came in only later, is left out (``common.beginnings``). If they are too many, Synapse
gets the latest and does as it always does. People find the messages from before the gap when
they scroll back.

Pinned to Synapse 1.167; tests/community/test_synapse_two_servers.py and
tests/e2e/wp2/test_recovery.py run it on two servers.
"""

from __future__ import annotations

import logging
from collections.abc import Awaitable, Callable, Container, Iterable, Mapping
from contextvars import ContextVar
from dataclasses import dataclass, field
from typing import Any
from urllib.parse import quote

from canonicaljson import encode_canonical_json
from synapse.api.errors import HttpResponseException, RequestSendFailed
from synapse.handlers.worker_lock import NEW_EVENT_DURING_PURGE_LOCK_NAME
from synapse.http.client import BodyExceededMaxSize
from synapse.logging.context import make_deferred_yieldable
from synapse.types import UserID, create_requester
from synapse.types.state import StateFilter
from synapse.util.async_helpers import concurrently_execute, stop_cancellation, timeout_deferred
from synapse.util.iterutils import sorted_topologically
from synapse.util.retryutils import NotRetryingDestination
from twisted.internet import defer

from usir_synapse.common.beginnings import take_first
from usir_synapse.community.answers import SmallObject
from usir_synapse.community.remote import server_of

logger = logging.getLogger(__name__)

#: How long a server has for each answer, and for all that is missing of a room.
ANSWER_S = 8
ALL_ANSWERS_MS = 60_000
#: The version of every room of a community.
ROOM_VERSION = "12"
#: The most latest events that are taken from one answer; Synapse names up to 10.
MAX_LATEST = 20
#: Events asked for at once. Synapse gives no more.
PAGE = 100
#: The most memory for what one server gives, which is kept until it goes in. What an event
#: takes is about its length and so much for each of its values.
MAX_MEMORY = 32 * 1024 * 1024
VALUE_MEMORY = 200
#: How many events of a room Synapse refuses before no more are tried.
MOST_REFUSED = 100

#: Whether what is running right now is this server catching up: ``recovery`` holds back what
#: others send in the meantime, and not what this gets.
catching_up: ContextVar[bool] = ContextVar("usir_catching_up", default=False)

#: Events by their IDs, each with the server that gave it.
_Found = dict[str, tuple[str, Any]]


@dataclass
class Gained:
    """What asking the other servers about a room brought."""

    #: The servers that answered, to the end.
    answered: list[str] = field(default_factory=list)
    #: Those that did not, and may another time (``_may_later``). Any other has nothing to say
    #: about the room.
    silent: list[str] = field(default_factory=list)
    #: How many events were not here.
    events: int = 0


class CatchUp:
    def __init__(self, hs: Any, clock_ms: Callable[[], int]) -> None:
        self._hs = hs
        self._clock_ms = clock_ms

    async def room(
        self,
        room_id: str,
        user_id: str,
        servers: Iterable[str],
        most: int,
        *,
        insist: Container[str] = (),
    ) -> Gained:
        """Get what these servers have of a room that ``user_id`` of this server is in: from
        each all of it, if there is no more left to ask for after ``most`` events. ``insist``:
        ask these also when Synapse leaves them alone for a while, because they did not answer
        before."""
        latest, failed = await self._latest(room_id, user_id, servers, insist)
        gained = Gained(silent=[server for server, e in failed.items() if _may_later(e)])
        found: _Found = {}
        begun: _Found = {}
        ends: _Found = {}
        token = catching_up.set(True)
        try:
            for server, its_latest in latest.items():
                try:
                    new = its_latest - await self._here(its_latest) - found.keys()
                    events, before = await self._missing(server, room_id, new, most, found)
                except Exception as e:  # it stopped to answer
                    logger.warning("could not get what was missing: %s", type(e).__name__)
                    if _may_later(e):
                        gained.silent.append(server)
                    continue
                gained.answered.append(server)
                ends |= {event_id: events[event_id] for event_id in new & events.keys()}
                if before is not None:
                    (begun if before else found).update(events)
            if ends:
                gained.events = await self._take(room_id, begun | found, ends)
        finally:
            catching_up.reset(token)
        return gained

    async def rejoin(self, room_id: str, user_id: str, servers: Iterable[str]) -> bool | None:
        """Get a room back of which nothing is here any more, though ``user_id`` of this server
        is in there: they join once more, through one of these servers. Whether that worked;
        None if it did not and may another time, False if none of the servers has the room."""
        servers = list(servers)
        latest, failed = await self._latest(room_id, user_id, servers, insist=servers)
        for server in latest:
            try:
                await self._hs.get_room_member_handler().update_membership(
                    requester=create_requester(user_id),
                    target=UserID.from_string(user_id),
                    room_id=room_id,
                    action="join",
                    remote_room_hosts=[server],
                    ratelimit=False,
                )
                # Synapse goes on to get who is in the room; this waits for it.
                await self._hs.get_storage_controllers().state.get_current_state_ids(
                    room_id, StateFilter.from_types([("m.room.member", None)])
                )
            except Exception as e:
                logger.warning("could not join a room again that was lost: %s", type(e).__name__)
            else:
                return True
        # One that has trouble with the room (500) is in there.
        may_have_it = any(_may_later(e) or _sent_back(e) == 500 for e in failed.values())
        return None if latest or may_have_it else False

    async def _latest(
        self, room_id: str, user_id: str, servers: Iterable[str], insist: Container[str] = ()
    ) -> tuple[dict[str, set[str]], dict[str, Exception]]:
        """The latest events of a room as other servers have it, by the server, and what became
        of the question where there was no answer. A server names them to whoever wants to join,
        so it is asked for the join of somebody who is in the room already and does not join
        again. (Synapse has a question for just that, MSC4370, but does not answer it by
        default.)"""
        servers = list(servers)
        room, user = quote(room_id, safe=""), quote(user_id, safe="")
        latest: dict[str, set[str]] = {}
        failed: dict[str, Exception] = {}

        async def ask(server: str) -> None:
            try:
                answer = await self._hs.get_federation_transport_client().client.get_json(
                    server,
                    f"/_matrix/federation/v1/make_join/{room}/{user}",
                    args={"ver": ROOM_VERSION},
                    retry_on_dns_fail=False,
                    timeout=ANSWER_S * 1000,
                    ignore_backoff=server in insist,
                    parser=SmallObject(),
                )
                events = answer["event"]["prev_events"]
            except Exception as e:  # down, or not in the room
                logger.info("a server could not be asked about a room: %s", type(e).__name__)
                failed[server] = e
                return
            if isinstance(events, list) and len(events) <= MAX_LATEST:
                latest[server] = {event_id for event_id in events if isinstance(event_id, str)}

        await concurrently_execute(ask, servers, max(1, len(servers)))
        return (
            {server: latest[server] for server in servers if server in latest},
            {server: failed[server] for server in servers if server in failed},
        )

    async def _here(self, event_ids: Iterable[str]) -> set[str]:
        """Which of these this server has, not only as part of a room's state."""
        store = self._hs.get_datastores().main
        return set(await store.have_events_in_timeline(set(event_ids)))

    # -- what is missing -------------------------------------------------------

    async def _missing(
        self, server: str, room_id: str, latest: set[str], most: int, known: Container[str]
    ) -> tuple[_Found, set[str] | None]:
        """The events up to ``latest`` that are neither here nor ``known``, and what came before
        them that this server does not have either: another one may. None if it has more than
        this. Those from before anybody of this server was in the room are not missing."""
        first = await self._hs.get_datastores().main.get_min_depth(room_id) or 0
        found: _Found = {}
        wanted = set(latest)
        memory = 0
        until = self._clock_ms() + ALL_ANSWERS_MS
        while wanted:
            page = {
                event.event_id: event
                for event in await self._page(server, room_id, sorted(wanted)[:MAX_LATEST])
                if event.room_id == room_id
            }
            if not wanted & page.keys():
                break
            here = await self._here(
                before for event in page.values() for before in event.prev_event_ids()
            )
            older: set[str] = set()
            while wanted:
                event = page.get(event_id := wanted.pop())
                if event is None:
                    older.add(event_id)
                elif event.depth > first:
                    found[event_id] = (server, event)
                    memory += _memory(event)
                    before = set(event.prev_event_ids()) - here - found.keys()
                    wanted |= {event_id for event_id in before if event_id not in known}
            wanted = older
            if wanted and (len(found) >= most or memory > MAX_MEMORY or self._clock_ms() > until):
                return found, None
        return found, wanted

    async def _page(self, server: str, room_id: str, event_ids: list[str]) -> list[Any]:
        """These events and those before them, as many as fit in one answer."""
        client = self._hs.get_federation_client()
        return await self._within(client.backfill, server, room_id, PAGE, event_ids) or []

    async def _within(self, ask: Callable[..., Awaitable[Any]], *args: Any) -> Any:
        """For the requests that Synapse has no time limit for, and tries again and again: one
        that takes too long goes on by itself, and nobody waits for it."""
        failures: list[Exception] = []

        async def asking() -> Any:
            try:
                return await ask(*args)
            except Exception as e:  # Synapse would only write it down
                failures.append(e)

        asked = self._hs.run_as_background_process("usir_community_catch_up", asking)
        clock = self._hs.get_clock()
        answer = await make_deferred_yieldable(
            timeout_deferred(deferred=stop_cancellation(asked), timeout=ANSWER_S, clock=clock)
        )
        if failures:
            raise failures[0]
        return answer

    # -- having Synapse take it ------------------------------------------------

    async def _take(self, room_id: str, found: _Found, ends: _Found) -> int:
        """Have Synapse take these events, and then the latest that are still not here, for
        which it asks for what came before itself. How many it took."""
        taken = refused = 0
        # It holds this lock as well where it takes what other servers send: the room is not
        # purged meanwhile.
        async with self._hs.get_worker_locks_handler().acquire_read_write_lock(
            NEW_EVENT_DURING_PURGE_LOCK_NAME, room_id, write=False
        ):
            for event_id in self._in_order({i: event for i, (_, event) in found.items()}):
                if refused > MOST_REFUSED:
                    break
                server, event = found[event_id]
                before = set(event.prev_event_ids())
                if before <= await self._here(before):
                    took = await self._took(server, event)
                else:
                    took = await take_first(self._hs, server, event)
                taken, refused = taken + took, refused + (not took)
            for event_id in ends.keys() - await self._here(ends):
                taken += await self._took(*ends[event_id])
        return taken

    async def _took(self, server: str, event: Any) -> bool:
        try:
            await self._hs.get_federation_event_handler().on_receive_pdu(server, event)
        except Exception as e:
            logger.warning("an event that was missing was refused: %s", type(e).__name__)
            return False
        return True

    def _in_order(self, events: Mapping[str, Any]) -> list[str]:
        """Each after those that it follows, and otherwise as they came here at first. An event
        of this server shows what it had by then: so whatever one of its events follows comes
        before what only a later one does. What none of them follows comes last, and has to
        hold against all that was decided here, as one has that comes too late."""
        before = {event_id: event.prev_event_ids() for event_id, event in events.items()}
        place = {event_id: n for n, event_id in enumerate(sorted_topologically(events, before))}
        ours = [i for i in place if server_of(events[i].sender) == self._hs.hostname]
        in_order: dict[str, None] = {}
        for end in [*ours, *place]:
            followed: set[str] = set()
            wanted = [end]
            while wanted:
                event_id = wanted.pop()
                if event_id in place and event_id not in in_order and event_id not in followed:
                    followed.add(event_id)
                    wanted += before[event_id]
            in_order |= dict.fromkeys(sorted(followed, key=place.__getitem__))
        return list(in_order)


def _sent_back(e: Exception) -> int | None:
    """The HTTP status that a server sent back instead of an answer."""
    cause: BaseException = e.inner_exception if isinstance(e, RequestSendFailed) else e
    return cause.code if isinstance(cause, HttpResponseException) else None


def _may_later(e: Exception) -> bool:
    """Whether a server that did not answer a question about a room may do so another time: it
    could not be reached, was too busy, or could not get this server's keys (401), which has
    just started. One that is not in the room says so. One that fails at the question (500) has
    trouble with that room, and would again, every time that it is asked."""
    if (code := _sent_back(e)) is not None:
        return code in (401, 429) or code > 500
    if isinstance(e, RequestSendFailed):  # it answered, if with something else or too much
        return not isinstance(e.inner_exception, (ValueError, BodyExceededMaxSize))
    return isinstance(e, (NotRetryingDestination, defer.TimeoutError))


def _memory(event: Any) -> int:
    written = encode_canonical_json(event.get_pdu_json())
    return len(written) + VALUE_MEMORY * sum(written.count(mark) for mark in (b",", b"[", b"{"))
