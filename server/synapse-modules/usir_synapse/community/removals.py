# SPDX-License-Identifier: AGPL-3.0-only
"""A server whose last member was removed from a room gets to know it.

A removal reaches the member's server like any other event, as long as that server is there.
One that was down for more than an hour, or was down while this server was restarted, is sent
one event of each room by Synapse 1.167, which is not the removal if something else happened
in the room since. And it can take an event only with everything that came before, but gets no
answer when it asks for that: nobody of it is in the room any more. So it drops what it was
sent. The user stays in the community on their own server, sees it as it was and writes into
it, and nobody gets that (docs/verification/04-community-consistency.md, finding 19).

Here a server that is not in a room any more is sent the last event that was meant for it,
which is the removal. And in the rooms of communities, of this server and of others, a server
that asks what came before the removal of its member gets what it needs and no more. All of
that is from the time when the member was in the room, and most of it was on its way to that
server:

- the last events before the removal, as many as Synapse gives with one answer (20);
- for ``GRANT_MS`` after that, these events one by one and the state of the room before them,
  whose events have to be older than the removal.

It cannot go further back than that, nor see anything newer. Events that the room's history
visibility keeps from the server come without their content, as always. ``reminders`` sends the
removal once more to a server that lost it.

Pinned to Synapse 1.167; tests/e2e/wp2/test_missed_removals.py runs it on two servers.
"""

from __future__ import annotations

import logging
from collections.abc import Awaitable, Callable, Iterator, Sequence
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


@dataclass(frozen=True)
class _Grant:
    """What a server that asked about a removal may ask for next."""

    until_ms: int
    #: The events it was told about, and those right before them.
    events: frozenset[str]
    #: Where this server stored the removal, in the order of all its events.
    removed: int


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

    #: By server and room.
    grants: dict[str, dict[str, _Grant]] = {}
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

    async def removal_of(origin: str, room_id: str, event_ids: list[str]) -> Any | None:
        """The event asked about, if it took a user of that server out of the room."""
        if len(event_ids) != 1 or await store.is_host_joined(room_id, origin):
            return None
        event = await store.get_event(event_ids[0], allow_none=True)
        if (
            event is None
            or event.room_id != room_id
            or event.type != plan.MEMBER
            or event.content.get("membership") not in ("leave", "ban")
            or server_of(event.state_key) != origin
            or server_of(event.sender) == origin  # that server has its own events
        ):
            return None
        before = await store.get_event(event.unsigned.get("replaces_state") or "", allow_none=True)
        if before is None or before.content.get("membership") != "join":
            return None  # they were not in the room: an invitation or an application
        if await store.is_partial_state_room(room_id) or not await of_community(room_id):
            return None
        return event

    def grant(origin: str, room_id: str, removal: Any, told: list[Any]) -> None:
        now = clock.time_msec()
        for host, rooms in list(grants.items()):
            grants[host] = {room: held for room, held in rooms.items() if held.until_ms > now}
            if not grants[host]:
                del grants[host]
        near = {event.event_id for event in told}
        near.update(before for event in told for before in event.prev_event_ids())
        position = removal.internal_metadata.stream_ordering or 0
        grants.setdefault(origin, {})[room_id] = _Grant(now + GRANT_MS, frozenset(near), position)

    def granted(origin: str, room_id: str) -> _Grant | None:
        held = grants.get(origin, {}).get(room_id)
        return held if held is not None and held.until_ms > clock.time_msec() else None

    async def on_get_missing_events(
        origin: str, room_id: str, earliest: list[str], latest: list[str], limit: int
    ) -> list[Any]:
        removal = await removal_of(origin, room_id, latest)
        if removal is None:
            return list(await events_before(origin, room_id, earliest, latest, limit))
        with letting_in(room_id, origin):
            told = list(await events_before(origin, room_id, earliest, latest, limit))
        grant(origin, room_id, removal, told)
        logger.info("told another server what came before the removal of its member")
        return told

    async def get_persisted_pdu(origin: str, event_id: str) -> Any:
        if origin in grants:
            event = await store.get_event(event_id, allow_none=True, allow_rejected=True)
            held = granted(origin, event.room_id) if event is not None else None
            if held is not None and (
                event_id in held.events
                or (
                    event.is_state()
                    and 0 < (event.internal_metadata.stream_ordering or 0) < held.removed
                )
            ):
                with letting_in(event.room_id, origin):
                    return await one_event(origin, event_id)
        return await one_event(origin, event_id)

    def about_the_state[T](
        answer: Callable[[str, str, str], Awaitable[T]],
    ) -> Callable[[str, str, str], Awaitable[T]]:
        async def on_request(origin: str, room_id: str, event_id: str) -> T:
            held = granted(origin, room_id)
            if held is None or event_id not in held.events:
                return await answer(origin, room_id, event_id)
            with letting_in(room_id, origin):
                return await answer(origin, room_id, event_id)

        return on_request

    per_destination_queue.filter_events_for_server = _to_send
    guard.assert_host_in_room = assert_host_in_room
    handler.on_get_missing_events = on_get_missing_events
    handler.get_persisted_pdu = get_persisted_pdu
    server.on_state_ids_request = about_the_state(state_ids)
    server.on_room_state_request = about_the_state(whole_state)
    server.on_event_auth = about_the_state(auth_chain)
