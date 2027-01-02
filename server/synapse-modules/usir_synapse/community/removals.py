# SPDX-License-Identifier: AGPL-3.0-only
"""A server whose last member was removed from a room gets to know it, and when the last user of
this server left one, the others do.

A removal reaches the member's server like any other event, as long as that server is there.
One that was down for more than an hour, or was down while this server was restarted, is sent
one event of each room by Synapse 1.167, and that need not be the removal. And it can take an
event only with everything that came before, but gets no answer when it asks for that: nobody
of it is in the room any more. So it drops what it was sent. The user stays in the community
on their own server, sees it as it was and writes into it, and nobody gets that
(docs/verification/04-community-consistency.md, finding 19).

Here a server that is not in a room any more is sent the last event that was meant for it,
which is the removal. And in the rooms of communities, of this server and of others, a server
that asks what came before the removal of its member gets what it needs and no more. All of
that is from the time when the member was in the room, and most of it was on its way to that
server:

- the last events before the removal, as many as Synapse gives with one answer (20);
- for ``GRANT_MS`` after that, these events one by one and the state of the room before them,
  whose events have to be older than the removal;
- what allowed the removal: the levels, and that whoever made it is a member.

A server whose user is taken out right after they came in does not have all of the room by then:
Synapse answers a join without the list of members, and the other server asks for that next.
Without the list it cannot check the removal and drops it, and the user stays in there on their
own server. So for ``GRANT_MS`` after a join their server gets the state of the room before that
join, whether they are still in there or not. It is what the answer to the join is made of.

Whoever removed them may not have seen them come in. If the join was here in time, that removal is
like any other. If it came too late it counts for nothing here, but Synapse has answered it, and
they are in there on their own server. That hears of the removal only if it follows nothing else
than the join did, and then of no more than that.

When the last user of this server leaves a room, in turn, this server does not know any more who
else is in there, and Synapse answers nobody about it. Another server that was down just then is
sent the leave alone, as above, and cannot take it if others of this server left shortly before,
or wrote something: there, they stay in the community for good, are shown and counted, and what
is written goes to their devices too. So a server that had somebody in the room when they left
gets the same about that leave as about a removal.

It cannot go further back than that, nor see anything newer. Events that the room's history
visibility keeps from the server come without their content, as always. ``reminders`` and
``introductions`` send the removal once more to a server that lost it.

Pinned to Synapse 1.167; tests/e2e/wp2/test_missed_removals.py runs it on two servers.
"""

from __future__ import annotations

import logging
from collections import OrderedDict
from collections.abc import Awaitable, Callable, Iterable, Iterator, Sequence
from contextlib import contextmanager
from contextvars import ContextVar
from dataclasses import dataclass
from typing import Any

from synapse.federation.sender import per_destination_queue

from usir_synapse.community import plan
from usir_synapse.community.remote import server_of

logger = logging.getLogger(__name__)

#: The other server asks for the state right after it got the events.
GRANT_MS = 600_000

_visible_to = per_destination_queue.filter_events_for_server


async def _to_send(
    storage: Any,
    target_server_name: str,
    local_server_name: str,
    events: Sequence[Any],
    **how: Any,
) -> list[Any]:
    """Which of a room's newest events a server that missed them is sent: none if nobody of it
    is in there. Synapse then sends the last one that was meant for that server."""
    there = {
        room_id
        for room_id in {event.room_id for event in events}
        if await storage.main.is_host_joined(room_id, target_server_name)
    }
    events = [event for event in events if event.room_id in there]
    return list(await _visible_to(storage, target_server_name, local_server_name, events, **how))


def _place(event: Any) -> int:
    """Where this server stored it, in the order of all its events."""
    return int(event.internal_metadata.stream_ordering or 0)


@dataclass(frozen=True)
class _Grant:
    """What a server may ask for because of a removal or a join."""

    until_ms: int
    #: The events it was told about, and those right before them.
    events: frozenset[str]
    #: State events have to lie before this place.
    before: int

    def covers(self, event: Any) -> bool:
        older = event.is_state() and 0 < _place(event) < self.before
        return older or event.event_id in self.events


class _Grants:
    def __init__(self, clock_ms: Callable[[], int]) -> None:
        self._clock_ms = clock_ms
        #: By server and room, then by the removal or the join. Who got the latest is at the end.
        self._held: OrderedDict[tuple[str, str], dict[str, _Grant]] = OrderedDict()

    def __len__(self) -> int:
        return len(self._held)

    def add(self, server_name: str, cause: Any, grant: _Grant) -> None:
        now, key = self._clock_ms(), (server_name, cause.room_id)
        while self._held:
            first = next(iter(self._held))
            if self.of(*first):
                break
            del self._held[first]
        others = {c: g for c, g in self._held.pop(key, {}).items() if g.until_ms > now}
        self._held[key] = others | {cause.event_id: grant}

    def of(self, server_name: str, room_id: str) -> list[_Grant]:
        now = self._clock_ms()
        held = self._held.get((server_name, room_id), {}).values()
        return [grant for grant in held if grant.until_ms > now]

    def may_ask_about(self, server_name: str, room_id: str, event_id: str) -> bool:
        """Whether the server may ask about the room at this event."""
        return any(event_id in grant.events for grant in self.of(server_name, room_id))


@dataclass(frozen=True)
class _Removal:
    """What took a user out of a room, and what their server may hear of it."""

    event: Any
    #: How many of the events before it; None: as many as Synapse gives.
    most: int | None
    #: State events have to lie before this place.
    before: int


def _near(told: Iterable[Any]) -> frozenset[str]:
    """The IDs of these events and of those right before them."""
    return frozenset(
        event_id for event in told for event_id in (event.event_id, *event.prev_event_ids())
    )


def install(api: Any, of_community: Callable[[str], Awaitable[bool]]) -> None:
    """``of_community``: whether a room is a space or a channel of a community, of this
    server or of another one."""
    hs = getattr(api, "_hs", None)
    if hs is None:
        return  # a test double of ModuleApi
    clock, store = hs.get_clock(), hs.get_datastores().main
    guard, handler = hs.get_event_auth_handler(), hs.get_federation_handler()
    server = hs.get_federation_server()
    assert_in_room = guard.assert_host_in_room
    events_before, one_event = handler.on_get_missing_events, handler.get_persisted_pdu
    state_ids, whole_state = server.on_state_ids_request, server.on_room_state_request
    auth_chain = server.on_event_auth

    grants = _Grants(clock.time_msec)
    #: The room and the server that is answered right now though nobody of it is in there.
    let_in: ContextVar[tuple[str, str] | None] = ContextVar("usir_let_in", default=None)

    async def assert_host_in_room(
        room_id: str, host: str, allow_partial_state_rooms: bool = False
    ) -> None:
        if let_in.get() != (room_id, host):
            await assert_in_room(room_id, host, allow_partial_state_rooms)

    @contextmanager
    def letting_in(room_id: str, host: str) -> Iterator[None]:
        token = let_in.set((room_id, host))
        try:
            yield
        finally:
            let_in.reset(token)

    async def removal_of(origin: str, room_id: str, event_ids: list[str]) -> _Removal | None:
        """The event asked about, if it took a user of that server out of the room, or if with it
        a user of this one left and nobody else of this one is in there."""
        if len(event_ids) != 1 or await store.is_host_joined(room_id, origin):
            return None
        event = await store.get_event(event_ids[0], allow_none=True)
        if (
            event is None
            or event.room_id != room_id
            or event.type != plan.MEMBER
            or event.content.get("membership") not in ("leave", "ban")
            or await store.is_partial_state_room(room_id)
        ):
            return None
        if event.sender == event.state_key and server_of(event.sender) == hs.hostname:
            saw_it = await was_there_when_all_had_left(origin, event)
            return _Removal(event, None, _place(event)) if saw_it else None
        if (
            server_of(event.state_key) != origin
            or server_of(event.sender) == origin  # that server has its own events
            or not await of_community(room_id)
        ):
            return None
        before = await store.get_event(event.unsigned.get("replaces_state") or "", allow_none=True)
        if before is not None and before.content.get("membership") == "join":
            return _Removal(event, None, _place(event))
        # Whoever wrote it did not see them in the room. Either they were not in there, or they
        # came in just then.
        join = await join_beside(origin, event)
        if join is None:
            return None
        if not join.internal_metadata.is_soft_failed():
            return _Removal(event, None, _place(event))
        # It came too late. Synapse has answered it all the same: with what it follows.
        if not {*event.prev_event_ids()} <= {*join.prev_event_ids()}:
            return None
        return _Removal(event, len(event.prev_event_ids()), await latest_of(event))

    async def was_there_when_all_had_left(origin: str, leave: Any) -> bool:
        """Whether nobody of this server is in the room any more, and somebody of that one was
        when this user left."""
        if await store.is_host_joined(leave.room_id, hs.hostname):
            return False
        at = hs.get_state_handler().get_hosts_in_room_at_events
        return origin in await at(leave.room_id, [leave.event_id])

    async def join_beside(origin: str, removal: Any) -> Any | None:
        """The join of the same user that is as new as their removal and knows nothing of it
        either: both replaced the same. None if they have left since."""
        ids = await store.get_membership_event_ids_for_user(removal.state_key, removal.room_id)
        join, replaced = None, removal.unsigned.get("replaces_state")
        for event in sorted((await store.get_events(ids)).values(), key=_place):
            if server_of(event.sender) != origin:
                continue
            if event.content.get("membership") != "join":
                join = None
            elif is_new(event) and event.unsigned.get("replaces_state") == replaced:
                join = event
        return join

    def is_new(join: Any) -> bool:
        data = join.internal_metadata
        return not data.is_outlier() and (data.received_ts or 0) > clock.time_msec() - GRANT_MS

    async def latest_of(event: Any) -> int:
        """The place of the last event that this one follows."""
        followed = (await store.get_events(event.prev_event_ids())).values()
        return max(map(_place, followed), default=0)

    async def join_after(origin: str, room_id: str, event_id: str) -> Any | None:
        """The join that follows this event, if a user of that server came in with it not long
        ago. It counts even if it was too late: Synapse answers it all the same."""
        followers = await store.get_events(await store.get_successor_events(event_id))
        for event in followers.values():
            if (
                event.room_id == room_id
                and event.type == plan.MEMBER
                and event.content.get("membership") == "join"
                and server_of(event.sender) == origin
                and is_new(event)
                and not await store.is_partial_state_room(room_id)
                and await of_community(room_id)
            ):
                return event
        return None

    async def on_get_missing_events(
        origin: str, room_id: str, earliest: list[str], latest: list[str], limit: int
    ) -> list[Any]:
        removal = await removal_of(origin, room_id, latest)
        if removal is None:
            return list(await events_before(origin, room_id, earliest, latest, limit))
        most = limit if removal.most is None else min(limit, removal.most)
        with letting_in(room_id, origin):
            told = list(await events_before(origin, room_id, earliest, latest, most))
        grant = _Grant(clock.time_msec() + GRANT_MS, _near(told), removal.before)
        grants.add(origin, removal.event, grant)
        logger.info("told another server what came before a member was out of a room")
        return told

    async def get_persisted_pdu(origin: str, event_id: str) -> Any:
        if grants:
            event = await store.get_event(event_id, allow_none=True, allow_rejected=True)
            held = grants.of(origin, event.room_id) if event is not None else []
            if any(grant.covers(event) for grant in held):
                with letting_in(event.room_id, origin):
                    return await one_event(origin, event_id)
        return await one_event(origin, event_id)

    def about_the_state[T](
        answer: Callable[[str, str, str], Awaitable[T]],
    ) -> Callable[[str, str, str], Awaitable[T]]:
        async def on_request(origin: str, room_id: str, event_id: str) -> T:
            if not grants.may_ask_about(origin, room_id, event_id):
                join = await join_after(origin, room_id, event_id)
                if join is None:
                    return await answer(origin, room_id, event_id)
                until_ms = join.internal_metadata.received_ts + GRANT_MS
                grant = _Grant(until_ms, _near([join]), await latest_of(join))
                grants.add(origin, join, grant)
            with letting_in(room_id, origin):
                return await answer(origin, room_id, event_id)

        return on_request

    async def on_event_auth(origin: str, room_id: str, event_id: str) -> Any:
        """What allowed an event. A server asks only this about a removal that follows the same
        events as the join."""
        if grants.may_ask_about(origin, room_id, event_id) or await removal_of(
            origin, room_id, [event_id]
        ):
            with letting_in(room_id, origin):
                return await auth_chain(origin, room_id, event_id)
        return await auth_chain(origin, room_id, event_id)

    per_destination_queue.filter_events_for_server = _to_send
    guard.assert_host_in_room = assert_host_in_room
    handler.on_get_missing_events = on_get_missing_events
    handler.get_persisted_pdu = get_persisted_pdu
    server.on_state_ids_request = about_the_state(state_ids)
    server.on_room_state_request = about_the_state(whole_state)
    server.on_event_auth = on_event_auth
