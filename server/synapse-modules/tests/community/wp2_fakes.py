# SPDX-License-Identifier: AGPL-3.0-only
"""A simulated homeserver with rooms, for the community tests.

``RoomServer`` extends common's ``FakeModuleApi`` with the room operations of Synapse's
``ModuleApi`` that the community package uses, and enough of the Matrix rules to
matter: power levels (room version 12: the creator has unlimited power and must not
appear in ``users``), join rules (public, knock, invite, restricted to a space),
kicks and bans needing a higher level, deduplication of identical state. Like
Synapse it calls ``check_event_allowed`` before an event of this server exists
(events of other servers skip it) and ``on_new_event`` after. It does not work out the state
of a room from two sides: ``RoomServer.late`` says what that takes back, and an event of this
server that joins both sides again restores it.

Users of other servers act through ``remote_*`` helpers, as if their events came
over federation. Everything resolves synchronously.
"""

from __future__ import annotations

import contextlib
import copy
import heapq
import itertools
import json
import re
from collections import Counter
from collections.abc import Awaitable, Callable, Iterable
from dataclasses import dataclass, field, replace
from pathlib import Path
from types import SimpleNamespace
from typing import Any
from urllib.parse import unquote

import pytest
from canonicaljson import encode_canonical_json
from synapse.api.constants import MAX_DEPTH, MAX_PDU_SIZE, Direction, EventTypes
from synapse.api.errors import (
    EventSizeError,
    FederationError,
    HttpResponseException,
    NotFoundError,
    RequestSendFailed,
)
from synapse.events.snapshot import UnpersistedEventContext
from synapse.handlers.worker_lock import NEW_EVENT_DURING_PURGE_LOCK_NAME
from synapse.http.client import BodyExceededMaxSize, read_body_with_max_size
from synapse.module_api import NOT_SPAM
from synapse.module_api.errors import Codes, SynapseError
from synapse.types import RoomStreamToken
from synapse.util.async_helpers import Linearizer
from synapse.util.clock import Clock
from synapse.util.retryutils import NotRetryingDestination
from twisted.internet import defer, task
from twisted.web.iweb import UNKNOWN_LENGTH

from tests import contracts
from usir_synapse import UsirModule
from usir_synapse.common.router import Group, Router
from usir_synapse.common.service import HttpResponse
from usir_synapse.common.testing import (
    FakeAdminApi,
    FakeModuleApi,
    FakeRequest,
    SqliteDatabase,
    resolve,
)
from usir_synapse.community import Community

INFINITE = 10**9
#: What is due this soon happens when a server settles.
SOON_MS = 120_000
#: What the deployment does to a restored database before Synapse starts on it.
AFTER_RESTORE = Path(__file__).parents[3] / "deploy" / "postgres" / "after-restore.sql"
MEMBER = "m.room.member"
#: What the servers add to an event: hashes, signatures and the events it builds on.
ENVELOPE = 2_000


def assert_read_in_part(parser: Any) -> None:
    """Synapse's federation client, given this parser, takes a JSON object of another server,
    but not all of one that does not end."""
    piece, pieces = b" " * 10_000, 1000
    taken = 0

    def deliver(protocol: Any) -> None:
        nonlocal taken
        protocol.makeConnection(transport)
        for _ in range(pieces):
            if transport.aborted:
                return
            protocol.dataReceived(piece)
            taken += len(piece)

    transport = SimpleNamespace(aborted=False)
    transport.abortConnection = lambda: setattr(transport, "aborted", True)
    answer = SimpleNamespace(length=UNKNOWN_LENGTH, deliverBody=deliver)
    parser.write(b'{"v": 1}')
    with pytest.raises(BodyExceededMaxSize):
        resolve(read_body_with_max_size(answer, parser, parser.MAX_RESPONSE_SIZE))
    assert 64 * 1024 < taken < 1024 * 1024
    assert parser.finish() == {"v": 1}


@dataclass
class FakeMetadata:
    #: The order in which this server stored its events.
    stream_ordering: int | None = None
    #: Not part of the room's history: nothing is built on it.
    soft_failed: bool = False
    #: Not shown as part of the timeline: state that a purge went over.
    outlier: bool = False
    #: When this server stored it, or fetched it later.
    received_ts: int | None = None

    def is_soft_failed(self) -> bool:
        return self.soft_failed

    def is_outlier(self) -> bool:
        return self.outlier


@dataclass
class FakeEvent:
    event_id: str
    room_id: str
    type: str
    sender: str
    content: dict[str, Any]
    origin_server_ts: int
    depth: int
    state_key: str | None = None
    #: The IDs of the events that it follows, and of those of the state that allow it.
    follows: list[str] = field(default_factory=list)
    allowed_by: list[str] = field(default_factory=list)
    #: ``replaces_state``: the state event it replaced, as Synapse records it.
    unsigned: dict[str, Any] = field(default_factory=dict)
    rejected_reason: str | None = None
    internal_metadata: FakeMetadata = field(default_factory=FakeMetadata)
    #: When this server got it (``FakeRoom.arrivals``); below zero for what it fetched
    #: later from the past of the room, the last such event first.
    received_ts: int = 0
    #: The state before it, where it is made to be stored with others (``write_together``).
    goes_by: dict[tuple[str, str], str] = field(default_factory=dict)

    def get_state_key(self) -> str | None:
        return self.state_key

    def prev_event_ids(self) -> list[str]:
        return list(self.follows)

    def auth_event_ids(self) -> list[str]:
        return list(self.allowed_by)

    def get_pdu_json(self) -> dict[str, Any]:
        return client_event(self)

    def is_state(self) -> bool:
        return self.state_key is not None

    @property
    def membership(self) -> str | None:
        return self.content.get("membership") if self.type == MEMBER else None

    @property
    def redacts(self) -> Any:
        """The event a redaction deletes (in the content since room version 11)."""
        return self.content.get("redacts")


def client_event(event: FakeEvent) -> dict[str, Any]:
    """The event in the client format, as Synapse's APIs answer with it."""
    answer: dict[str, Any] = {
        "event_id": event.event_id,
        "room_id": event.room_id,
        "type": event.type,
        "sender": event.sender,
        "content": copy.deepcopy(event.content),
        "origin_server_ts": event.origin_server_ts,
        "unsigned": {},
    }
    if event.state_key is not None:
        answer["state_key"] = event.state_key
    return answer


@dataclass
class FakeRoom:
    room_id: str
    creator: str
    state: dict[tuple[str, str], FakeEvent] = field(default_factory=dict)
    timeline: list[FakeEvent] = field(default_factory=list)
    #: How the state changed, as Synapse records it.
    changes: list[SimpleNamespace] = field(default_factory=list)
    #: Late events, each with what it took back: what was in effect before, or nothing.
    taken: list[tuple[FakeEvent, dict[tuple[str, str], FakeEvent | None]]] = field(
        default_factory=list
    )
    #: The state after events that did not just follow the latest.
    aside: dict[str, dict[tuple[str, str], str]] = field(default_factory=dict)

    def decided(self, place: int, event: FakeEvent) -> None:
        """A state event comes and holds from now on, whatever a late one took back."""
        key = (event.type, event.state_key or "")
        for _, before in self.taken:
            before.pop(key, None)
        self.change(place, key, event)

    def change(self, place: int, key: tuple[str, str], event: FakeEvent | None) -> None:
        """From that place on, this event holds for the key, or nothing does."""
        if self.state.get(key) is event:
            return
        before = self.state.pop(key, None)
        if event is not None:
            self.state[key] = event
        ids = [e.event_id if e is not None else None for e in (event, before)]
        self.changes.append(
            SimpleNamespace(
                stream_id=place,
                event_type=key[0],
                state_key=key[1],
                event_id=ids[0],
                prev_event_id=ids[1],
            )
        )

    def state_ids(self, after: FakeEvent | None = None) -> dict[tuple[str, str], str]:
        """The IDs of the events of the state now, or after that event."""
        if after is not None and after.event_id in self.aside:
            return self.aside[after.event_id]
        ids = {key: event.event_id for key, event in self.state.items()}
        if after is not None:
            place = after.internal_metadata.stream_ordering or 0
            for change in reversed([c for c in self.changes if c.stream_id > place]):
                ids.pop((change.event_type, change.state_key), None)
                if change.prev_event_id is not None:
                    ids[(change.event_type, change.state_key)] = change.prev_event_id
        return ids

    def comes_after(self, later: str, event_id: str) -> bool:
        """Whether one event follows another, at once or through others."""
        known, asked = {e.event_id: e.follows for e in self.timeline}, [later]
        while asked:
            follows = known.pop(asked.pop(), [])
            if event_id in follows:
                return True
            asked += follows
        return False

    def joins_again(self, event: FakeEvent, late: FakeEvent) -> bool:
        """Whether an event follows one from before a late event, and one that has joined the
        two already."""

        def behind(event_id: str) -> bool:
            return self.comes_after(event_id, late.event_id)

        return any(
            not behind(one) and behind(other) and self.comes_after(other, one)
            for one in event.follows
            for other in event.follows
        )

    def joined(self, place: int, event: FakeEvent) -> dict[tuple[str, str], FakeEvent | None]:
        """An event of this server joins both sides again, and what late events took back is
        there again, unless another of them still stands by itself."""
        found: dict[tuple[str, str], FakeEvent | None] = {}
        left = []
        for late, before in self.taken:
            if self.joins_again(event, late):
                found |= before
            else:
                left.append((late, before))
        self.taken = left
        for key in found.keys() - {key for _, before in left for key in before}:
            self.change(place, key, found[key])
        return found

    def history(self) -> list[FakeEvent]:
        """What the next event builds on: not what this server soft-failed."""
        return [e for e in self.timeline if not e.internal_metadata.is_soft_failed()]

    def ends(self) -> list[FakeEvent]:
        """What the next event follows, the latest first."""
        history = [event for event in self.history() if event.received_ts >= 0]
        followed = {before for event in history for before in event.follows}
        return [event for event in reversed(history) if event.event_id not in followed]

    def depth(self) -> int:
        return max((e.depth for e in self.ends()), default=0)

    def arrivals(self) -> list[tuple[int, FakeEvent]]:
        """The timeline in the order of arrival, with a time that is in the same order: a
        test sends its old messages after it created the room, so what is before them came
        no later than they did."""
        arrivals, later = [], None
        for event in reversed(self.timeline):
            at = event.received_ts
            if at >= 0:
                at = later = at if later is None else min(at, later)
            arrivals.append((at, event))
        kept = [(at, e) for at, e in reversed(arrivals) if not e.internal_metadata.outlier]
        return sorted(kept, key=lambda arrival: arrival[0])

    def content(self, event_type: str, state_key: str = "") -> dict[str, Any] | None:
        event = self.state.get((event_type, state_key))
        return event.content if event is not None else None

    def membership(self, user_id: str) -> str | None:
        event = self.state.get((MEMBER, user_id))
        return event.membership if event is not None else None

    def members(self, membership: str = "join") -> set[str]:
        return {
            key[1]
            for key, e in self.state.items()
            if key[0] == MEMBER and e.membership == membership
        }

    def level(self, user_id: str) -> int:
        if user_id == self.creator:
            return INFINITE
        pl = self.content("m.room.power_levels") or {}
        return int(pl.get("users", {}).get(user_id, pl.get("users_default", 0)))

    def needed(self, event_type: str, is_state: bool) -> int:
        pl = self.content("m.room.power_levels") or {}
        events = pl.get("events", {})
        if event_type in events:
            return int(events[event_type])
        return int(pl.get("state_default", 50) if is_state else pl.get("events_default", 0))

    def action_level(self, name: str, default: int) -> int:
        pl = self.content("m.room.power_levels") or {}
        return int(pl.get(name, default))


class FakeLimiter:
    """Synapse's count of those who came into each room, for which others have to wait."""

    def __init__(self) -> None:
        self.counts: Counter[str] = Counter()

    def record_action(self, requester: Any, key: str, n_actions: int = 1) -> None:
        self.counts[key] += n_actions


class FakeMemberHandler:
    """Synapse's ``RoomMemberHandler.update_membership``, which ``ModuleRooms`` calls
    instead of ``ModuleApi.update_room_membership`` to skip the rate limits."""

    def __init__(self, server: RoomServer, clock: Clock) -> None:
        self._server = server
        #: The ``ratelimit`` argument of every call.
        self.ratelimits: list[bool] = []
        #: Held while ``community.together`` changes many memberships of a room at once.
        self.member_linearizer = Linearizer(name="member", clock=clock)
        self._join_rate_per_room_limiter = FakeLimiter()
        # ``community.restricted_joins`` and ``community.new_names`` replace them, see
        # ``FakeHomeServer``.
        self._should_perform_remote_join: Any = None
        self.update_membership_locked: Any = None

    async def update_membership(
        self,
        requester: Any,
        target: Any,
        room_id: str,
        action: str,
        *,
        content: dict[str, Any] | None = None,
        remote_room_hosts: list[str] | None = None,
        ratelimit: bool = True,
    ) -> tuple[str, int]:
        self.ratelimits.append(ratelimit)
        user_id = requester.user.to_string()
        if action == "join":
            store = self._server._hs.datastores.main
            checks = self._server._hs.get_module_api_callbacks().spam_checker
            if user_id in store.suspended:
                raise SynapseError(403, "the account is suspended", Codes.USER_ACCOUNT_SUSPENDED)
            if room_id in store.blocked:
                raise SynapseError(403, "This room has been blocked on this server")
            if await checks.user_may_join_room(user_id, room_id, is_invited=False) != NOT_SPAM:
                raise SynapseError(403, "Not allowed to join this room", Codes.FORBIDDEN)
        event = await self._server.update_room_membership(
            user_id, target.to_string(), room_id, action, content, remote_room_hosts
        )
        if action == "join":
            self._join_rate_per_room_limiter.record_action(None, room_id)
        return event.event_id, 0


class FakeEventCreationHandler:
    """Synapse's ``EventCreationHandler``, with which ``community.merges`` writes events that
    follow others than the latest, ``common.lost_rooms`` one that follows them all, and
    ``community.together`` many at once."""

    def __init__(self, server: RoomServer) -> None:
        self._server = server
        #: Called before the next events are written, one for each.
        self.meanwhile: list[Callable[[], Any]] = []

    async def create_event(
        self,
        requester: Any,
        event_dict: dict[str, Any],
        prev_event_ids: list[str] | None = None,
        auth_event_ids: list[str] | None = None,
        depth: int | None = None,
        state_map: dict[tuple[str, str], str] | None = None,
        for_batch: bool = False,
    ) -> tuple[FakeEvent, Any]:
        if self.meanwhile:
            self.meanwhile.pop(0)()
        if for_batch:
            assert prev_event_ids is not None and state_map is not None
            # Synapse makes text of this for every event.
            assert len(repr(state_map)) < 100
            made = self._server.one_of_several(event_dict, prev_event_ids, depth, state_map)
            return made, UnpersistedEventContext(None, 1, None, {}, None, None, False, state_map)
        assert requester.user.to_string() == event_dict["sender"]
        event = self._server.made_after(event_dict, prev_event_ids, auth_event_ids)

        async def persist(made: FakeEvent) -> FakeEvent:
            return made

        return event, SimpleNamespace(persist=persist)

    async def handle_new_client_event(
        self,
        requester: Any,
        events_and_context: list[tuple[FakeEvent, Any]],
        ratelimit: bool = True,
        ignore_shadow_ban: bool = False,
    ) -> FakeEvent:
        assert not ratelimit
        event, context = events_and_context[0]
        if context is not event:
            self._server.write_together([event for event, _ in events_and_context])
            return event
        assert len(events_and_context) == 1 and ignore_shadow_ban
        return self._server.write_after(event)

    async def _send_dummy_event_after_room_join(self, room_id: str) -> None:
        """One of this server who is in there and may writes it."""
        room = self._server.rooms[room_id]
        sender = max(filter(self._server.is_mine, room.members()), key=room.level)
        event = {"type": EventTypes.Dummy, "room_id": room_id, "sender": sender, "content": {}}
        self._server.write_after(self._server.made_after(event, None, None))


class FakeDeviceMessageHandler:
    """Synapse's ``DeviceMessageHandler.send_device_message``, behind ``send_to_device``."""

    def __init__(self) -> None:
        #: (sender, type, recipient, device ID, content) of every message, in order.
        self.sent: list[tuple[str, str, str, str, dict[str, Any]]] = []
        #: Raised by the next call, if set.
        self.failure: Exception | None = None

    async def send_device_message(
        self, requester: Any, message_type: str, messages: dict[str, dict[str, Any]]
    ) -> None:
        if self.failure is not None:
            error, self.failure = self.failure, None
            raise error
        for user_id, by_device in messages.items():
            for device_id, content in by_device.items():
                sender = requester.user.to_string()
                self.sent.append((sender, message_type, user_id, device_id, content))


class FakeFederationSender:
    """Synapse's ``FederationSender.wake_destination``, and what ``community.reminders`` and
    ``community.introductions`` send."""

    def __init__(self, server: RoomServer) -> None:
        self._server = server
        #: Every server woken, in order, with how many events were stored by then.
        self.woken: list[tuple[str, int]] = []
        #: The events of every transaction, in order, with the server it went to.
        self.transactions: list[tuple[str, list[FakeEvent]]] = []
        #: What was sent to one server again, in order, with that server.
        self.sent_again: list[tuple[str, FakeEvent]] = []
        #: Raised by the next transaction, if set.
        self.failure: Exception | None = None
        self._transaction_manager = SimpleNamespace(send_new_transaction=self._send)

    def wake_destination(self, destination: str) -> None:
        self.woken.append((destination, self._server._stored))

    async def _send_pdu(self, event: FakeEvent, destinations: list[str]) -> None:
        self.sent_again += [(destination, event) for destination in destinations]

    async def _send(self, destination: str, events: list[FakeEvent], edus: list[Any]) -> None:
        assert not edus
        if self.failure is not None:
            error, self.failure = self.failure, None
            raise error
        self.transactions.append((destination, events))


class FakeFederationHandler:
    """Synapse's ``FederationHandler.on_make_join_request``, by which another server asks
    for a join of one of its users; ``RoomServer.remote`` then brings the join. The same for
    a leave."""

    def __init__(self, server: RoomServer) -> None:
        self._server = server
        self.on_get_missing_events: Any = None
        self.get_persisted_pdu: Any = None
        self.maybe_backfill: Any = None

    async def on_make_join_request(self, origin: str, room_id: str, user_id: str) -> FakeEvent:
        room = self._server.rooms[room_id]
        return self._server._event(room, MEMBER, user_id, {"membership": "join"}, user_id)

    async def on_make_leave_request(self, origin: str, room_id: str, user_id: str) -> FakeEvent:
        room = self._server.rooms[room_id]
        return self._server._event(room, MEMBER, user_id, {"membership": "leave"}, user_id)


class FakeStateController:
    """Synapse's ``StateStorageController``. The group of an event is its place."""

    def __init__(self, server: RoomServer) -> None:
        self._server = server
        #: Synapse goes on with its first answer about a room, whoever comes or goes since.
        self._in_order: dict[str, tuple[str, ...]] = {}

    async def get_current_state_ids(
        self, room_id: str, state_filter: Any = None, await_full_state: bool = True
    ) -> dict[tuple[str, str], str]:
        ids = dict(sorted(self._server.rooms[room_id].state_ids().items()))
        return ids if state_filter is None else state_filter.filter_state(ids)

    async def get_current_state(
        self, room_id: str, state_filter: Any
    ) -> dict[tuple[str, str], FakeEvent]:
        ids = await self.get_current_state_ids(room_id, state_filter)
        return {key: self._server.stored_events[event_id] for key, event_id in ids.items()}

    async def get_state_ids_for_event(self, event_id: str) -> dict[tuple[str, str], str]:
        event = self._server.stored_events[event_id]
        return self._server.rooms[event.room_id].state_ids(event)

    async def get_state_group_for_events(self, event_ids: list[str]) -> dict[str, int]:
        events = [self._server.stored_events[event_id] for event_id in event_ids]
        return {e.event_id: e.internal_metadata.stream_ordering or 0 for e in events}

    async def get_state_ids_for_group(self, group: int) -> dict[tuple[str, str], str]:
        events = self._server.stored_events.values()
        [event] = [e for e in events if e.internal_metadata.stream_ordering == group]
        return await self.get_state_ids_for_event(event.event_id)

    async def store_state_deltas_for_batched(
        self, events_and_context: list[tuple[FakeEvent, Any]], room_id: str, prev_group: int
    ) -> list[tuple[FakeEvent, Any]]:
        """Synapse has this in a store of its own (``get_datastores().state``)."""
        return events_and_context

    async def get_current_hosts_in_room(self, room_id: str) -> set[str]:
        return {user.split(":", 1)[1] for user in self._server.rooms[room_id].members()}

    async def get_current_hosts_in_room_ordered(self, room_id: str) -> tuple[str, ...]:
        if room_id not in self._in_order:
            room = self._server.rooms[room_id]
            joins = [room.state[MEMBER, user] for user in room.members()]
            joins.sort(key=lambda join: join.depth)
            in_order = dict.fromkeys(join.state_key.split(":", 1)[1] for join in joins)
            self._in_order[room_id] = tuple(in_order)
        return self._in_order[room_id]


class FakeStore:
    """What the module reads through Synapse's main store."""

    def __init__(self, server: RoomServer) -> None:
        self._server = server
        #: People of other servers whose devices this server stopped following.
        self.unsubscribed: set[str] = set()
        #: Those of whose devices it has a list that it takes for current.
        self.devices_known: set[str] = set()
        #: The events that were taken out of memory, to be read again, in order.
        self.forgotten: list[str] = []
        #: Accounts and rooms with which nobody here may join a room.
        self.suspended: set[str] = set()
        self.blocked: set[str] = set()
        self.paginate_room_events_by_topological_ordering: Any = None
        self._purge_history_txn: Any = None

    def _invalidate_local_get_event_cache(self, event_id: str) -> None:
        self.forgotten.append(event_id)

    async def get_number_joined_users_in_room(self, room_id: str) -> int:
        return len(self._server.rooms[room_id].members())

    async def get_users_in_room(self, room_id: str) -> list[str]:
        room = self._server.rooms.get(room_id)
        return sorted(room.members()) if room is not None else []

    async def get_rooms_for_user(self, user_id: str) -> frozenset[str]:
        rooms = self._server.rooms.items()
        return frozenset(room_id for room_id, room in rooms if user_id in room.members())

    async def is_host_joined(self, room_id: str, host: str) -> bool:
        if "%" in host or "_" in host:
            raise Exception("Invalid host name")
        users = await self.get_users_in_room(room_id)
        return any(user.split(":", 1)[1] == host for user in users)

    async def is_partial_state_room(self, room_id: str) -> bool:
        return False

    async def is_room_blocked(self, room_id: str) -> bool:
        return room_id in self.blocked

    def _memberships(self, room_id: str) -> dict[str, list[FakeEvent]]:
        """What became of the users of this server in a room, the latest last."""
        found: dict[str, list[FakeEvent]] = {}
        for event in self._server.stored_events.values():
            user_id = event.state_key or ""
            if event.type == MEMBER and event.room_id == room_id and self._server.is_mine(user_id):
                found.setdefault(user_id, []).append(event)
        return found

    async def get_local_users_related_to_room(self, room_id: str) -> list[tuple[str, str]]:
        memberships = self._memberships(room_id).items()
        return [(user_id, events[-1].membership or "") for user_id, events in memberships]

    async def get_local_current_membership_for_user_in_room(
        self, user_id: str, room_id: str
    ) -> tuple[str | None, str | None]:
        events = self._memberships(room_id).get(user_id)
        return (events[-1].membership, events[-1].event_id) if events else (None, None)

    async def get_membership_event_ids_for_user(self, user_id: str, room_id: str) -> set[str]:
        return {event.event_id for event in self._memberships(room_id).get(user_id, [])}

    async def handle_potentially_left_users(self, user_ids: set[str]) -> None:
        shared = {user for room in self._server.rooms.values() for user in room.members()}
        self.unsubscribed |= user_ids - shared

    async def get_users_whose_devices_are_cached(self, user_ids: Iterable[str]) -> set[str]:
        return self.devices_known & set(user_ids)

    async def mark_remote_users_device_caches_as_stale(self, user_ids: Iterable[str]) -> None:
        self.devices_known -= set(user_ids)

    async def get_event(
        self,
        event_id: str,
        check_room_id: str | None = None,
        redact_behaviour: Any = None,
        allow_none: bool = False,
        allow_rejected: bool = False,
    ) -> FakeEvent | None:
        event = self._server.stored_events.get(event_id)
        if (
            event is None
            or check_room_id not in (None, event.room_id)
            or (event.rejected_reason is not None and not allow_rejected)
        ):
            if not allow_none:
                raise NotFoundError(f"no event {event_id}")
            return None
        return event

    async def get_latest_event_ids_in_room(self, room_id: str) -> frozenset[str]:
        return frozenset(end.event_id for end in self._server.rooms[room_id].ends())

    async def get_events(
        self, event_ids: Iterable[str], redact_behaviour: Any = None
    ) -> dict[str, FakeEvent]:
        stored = self._server.stored_events
        return {event_id: stored[event_id] for event_id in event_ids if event_id in stored}

    async def expire_event(self, event_id: str) -> None:
        event = self._server.stored_events[event_id]
        event.content = {"membership": event.membership} if event.type == MEMBER else {}

    def get_room_max_stream_ordering(self) -> int:
        return self._server._stored

    @property
    def _curr_state_delta_stream_cache(self) -> SimpleNamespace:
        def has_entity_changed(room_id: str, place: int) -> bool:
            return any(c.stream_id > place for c in self._server.rooms[room_id].changes)

        return SimpleNamespace(has_entity_changed=has_entity_changed)

    def get_current_state_deltas_for_room_txn(
        self, txn: None, room_id: str, *, from_token: RoomStreamToken, to_token: None
    ) -> list[SimpleNamespace]:
        changes = self._server.rooms[room_id].changes
        return [change for change in changes if change.stream_id > from_token.stream]

    async def get_auth_chain_difference(self, room_id: str, state_sets: list[set[str]]) -> set[str]:
        return self._server.allowed_by_one(state_sets)

    # What ``community.catch_up`` goes by.

    async def have_events_in_timeline(self, event_ids: Iterable[str]) -> set[str]:
        stored = self._server.stored_events
        return {i for i in event_ids if i in stored and not stored[i].internal_metadata.outlier}

    async def get_min_depth(self, room_id: str) -> int | None:
        timeline = self._server.rooms[room_id].timeline
        return min((e.depth for e in timeline if not e.internal_metadata.outlier), default=None)

    # The order of arrival is told by the time here (``FakeRoom.arrivals``), except for
    # ``community.merges``, which goes by the places of the events.

    async def get_forward_extremities_for_room(
        self, room_id: str
    ) -> list[tuple[str, int, int, int]]:
        """Where the room's history ends: event ID, state group, depth, time of arrival."""
        ends = self._server.rooms[room_id].ends()
        return [(end.event_id, 1, end.depth, end.received_ts) for end in ends]

    async def find_first_stream_ordering_after_ts(self, ts: int) -> int:
        return ts

    async def paginate_room_events_by_stream_ordering(
        self, *, room_id: str, from_key: Any, to_key: Any, direction: Direction, limit: int
    ) -> tuple[list[FakeEvent], RoomStreamToken, bool]:
        after, until = from_key.stream, to_key.stream
        if direction is Direction.BACKWARDS:
            after, until = until, after
        room = self._server.rooms[room_id]
        if after < 0 or until > self._server._stored + limit:
            arrivals = room.arrivals()
        else:
            arrivals = [(e.internal_metadata.stream_ordering or 0, e) for e in room.timeline]
        found = [(at, e) for at, e in arrivals if after < at <= until]
        if direction is Direction.BACKWARDS:
            found.reverse()
        page = found[:limit]
        place = RoomStreamToken(stream=page[-1][0]) if page else to_key
        return [event for _, event in page], place, len(found) > limit

    @property
    def db_pool(self) -> SimpleNamespace:
        async def run(
            description: str, function: Callable[..., Any], *args: Any, **kwargs: Any
        ) -> Any:
            return function(None, *args, **kwargs)

        async def simple_delete(table: str, keyvalues: dict[str, str], desc: str) -> int:
            assert (table, list(keyvalues)) == ("current_state_delta_stream", ["room_id"])
            room = self._server.rooms.get(keyvalues["room_id"])
            changes = room.changes if room is not None else []
            deleted = len(changes)
            changes.clear()
            return deleted

        async def simple_select_many_batch(
            *, table: str, column: str, iterable: Iterable[str], keyvalues: dict[str, Any], **_: Any
        ) -> list[tuple[str]]:
            assert (table, column, keyvalues) == ("users", "name", {"suspended": True})
            return [(user,) for user in iterable if user in self.suspended]

        return SimpleNamespace(
            runInteraction=run,
            simple_delete=simple_delete,
            simple_select_many_batch=simple_select_many_batch,
        )

    def _paginate_room_events_by_topological_ordering_txn(
        self, txn: None, room_id: str, from_key: Any, to_key: Any, direction: Direction, limit: int
    ) -> tuple[list[SimpleNamespace], RoomStreamToken, bool]:
        assert direction is Direction.FORWARDS
        after, until = (from_key.topological, from_key.stream), (to_key.topological, to_key.stream)
        places = [((e.depth, at), e) for at, e in self._server.rooms[room_id].arrivals()]
        found = sorted(
            ((place, e.event_id) for place, e in places if after < place <= until),
            key=lambda row: row[0],
        )
        page = [
            SimpleNamespace(topological_ordering=depth, stream_ordering=at, event_id=event_id)
            for (depth, at), event_id in found[:limit]
        ]
        place = (
            RoomStreamToken(
                topological=page[-1].topological_ordering, stream=page[-1].stream_ordering
            )
            if page
            else to_key
        )
        return page, place, len(found) > limit


class FakeOtherServers:
    """The other servers as this one reaches them through Synapse's federation clients, for
    what ``community.catch_up`` asks: the answers come out of their own rooms."""

    def __init__(self, server: RoomServer) -> None:
        self._server = server
        self.up: dict[str, RoomServer] = {}
        #: Every question, in order: (server, what it was, room).
        self.asked: list[tuple[str, str, str]] = []
        #: Questions that nobody answers, neither yes nor no, before ``answer_now``.
        self.silent: set[str] = set()
        self._waiting: list[defer.Deferred[None]] = []
        #: What questions (as in ``asked``) come to instead of an answer.
        self.failing: dict[tuple[str, str, str], Exception] = {}
        #: Servers that did not answer, which Synapse does not ask again for a while, unless it
        #: is to go ahead all the same. Then it does not leave them alone for that either.
        self.left_alone: set[str] = set()
        #: What they say are the latest events of every room, if not the truth.
        self.latest: Any = None
        self.client = SimpleNamespace(get_json=self.get_json)

    async def _room(
        self, name: str, question: str, room_id: str, *, insist: bool = False
    ) -> FakeRoom:
        if name in self.left_alone and not insist:
            raise NotRetryingDestination(0, 600_000, name)
        self.asked.append((name, question, room_id))
        if question in self.silent:
            self._waiting.append(defer.Deferred())
            await self._waiting[-1]
        failure = self.failing.get((name, question, room_id))
        if failure is None and name not in self.up:
            failure = RequestSendFailed(ConnectionError("nobody there"), can_retry=False)
        if failure is not None:
            if isinstance(failure, RequestSendFailed) and not insist:
                self.left_alone.add(name)
            raise failure
        there = self.up[name]
        room = there.rooms.get(room_id)
        if room is None or not any(map(there.is_mine, room.members())):
            raise HttpResponseException(404, "Not Found", b"{}")
        if not any(map(self._server.is_mine, room.members())):
            raise HttpResponseException(403, "Forbidden", b"{}")
        self.left_alone.discard(name)
        return room

    def answer_now(self) -> None:
        self.silent.clear()
        waiting, self._waiting = self._waiting, []
        for question in waiting:
            question.callback(None)

    async def _got(self, event: FakeEvent) -> FakeEvent:
        """Every event from another server is checked before anything else happens to it."""
        event = replace(event, unsigned={}, internal_metadata=FakeMetadata())
        for check in self._server.module_callbacks.get("check_event_for_spam", []):
            await check(event)
        return event

    async def get_json(
        self,
        destination: str,
        path: str,
        *,
        args: dict[str, str],
        ignore_backoff: bool = False,
        **options: Any,
    ) -> dict[str, Any]:
        question, room_id, user_id = (unquote(part) for part in path.split("/")[-3:])
        assert (question, args) == ("make_join", {"ver": "12"})
        room = await self._room(destination, question, room_id, insist=ignore_backoff)
        if room.membership(user_id) != "join":  # of those that are asked for
            raise HttpResponseException(403, "Forbidden", b"{}")
        latest = [event.event_id for event in room.ends()]
        return {"room_version": "12", "event": {"prev_events": self.latest or latest}}

    async def backfill(
        self, destination: str, room_id: str, limit: int, extremities: Iterable[str]
    ) -> list[FakeEvent]:
        """These events and what came before them, the deepest first, as far as it has them."""
        timeline = (await self._room(destination, "backfill", room_id)).timeline
        events = {event.event_id: event for event in timeline}
        left = [(-events[i].depth, i) for i in extremities if i in events]
        heapq.heapify(left)
        found: dict[str, FakeEvent] = {}
        while left and len(found) < min(limit, 100):
            event = events[heapq.heappop(left)[1]]
            if event.event_id not in found:
                found[event.event_id] = await self._got(event)
                for before in event.follows:
                    if before in events:
                        heapq.heappush(left, (-events[before].depth, before))
        return list(found.values())


class FakeFederationEvents:
    """Synapse's ``FederationEventHandler``, together with ``common.beginnings``: what it does
    about an event that another server sent (``on_receive_pdu``), or that it asked for itself
    (``_process_pulled_events``). Before that it checked the event (``RoomServer.sent``)."""

    def __init__(self, server: RoomServer) -> None:
        self._server = server
        self._fetched = 0
        #: The events before which something is missing that it did not get: there Synapse
        #: merges the state that this server has of the room with that of the other.
        self.gaps: list[str] = []
        #: The events that it refuses.
        self.refused: set[str] = set()
        #: If set, it takes no event before this.
        self.held_up: defer.Deferred[None] | None = None
        # Nobody pages back here (``common.older_messages``).
        self._run_push_actions_and_persist_event: Any = None
        self.backfill: Any = None

    async def on_receive_pdu(self, origin: str, event: FakeEvent) -> None:
        store = self._server._hs.datastores.main
        if self.held_up is not None:
            await self.held_up
        if await store.have_events_in_timeline([event.event_id]):
            return
        if event.event_id in self.refused:
            raise FederationError("ERROR", 403, "refused", affected=event.event_id)
        first = await store.get_min_depth(event.room_id) or 0
        await self._process_pulled_events(
            origin, await self._ten_before(origin, event, first), backfilled=False
        )
        if set(event.follows) - await store.have_events_in_timeline(event.follows):
            raise FederationError("ERROR", 403, "missing", affected=event.event_id)
        self._store(event)

    async def _process_pulled_events(
        self, origin: str, events: Iterable[FakeEvent], backfilled: bool
    ) -> None:
        """One before which something is missing is only taken if that server knows what the
        room was like then."""
        assert not backfilled
        store = self._server._hs.datastores.main
        for event in events:
            here = await store.have_events_in_timeline([event.event_id, *event.follows])
            if event.event_id in here or event.event_id in self.refused:
                continue
            if not here.issuperset(event.follows) and not self._take_the_state(origin, event):
                continue
            self._store(event)

    def _store(self, event: FakeEvent) -> None:
        room = self._server.rooms[event.room_id]
        try:
            if event.state_key is not None and event.type != MEMBER:
                self._server._authorize_state(
                    room, event.sender, event.type, event.state_key, event.content
                )
        except SynapseError:  # soft-failed: nobody hears of it, and nothing follows it
            event.internal_metadata.soft_failed = True
            self._server.stored_events[event.event_id] = event
            return
        self._server._store(room, event)

    def _take_the_state(self, origin: str, event: FakeEvent) -> bool:
        """The state before an event, as the server says that sent it. What is new here holds
        from then on, if it is later than what this server has. It is not in the timeline, and
        its place is below zero, like that of all that allowed it. Whether that server knows it:
        what it was only given with the state of the room itself, it does not."""
        there, api = self._server._hs.others.up.get(origin), self._server
        if there is None or there.stored_events[event.event_id].internal_metadata.outlier:
            return False
        self.gaps.append(event.event_id)
        state = there._before(there.rooms[event.room_id], event)
        wanted = [*event.allowed_by, *state.values()]
        while wanted:
            if (event_id := wanted.pop()) not in api.stored_events:
                self._fetched -= 1
                metadata = FakeMetadata(stream_ordering=self._fetched, outlier=True)
                theirs = replace(there.stored_events[event_id], internal_metadata=metadata)
                api.stored_events[event_id] = theirs
                wanted += theirs.allowed_by
        room = api.rooms[event.room_id]
        for key, event_id in state.items():
            ours, theirs = room.state.get(key), api.stored_events[event_id]
            if ours is None or ours.depth < theirs.depth:
                room.change(api._stored + 1, key, theirs)
        return True

    async def _ten_before(self, origin: str, event: FakeEvent, first: int) -> list[FakeEvent]:
        """The last ten events that came before this one and are not here, as far as the other
        server has them."""
        there = self._server._hs.others.up.get(origin)
        here = self._server._hs.datastores.main.have_events_in_timeline
        found: dict[str, FakeEvent] = {}
        wanted = set(event.follows) if there and event.depth > first else set()
        while (wanted := wanted - await here(wanted) - found.keys()) and len(found) < 10:
            known = [before for i in wanted if (before := there.stored_events.get(i))]
            if not known:
                break
            before = max(known, key=lambda event: event.depth)
            found[before.event_id] = await self._server._hs.others._got(before)
            wanted |= set(before.follows) if before.depth > first else set()
        return sorted(reversed(found.values()), key=lambda event: event.depth)


class FakeEventContext:
    """Synapse's ``EventContext``: the state before an event."""

    def __init__(self, state: dict[tuple[str, str], FakeEvent]) -> None:
        self._state = state

    async def get_prev_state_ids(self, state_filter: Any = None) -> dict[tuple[str, str], str]:
        return state_filter.filter_state({k: e.event_id for k, e in self._state.items()})


class FakeEventRules:
    """Synapse's ``ThirdPartyEventRulesModuleApiCallbacks``. ``common.room_state`` puts its
    own version in front of the two methods; these would hand over the whole state."""

    def __init__(self, server: RoomServer) -> None:
        self._server = server

    @property
    def _check_event_allowed_callbacks(self) -> list[Any]:
        return self._server.module_callbacks.get("check_event_allowed", [])

    @property
    def _on_new_event_callbacks(self) -> list[Any]:
        return self._server.module_callbacks.get("on_new_event", [])

    async def check_event_allowed(self, event: Any, context: Any) -> tuple[bool, None]:
        raise AssertionError("the whole state was read before an event")

    async def on_new_event(self, event_id: str) -> None:
        raise AssertionError("the whole state was read after an event")


class FakePaginationHandler:
    """Deletes rooms with whoever is in them; ``failures`` runs out first. Purges the
    history of rooms."""

    def __init__(self, server: RoomServer) -> None:
        self.server = server
        self.failures: list[Exception] = []
        #: (room ID, token of the cut) of every purge started.
        self.purges: list[tuple[str, str]] = []
        #: How a purge ends: nothing goes unless it is complete.
        self.outcome = "complete"
        #: The IDs of those that failed on their own.
        self.failed_purges: set[str] = set()
        self.get_messages: Any = None

    async def purge_room(self, room_id: str, force: bool) -> None:
        assert force
        if self.failures:
            raise self.failures.pop(0)
        self.server.rooms.pop(room_id, None)
        stored = self.server.stored_events
        for event_id in [e for e, event in stored.items() if event.room_id == room_id]:
            del stored[event_id]
        self.server.deleted_rooms.append(room_id)

    async def start_purge_history(
        self, room_id: str, token: str, delete_local_events: bool = False
    ) -> str:
        """Like Synapse: every message less deep than the cut goes (this server's only with
        ``delete_local_events``), state stays. With a cut deeper than where the room's
        history ends the purge ends as failed and nothing goes."""
        self.purges.append((room_id, token))
        purge_id = f"purge{len(self.purges)}"
        room, cut = self.server.rooms[room_id], int(token.removeprefix("t").split("-")[0])
        if cut > room.depth():
            self.failed_purges.add(purge_id)
        if purge_id in self.failed_purges or self.outcome != "complete":
            return purge_id
        for event in room.timeline:
            if event.depth < cut and event.state_key is not None:
                event.internal_metadata.outlier = True
        room.timeline = [
            e
            for e in room.timeline
            if e.depth >= cut
            or e.state_key is not None
            or (self.server.is_mine(e.sender) and not delete_local_events)
        ]
        return purge_id


class FakeHomeServer:
    def __init__(self, server: RoomServer) -> None:
        self._server = server
        self.hostname = server.server_name
        self.config = SimpleNamespace(media=SimpleNamespace(max_upload_size=100 << 20))
        self.reactor = task.Clock()
        self.clock = Clock(self.reactor, server.server_name)  # type: ignore[arg-type]
        self.member_handler = FakeMemberHandler(server, self.clock)
        self.event_creation = FakeEventCreationHandler(server)
        self.device_messages = FakeDeviceMessageHandler()
        self.federation_sender = FakeFederationSender(server)
        self.pagination = FakePaginationHandler(server)
        self.storage_controllers = SimpleNamespace(state=FakeStateController(server))
        self.datastores = SimpleNamespace(
            main=FakeStore(server), state=self.storage_controllers.state
        )
        self.event_rules = FakeEventRules(server)
        # The parts that ``community.restricted_joins``, ``community.removals`` and
        # ``community.new_names`` build on have tests of their own: the fake rooms check joins
        # themselves, no server asks this one what happened in a room, and a test that gives
        # somebody another name says itself in which rooms it is known.
        self.event_auth = SimpleNamespace(
            get_user_which_could_invite=None, assert_host_in_room=None
        )
        self.federation = FakeFederationHandler(server)
        self.federation_server = SimpleNamespace(
            on_state_ids_request=None,
            on_room_state_request=None,
            on_event_auth=None,
            _handle_pdus_in_txn=None,
        )
        #: Nobody is there unless a test says so (``FakeOtherServers.up``).
        self.others = FakeOtherServers(server)
        self.federation_events = FakeFederationEvents(server)
        #: Every lock that was taken: its name, the room, and whether nobody else may have it.
        self.locks: list[tuple[str, str, bool]] = []
        # An invitation does not go through Synapse's requests here, see
        # ``RoomServer.signature``.
        self.transport = SimpleNamespace(send_invite_v2=None, client=self.others.client)
        # Events are announced as they come here (``community.held_back``).
        self.notifier = SimpleNamespace(add_replication_callback=lambda announce: None)

    def is_mine(self, user: Any) -> bool:
        return self._server.is_mine(user.to_string())

    def run_as_background_process(
        self, desc: str, func: Callable[..., Awaitable[Any]], *args: Any
    ) -> Any:
        return self._server.run_as_background_process(desc, func, *args)

    def get_clock(self) -> Clock:
        return self.clock

    def get_room_member_handler(self) -> FakeMemberHandler:
        return self.member_handler

    def get_event_creation_handler(self) -> FakeEventCreationHandler:
        return self.event_creation

    def get_worker_locks_handler(self) -> SimpleNamespace:
        def lock(name: str, room_id: str, *, write: bool) -> Any:
            self.locks.append((name, room_id, write))
            return contextlib.nullcontext()

        return SimpleNamespace(acquire_read_write_lock=lock)

    def get_device_message_handler(self) -> FakeDeviceMessageHandler:
        return self.device_messages

    def get_federation_sender(self) -> FakeFederationSender:
        return self.federation_sender

    def get_pagination_handler(self) -> FakePaginationHandler:
        return self.pagination

    def get_storage_controllers(self) -> SimpleNamespace:
        return self.storage_controllers

    def get_datastores(self) -> SimpleNamespace:
        return self.datastores

    def get_module_api_callbacks(self) -> SimpleNamespace:
        async def user_may_join_room(user_id: str, room_id: str, is_invited: bool) -> Any:
            for check in self._server.module_callbacks.get("user_may_join_room", []):
                if (answer := await check(user_id, room_id, is_invited)) != NOT_SPAM:
                    return answer
            return NOT_SPAM

        return SimpleNamespace(
            third_party_event_rules=self.event_rules,
            spam_checker=SimpleNamespace(NOT_SPAM=NOT_SPAM, user_may_join_room=user_may_join_room),
        )

    def get_event_auth_handler(self) -> SimpleNamespace:
        return self.event_auth

    def get_federation_handler(self) -> FakeFederationHandler:
        return self.federation

    def get_federation_server(self) -> SimpleNamespace:
        return self.federation_server

    def get_federation_client(self) -> FakeOtherServers:
        return self.others

    def get_federation_event_handler(self) -> FakeFederationEvents:
        return self.federation_events

    def get_federation_transport_client(self) -> SimpleNamespace:
        return self.transport

    def get_notifier(self) -> SimpleNamespace:
        return self.notifier

    def get_profile_handler(self) -> SimpleNamespace:
        return SimpleNamespace(_update_join_states_task=None)

    def get_task_scheduler(self) -> SimpleNamespace:
        return SimpleNamespace(register_action=lambda function, name: None)


class RoomServer(FakeModuleApi):
    """``FakeModuleApi`` with rooms."""

    def __init__(self, server_name: str = "hs1.usir.test", **kwargs: Any) -> None:
        super().__init__(server_name, **kwargs)
        self._hs = FakeHomeServer(self)
        self.rooms: dict[str, FakeRoom] = {}
        self._events = 0
        self._stored = 0
        #: Every event of the rooms, by its ID.
        self.stored_events: dict[str, FakeEvent] = {}
        self._room_serial = 0
        self.deleted_rooms: list[str] = []
        #: Rooms of other servers that Synapse lists with a creator who is not theirs, also
        #: once users of this server have joined (``retention.purger.creator_of``): nobody
        #: ("") when it first heard of them through an invitation.
        self.noted_creators: dict[str, str] = {}
        #: Exceptions the next membership calls raise, consumed in order, for calls
        #: matching the predicate (sender, target, room_id, membership).
        self.membership_failures: list[tuple[Callable[..., bool], Exception]] = []
        #: Who joined a room together each time (``write_together``).
        self.together: list[list[str]] = []
        #: Exceptions that the next redactions through ``ModuleApi`` raise, in order.
        self.redaction_failures: list[Exception] = []
        #: Membership calls, in order: (sender, target, room_id, membership).
        self.membership_calls: list[tuple[str, str, str, str]] = []
        #: What an invitation of (user, room) waits for: the server of that user.
        self.signature: Callable[[str, str], Awaitable[None]] | None = None
        self.state_calls: list[tuple[str, str, str]] = []
        #: user ID -> profile fields (avatar_url, displayname) of this server's users
        self.profiles: dict[str, dict[str, Any]] = {}

    # -- helpers for tests ----------------------------------------------------

    def room(self, room_id: str) -> FakeRoom:
        return self.rooms[room_id]

    def _event(
        self,
        room: FakeRoom,
        event_type: str,
        sender: str,
        content: dict[str, Any],
        state_key: str | None,
    ) -> FakeEvent:
        self._events += 1
        event = FakeEvent(
            # Two fakes that write in the same room are kept apart like the IDs of the rooms.
            event_id=f"$e{self._events}-{self.server_name.split('.')[0]}",
            room_id=room.room_id,
            type=event_type,
            sender=sender,
            content=copy.deepcopy(content),
            origin_server_ts=self.clock.now_ms,
            depth=min(room.depth() + 1, MAX_DEPTH),
            state_key=state_key,
            follows=[end.event_id for end in room.ends()],
        )
        event.allowed_by = self._allowing(room.state_ids(), event)
        return event

    @staticmethod
    def _allowing(state: dict[tuple[str, str], str], event: FakeEvent) -> list[str]:
        """What of a state an event refers to as what allows it."""
        keys = [("m.room.power_levels", ""), (MEMBER, event.sender)]
        if event.type == MEMBER and event.state_key != event.sender:
            keys.append((MEMBER, event.state_key or ""))
        if event.membership in ("join", "invite", "knock"):
            keys.append(("m.room.join_rules", ""))
        return [state[key] for key in keys if key in state]

    def allowed_by_one(self, states: list[set[str]]) -> set[str]:
        """What only one of these states comes from: its events, what allowed those, and so
        on."""
        sides = []
        for state in states:
            side: set[str] = set()
            asked = list(state)
            while asked:
                event_id = asked.pop()
                if event_id not in side:
                    side.add(event_id)
                    asked += self.stored_events[event_id].allowed_by
            sides.append(side)
        return set.union(*sides) - set.intersection(*sides)

    def _persist(
        self,
        room: FakeRoom,
        event: FakeEvent,
        *,
        local: bool,
        authorize: Callable[[], None] | None = None,
    ) -> FakeEvent:
        """Like Synapse: ``check_event_allowed`` (local events only), the Matrix rules,
        then the event is stored and ``on_new_event`` called.

        A state event from another server first goes through ``check_event_for_spam``,
        as everything Synapse receives over federation does (old messages of the tests
        stand for history received earlier, so they do not). When no user of this
        server is joined any more afterwards, the room's current state is dropped, as
        Synapse does once it is no longer in a room (the creator stays known). An event that
        Matrix does not allow for its size is refused."""
        if len(encode_canonical_json(client_event(event))) > MAX_PDU_SIZE - ENVELOPE:
            raise EventSizeError("event too large", unpersistable=True)
        if local:
            context = FakeEventContext(dict(room.state))
            allowed, replacement = resolve(self._hs.event_rules.check_event_allowed(event, context))
            if not allowed:
                raise SynapseError(
                    403, "This event is not allowed in this context", Codes.FORBIDDEN
                )
            assert replacement is None
        elif event.state_key is not None:
            for spam_check in self.module_callbacks.get("check_event_for_spam", []):
                resolve(spam_check(event))
        if authorize is not None:
            authorize()
        self._store(room, event)
        return event

    def _store(self, room: FakeRoom, event: FakeEvent) -> None:
        before = room.state.get((event.type, event.state_key or ""))
        if event.state_key is not None and before is not None:
            event.unsigned["replaces_state"] = before.event_id
        self._stored += 1
        event.internal_metadata.stream_ordering = self._stored
        event.internal_metadata.received_ts = self.clock.now_ms
        event.received_ts = event.origin_server_ts
        room.timeline.append(event)
        # What the admin API's room context answers for it (FakeAdminApi).
        self.events[event.event_id] = client_event(event)
        self.stored_events[event.event_id] = event
        if event.state_key is not None:
            room.decided(self._stored, event)
            if event.type == MEMBER and not any(self.is_mine(u) for u in room.members()):
                room.state.clear()
        resolve(self._hs.event_rules.on_new_event(event.event_id))

    def sent(self, event: FakeEvent) -> None:
        """Another server sends an event that it has."""
        resolve(self.receive(event))

    async def receive(self, event: FakeEvent) -> None:
        server = event.sender.split(":", 1)[1]
        self._hs.others.left_alone.discard(server)
        came = await self._hs.others._got(event)
        await self._hs.federation_events.on_receive_pdu(server, came)

    # -- events that do not follow the latest ----------------------------------

    def late(
        self,
        sender: str,
        room_id: str,
        back: dict[tuple[str, str], FakeEvent | None],
        *,
        after: str | None = None,
        beyond_repair: Iterable[tuple[str, str]] = (),
    ) -> FakeEvent:
        """An event of a server that was cut off. It follows an older one (``after``, or the
        first of the room), and as every server works out the state from both sides then, it
        goes back to what ``back`` says for these keys. Another event that follows both sides
        restores it, except for what is ``beyond_repair``."""
        room = self.rooms[room_id]
        event = self._event(room, "m.room.encrypted", sender, {"ciphertext": "x"}, None)
        event.follows = [after or room.timeline[0].event_id]
        self._stored += 1
        event.internal_metadata.stream_ordering = self._stored
        event.received_ts = event.origin_server_ts
        room.timeline.append(event)
        self.stored_events[event.event_id] = event
        before = {key: room.state.get(key) for key in back if key not in beyond_repair}
        for _, others in room.taken:  # one before it took that back already
            before |= {key: others[key] for key in before.keys() & others.keys()}
        room.taken.append((event, before))
        for key, old in back.items():
            room.change(self._stored, key, old)
        resolve(self._hs.event_rules.on_new_event(event.event_id))
        return event

    def in_vain(self, user_id: str, room_id: str, membership: str, **content: Any) -> FakeEvent:
        """A change of their own membership that never holds: by what happened in the same
        moment, they still are what they were."""
        room = self.rooms[room_id]
        event = self._event(room, MEMBER, user_id, {**content, "membership": membership}, user_id)
        self._stored += 1
        event.internal_metadata.stream_ordering = self._stored
        event.received_ts = event.origin_server_ts
        room.timeline.append(event)
        self.stored_events[event.event_id] = event
        resolve(self._hs.event_rules.on_new_event(event.event_id))
        return event

    def made_after(
        self, event_dict: dict[str, Any], follows: list[str] | None, allowed_by: list[str] | None
    ) -> FakeEvent:
        """An event of this server that follows the given ones, or else the latest."""
        room = self.rooms[event_dict["room_id"]]
        sender, content = event_dict["sender"], event_dict["content"]
        assert room.level(sender) == INFINITE, "only the service account does that"
        event = self._event(room, event_dict["type"], sender, content, event_dict.get("state_key"))
        if follows is not None:
            assert 0 < len(follows) <= 10
            event.follows = list(follows)
            event.allowed_by = self._allowing(self._before(room, event), event)
        if allowed_by is not None:
            created, *event.allowed_by = allowed_by
            assert created == "$" + room.room_id[1:]
            by = [(e.type, e.state_key) for e in map(self.stored_events.get, event.allowed_by) if e]
            assert len(by) == len(allowed_by) - 1 == len(set(by))
        return event

    def one_of_several(
        self,
        event_dict: dict[str, Any],
        follows: list[str],
        depth: int | None,
        state: dict[tuple[str, str], str],
    ) -> FakeEvent:
        """A join that Synapse is to store together with others (``write_together``). It asks the
        modules about each when it makes it."""
        room, user = self.rooms[event_dict["room_id"]], event_dict["sender"]
        assert event_dict["type"] == MEMBER and event_dict["state_key"] == user
        event = self._event(room, MEMBER, user, event_dict["content"], user)
        event.follows = list(follows)
        event.depth = depth if depth is not None else self.stored_events[follows[0]].depth + 1
        event.allowed_by = self._allowing(state, event)
        context = FakeEventContext(dict(room.state))
        allowed, _ = resolve(self._hs.event_rules.check_event_allowed(event, context))
        if not allowed:
            raise SynapseError(403, "This event is not allowed in this context", Codes.FORBIDDEN)
        event.goes_by = dict(state)
        return event

    def write_together(self, events: list[FakeEvent]) -> None:
        """Synapse looks at all of them before it stores the first. Whether whoever joins is in
        the space is not for it to say: another server could not tell either."""
        room = self.rooms[events[0].room_id]
        assert (room.room_id,) in self._hs.member_handler.member_linearizer.key_to_defer
        assert self._hs.locks[-1] == (NEW_EVENT_DURING_PURGE_LOCK_NAME, room.room_id, False)
        for before, event in itertools.pairwise(events):
            assert (event.follows, event.depth) == ([before.event_id], before.depth + 1)
            assert event.goes_by == {**before.goes_by, (MEMBER, before.sender): before.event_id}
        for event in events:
            self._call(event.sender, event.state_key or "", room.room_id, event.membership or "")
            current = room.state.get((MEMBER, event.sender))
            if current is not None and current.content == event.content:
                return  # it says so already: Synapse writes none of them, and does not say that
            invites = event.content["join_authorised_via_users_server"]
            if (
                room.membership(event.sender) == "ban"
                or room.membership(invites) != "join"
                or room.level(invites) < room.action_level("invite", 0)
            ):
                raise SynapseError(403, "You are not invited to this room.", Codes.FORBIDDEN)
        self.together.append([event.sender for event in events])
        for event in events:
            self._hs.member_handler._join_rate_per_room_limiter.record_action(None, room.room_id)
            self._store(room, event)

    def _before(self, room: FakeRoom, event: FakeEvent) -> dict[tuple[str, str], str]:
        """The state after the latest of the events that an event follows."""
        places = {self.stored_events[f].internal_metadata.stream_ordering: f for f in event.follows}
        return room.state_ids(self.stored_events[places[max(p or 0 for p in places)]])

    def write_after(self, event: FakeEvent) -> FakeEvent:
        room = self.rooms[event.room_id]
        before = dict(self._before(room, event))
        key = (event.type, event.state_key or "")
        if event.state_key is not None and key in before:
            old = self.stored_events[before[key]]
            if (old.sender, old.content) == (event.sender, event.content):
                return old  # Synapse writes nothing that says no more than what is there
            event.unsigned["replaces_state"] = old.event_id
        self._stored += 1
        event.internal_metadata.stream_ordering = place = self._stored
        event.received_ts = event.origin_server_ts
        # Synapse checks everything against the levels and rules that only one side goes by.
        states = [set(room.state_ids(self.stored_events[f]).values()) for f in event.follows]
        apart = {self.stored_events[e].type for e in self.allowed_by_one(states)}
        room.timeline.append(event)
        self.stored_events[event.event_id] = event
        if not apart & {"m.room.power_levels", "m.room.join_rules"}:
            for lost, was in room.joined(place, event).items():
                before.pop(lost, None)
                if was is not None:
                    before[lost] = was.event_id
        if event.state_key is not None:
            room.decided(place, event)
            before[key] = event.event_id
        room.aside[event.event_id] = before
        resolve(self._hs.event_rules.on_new_event(event.event_id))
        return event

    # -- room operations of ModuleApi -----------------------------------------

    async def get_profile_for_user(self, localpart: str) -> SimpleNamespace:
        profile = self.profiles.get(f"@{localpart}:{self.server_name}", {})
        return SimpleNamespace(
            avatar_url=profile.get("avatar_url"), display_name=profile.get("displayname")
        )

    async def create_room(
        self,
        user_id: str,
        config: dict[str, Any],
        ratelimit: bool = True,
        creator_join_profile: dict[str, Any] | None = None,
    ) -> tuple[str, str | None]:
        assert self.is_mine(user_id)
        assert config.get("room_version") == "12"
        self._room_serial += 1
        # Room version 12 IDs have no server part; the suffix keeps two fakes apart.
        room = FakeRoom(f"!room{self._room_serial}-{self.server_name.split('.')[0]}", user_id)
        self.rooms[room.room_id] = room
        creation = {"room_version": "12", **config.get("creation_content", {})}
        initial = {
            (e["type"], e.get("state_key", "")): e["content"]
            for e in config.get("initial_state", [])
        }
        try:
            create = self._event(room, "m.room.create", user_id, creation, "")
            create.event_id = "$" + room.room_id[1:]
            self._persist(room, create, local=True)
            self._persist(
                room,
                self._event(room, MEMBER, user_id, {"membership": "join"}, user_id),
                local=True,
            )
            pl = initial.pop(("m.room.power_levels", ""), None) or {"users": {}, "users_default": 0}
            assert user_id not in pl.get("users", {}), "v12: the creator must not be in users"
            self._persist(
                room, self._event(room, "m.room.power_levels", user_id, pl, ""), local=True
            )
            presets = {
                ("m.room.join_rules", ""): {"join_rule": "invite"},
                ("m.room.history_visibility", ""): {"history_visibility": "shared"},
                ("m.room.guest_access", ""): {"guest_access": "can_join"},
            }
            for key, content in presets.items():
                if key not in initial:
                    self._persist(
                        room, self._event(room, key[0], user_id, content, key[1]), local=True
                    )
            for (event_type, state_key), content in initial.items():
                self._persist(
                    room, self._event(room, event_type, user_id, content, state_key), local=True
                )
            if "name" in config:
                self._persist(
                    room,
                    self._event(room, "m.room.name", user_id, {"name": config["name"]}, ""),
                    local=True,
                )
        except Exception:
            del self.rooms[room.room_id]  # Synapse persists the batch or nothing
            raise
        return room.room_id, None

    def leave_unfinished(self, room_id: str) -> None:
        """What is there of a room when Synapse stops while it creates it: it stores the first
        two events one by one, and all others together."""
        room = self.rooms[room_id]
        del room.timeline[2:]
        room.state = {(event.type, event.state_key or ""): event for event in room.timeline}

    async def create_and_send_event_into_room(self, event_dict: dict[str, Any]) -> FakeEvent:
        room = self.rooms[event_dict["room_id"]]
        sender = event_dict["sender"]
        state_key = event_dict.get("state_key")
        assert event_dict["type"] != MEMBER
        self.state_calls.append((room.room_id, event_dict["type"], state_key or ""))
        if room.membership(sender) != "join":
            raise SynapseError(403, "not in room", Codes.FORBIDDEN)
        if state_key is not None:
            current = room.state.get((event_dict["type"], state_key))
            if (
                current is not None
                and current.content == event_dict["content"]
                and current.sender == sender
            ):
                return current  # Synapse deduplicates identical state
        event = self._event(room, event_dict["type"], sender, event_dict["content"], state_key)

        def authorize() -> None:
            self._authorize_state(room, sender, event.type, state_key, event.content)
            if event.type == "m.room.redaction":
                if self.redaction_failures:
                    raise self.redaction_failures.pop(0)
                self._prune(room, event)

        return self._persist(room, event, local=True, authorize=authorize)

    def _prune(self, room: FakeRoom, redaction: FakeEvent) -> None:
        """The service account redacts a member event: what stays is what it did."""
        assert room.level(redaction.sender) == INFINITE, "only the service account does that"
        event = self.stored_events[redaction.redacts]
        assert (event.type, event.room_id) == (MEMBER, room.room_id)
        event.content = {"membership": event.membership}
        self.events[event.event_id] = client_event(event)

    def _call(self, sender: str, target: str, room_id: str, membership: str) -> None:
        """One more membership change of this server; the test may have it fail."""
        self.membership_calls.append((sender, target, room_id, membership))
        for i, (predicate, error) in enumerate(self.membership_failures):
            if predicate(sender, target, room_id, membership):
                del self.membership_failures[i]
                raise error

    async def update_room_membership(
        self,
        sender: str,
        target: str,
        room_id: str,
        new_membership: str,
        content: dict[str, Any] | None = None,
        remote_room_hosts: list[str] | None = None,
    ) -> FakeEvent:
        if not self.is_mine(sender):
            raise RuntimeError(
                "Tried to send an event as a user that isn't local to this homeserver"
            )
        self._call(sender, target, room_id, new_membership)
        if room_id not in self.rooms:
            others = [self._hs.others.up.get(name) for name in remote_room_hosts or ()]
            for other in others:
                if new_membership == "join" and other is not None and room_id in other.rooms:
                    self.copy_rooms(other, [room_id])
                    return self.join_copy(target, room_id)
            raise SynapseError(404, "unknown room", Codes.NOT_FOUND)
        if new_membership == "invite" and not self.is_mine(target) and self.signature is not None:
            await self.signature(target, room_id)
        return self._membership(
            self.rooms[room_id], sender, target, new_membership, content or {}, local=True
        )

    async def get_room_state(
        self, room_id: str, event_filter: Iterable[tuple[str, str | None]] | None = None
    ) -> dict[tuple[str, str], FakeEvent]:
        room = self.rooms.get(room_id)
        if room is None:
            return {}
        if event_filter is None:
            return dict(room.state)
        wanted = list(event_filter)
        return {
            key: event
            for key, event in room.state.items()
            if any(key[0] == t and (sk is None or key[1] == sk) for t, sk in wanted)
        }

    # -- Matrix rules, as far as the tests need them --------------------------

    def _authorize_state(
        self,
        room: FakeRoom,
        sender: str,
        event_type: str,
        state_key: str | None,
        content: dict[str, Any],
    ) -> None:
        if room.level(sender) < room.needed(event_type, state_key is not None):
            raise SynapseError(403, f"{sender} may not send {event_type}", Codes.FORBIDDEN)
        if state_key is not None and state_key.startswith("@") and state_key != sender:
            raise SynapseError(
                403, "state keys starting with @ are the user's own", Codes.FORBIDDEN
            )
        if event_type == "m.room.power_levels" and room.creator in content.get("users", {}):
            raise SynapseError(400, "creator in users", Codes.BAD_JSON)

    def _membership(
        self,
        room: FakeRoom,
        sender: str,
        target: str,
        action: str,
        content: dict[str, Any],
        *,
        local: bool,
    ) -> FakeEvent:
        membership = {"kick": "leave", "unban": "leave"}.get(action, action)

        def authorize() -> None:
            current = room.membership(target)
            if action == "join":
                if sender != target:
                    raise SynapseError(403, "join for someone else", Codes.FORBIDDEN)
                rule = (room.content("m.room.join_rules") or {}).get("join_rule", "invite")
                allowed = current in ("join", "invite") or rule == "public"
                if rule == "restricted" and not allowed:
                    for allow in (room.content("m.room.join_rules") or {}).get("allow", []):
                        space = self.rooms.get(allow.get("room_id", ""))
                        if space is not None and space.membership(target) == "join":
                            allowed = True
                if current == "ban" or not allowed:
                    raise SynapseError(403, "You are not invited to this room.", Codes.FORBIDDEN)
            elif action == "invite":
                if current in ("join", "ban"):
                    raise SynapseError(
                        403, f"{target} is already in the room or banned", Codes.FORBIDDEN
                    )
                if room.membership(sender) != "join" or room.level(sender) < room.action_level(
                    "invite", 0
                ):
                    raise SynapseError(403, "may not invite", Codes.FORBIDDEN)
            elif action == "knock":
                rule = (room.content("m.room.join_rules") or {}).get("join_rule")
                if sender != target or rule != "knock" or current in ("join", "ban", "invite"):
                    raise SynapseError(403, "may not knock", Codes.FORBIDDEN)
            elif action in ("leave", "kick"):
                if sender == target:
                    if current not in ("join", "invite", "knock"):
                        raise SynapseError(403, "not in the room", Codes.FORBIDDEN)
                else:
                    if current not in ("join", "invite", "knock"):
                        raise SynapseError(403, "target is not in the room", Codes.FORBIDDEN)
                    if room.level(sender) < room.action_level("kick", 50) or room.level(
                        sender
                    ) <= room.level(target):
                        raise SynapseError(403, "may not kick", Codes.FORBIDDEN)
            elif action == "ban":
                if room.level(sender) < room.action_level("ban", 50) or room.level(
                    sender
                ) <= room.level(target):
                    raise SynapseError(403, "may not ban", Codes.FORBIDDEN)
            elif action == "unban":
                if current != "ban" or room.level(sender) < room.action_level("ban", 50):
                    raise SynapseError(403, "may not unban", Codes.FORBIDDEN)
            else:
                raise SynapseError(400, f"unknown membership {action}", Codes.BAD_JSON)

        event = self._event(room, MEMBER, sender, {**content, "membership": membership}, target)
        return self._persist(room, event, local=local, authorize=authorize)

    # -- messages and copies of other servers' rooms ---------------------------

    def message(
        self,
        sender: str,
        room_id: str,
        *,
        ts: int | None = None,
        depth: int | None = None,
        beside: bool = False,
    ) -> FakeEvent:
        """An encrypted message, sent here or (another server's user) arriving over
        federation; ``ts`` is its ``origin_server_ts``, now by default. ``depth``: how deep
        that server says that it lies. ``beside``: it does not follow the last event."""
        room = self.rooms[room_id]
        event = self._event(room, "m.room.encrypted", sender, {"ciphertext": "x"}, None)
        event.depth = depth if depth is not None else event.depth
        if beside:
            event.follows = [room.timeline[0].event_id]
        if ts is not None:
            event.origin_server_ts = ts
        return self._persist(room, event, local=self.is_mine(sender))

    def refused_message(
        self, sender: str, room_id: str, *, ts: int, depth: int | None = None
    ) -> FakeEvent:
        """A message from another server that ``check_event_for_spam`` refused. Synapse
        stores it without its content and builds nothing on it."""
        room = self.rooms[room_id]
        event = self._event(room, "m.room.encrypted", sender, {}, None)
        event.depth = depth if depth is not None else event.depth
        event.origin_server_ts, event.received_ts = ts, self.clock.now_ms
        event.internal_metadata.soft_failed = True
        self._stored += 1
        event.internal_metadata.stream_ordering = self._stored
        room.timeline.append(event)
        self.stored_events[event.event_id] = event
        return event

    def fetched_message(self, sender: str, room_id: str, *, ts: int, depth: int) -> FakeEvent:
        """A message from before this server came into the room, which it fetched because one
        of its users looked at what is there from before (backfill)."""
        room = self.rooms[room_id]
        event = self._event(room, "m.room.encrypted", sender, {"ciphertext": "x"}, None)
        earliest = min((e.received_ts for e in room.timeline), default=0)
        event.depth, event.origin_server_ts = depth, ts
        event.received_ts, event.follows = min(earliest, 0) - 1, []
        event.internal_metadata.received_ts = self.clock.now_ms
        room.timeline.insert(0, event)
        self.stored_events[event.event_id] = event
        return event

    def redact(self, sender: str, room_id: str, event_id: str) -> FakeEvent:
        """A user of any server deletes an event. Like Synapse: a user of this server
        needs the room's level for it unless the event is their own. A redaction from
        another server is stored whatever its sender may do, and only counts, so that the
        event is shown pruned from then on, with that level or from the event's server."""
        room = self.rooms[room_id]
        original = self.events[event_id]
        allowed = room.level(sender) >= room.action_level("redact", 50)
        local = self.is_mine(sender)
        if local and not allowed and sender != original["sender"]:
            raise SynapseError(403, "may not redact", Codes.FORBIDDEN)
        event = self._event(room, "m.room.redaction", sender, {"redacts": event_id}, None)
        if allowed or sender.split(":", 1)[1] == original["sender"].split(":", 1)[1]:
            original["content"] = {}
            original["unsigned"]["redacted_because"] = client_event(event)
        return self._persist(room, event, local=local)

    def copy_rooms(self, source: RoomServer, room_ids: Iterable[str]) -> None:
        """This server gets a copy of another server's rooms, as federation gives it
        once one of its users joins (``join_copy``)."""
        for room_id in room_ids:
            room = copy.deepcopy(source.rooms[room_id])
            self.rooms[room_id] = room
            self.stored_events |= {event.event_id: event for event in room.timeline}
        self._stored = max(self._stored, source._stored)  # what comes here is after that

    def join_copy(self, user_id: str, room_id: str) -> FakeEvent:
        """One of this server's users joins a copied room (the Matrix rules are the
        other server's to check)."""
        assert self.is_mine(user_id)
        room = self.rooms[room_id]
        event = self._event(room, MEMBER, user_id, {"membership": "join"}, user_id)
        return self._persist(room, event, local=False)

    def joined_local(self, room_id: str) -> int:
        return sum(1 for user in self.rooms[room_id].members() if self.is_mine(user))

    # -- users of other servers -----------------------------------------------

    def remote(
        self, sender: str, target: str, room_id: str, action: str, **content: Any
    ) -> FakeEvent:
        """A membership change made on another server, arriving over federation."""
        assert not self.is_mine(sender)
        return self._membership(
            self.rooms[room_id], sender, target, action, dict(content), local=False
        )

    def late_join(self, user_id: str, room_id: str) -> FakeEvent:
        """A join from another server that a ban was faster than. Synapse answers it as if they
        were in there now and tells the modules of it, but builds nothing on it."""
        room = self.rooms[room_id]
        event = self._event(room, MEMBER, user_id, {"membership": "join"}, user_id)
        self._stored += 1
        event.internal_metadata = FakeMetadata(self._stored, soft_failed=True)
        room.timeline.append(event)
        self.stored_events[event.event_id] = event
        resolve(self._hs.event_rules.on_new_event(event.event_id))
        return event

    def outside(
        self,
        sender: str,
        target: str,
        room_id: str,
        membership: str,
        *,
        creator: str = "",
        **content: Any,
    ) -> FakeEvent:
        """What becomes of somebody in a room of another server that nobody of this one is in:
        an invitation from there, an application to a community (knock), or the end of either.
        Synapse keeps these events, but does not list the room. With the first of them comes
        who created it, which is the ``creator`` or else the one who invites."""
        room = FakeRoom(room_id, creator or sender)
        event = self._event(room, MEMBER, sender, {**content, "membership": membership}, target)
        if membership in ("invite", "knock"):
            name = {"type": "m.room.name", "state_key": "", "sender": room.creator, "content": {}}
            event.unsigned[f"{membership}_room_state"] = [name, {**name, "type": "m.room.create"}]
        self._stored += 1
        event.internal_metadata = FakeMetadata(
            self._stored, outlier=True, received_ts=self.clock.now_ms
        )
        if not self.is_mine(sender):
            for spam_check in self.module_callbacks.get("check_event_for_spam", []):
                resolve(spam_check(event))
        self.stored_events[event.event_id] = event
        if self.is_mine(target):
            resolve(self._hs.event_rules.on_new_event(event.event_id))
        return event

    def remote_state(
        self, sender: str, room_id: str, event_type: str, state_key: str, content: dict[str, Any]
    ) -> FakeEvent:
        """A state event another server's user wrote (checked by Matrix rules only)."""
        assert not self.is_mine(sender)
        room = self.rooms[room_id]

        def authorize() -> None:
            self._authorize_state(room, sender, event_type, state_key, content)

        event = self._event(room, event_type, sender, content, state_key)
        return self._persist(room, event, local=False, authorize=authorize)


# ---------------------------------------------------------------------------


def _answer(status: int, body: Any) -> HttpResponse:
    return HttpResponse(status, json.dumps(body).encode())


class RoomAdminApi(FakeAdminApi):
    """``FakeAdminApi`` with the room endpoints of retention, on ``RoomServer``'s rooms.

    - ``GET /v1/rooms``: every room by room ID, with its creator (``noted_creators``) and the
      number of this server's joined members, in pages of offsets.
    - ``DELETE /v2/rooms`` without ``purge``: this server's users leave the room.
    - ``GET /v1/rooms/<room>/members``: the joined members; 404 for a room that is gone,
      but not for one that this server is no longer in.

    Purges and deletions end at once with ``purge_status`` and ``delete_status``.
    """

    def __init__(self, api: RoomServer) -> None:
        super().__init__(api)
        self.room_api = api
        #: Rooms that this server's users were taken out of through the admin API, in order.
        self.shut_down: list[str] = []
        self.delete_status = "complete"

    @property
    def purges(self) -> list[tuple[str, str]]:
        """(room ID, token of the cut) of every purge started."""
        return self.room_api._hs.pagination.purges

    @property
    def purge_status(self) -> str:
        return self.room_api._hs.pagination.outcome

    @purge_status.setter
    def purge_status(self, status: str) -> None:
        self.room_api._hs.pagination.outcome = status

    def _builtin(self, method: str, path: str, body: Any, admin: str) -> HttpResponse:
        api = self.room_api
        match = re.fullmatch(r"/v1/rooms\?from=(\d+)&limit=(\d+)", path)
        if match and method == "GET":
            start, limit = int(match.group(1)), int(match.group(2))
            ids = sorted(api.rooms)
            rooms = []
            for room_id in ids[start : start + limit]:
                rooms.append(
                    {
                        "room_id": room_id,
                        "creator": api.noted_creators.get(room_id, api.rooms[room_id].creator),
                        "joined_local_members": api.joined_local(room_id),
                    }
                )
            answer: dict[str, Any] = {"rooms": rooms, "offset": start, "total_rooms": len(ids)}
            if start + limit < len(ids):
                answer["next_batch"] = start + limit
            return _answer(200, answer)
        match = re.fullmatch(r"/v1/purge_history_status/([^/]+)", path)
        if match and method == "GET":
            failed = match.group(1) in api._hs.pagination.failed_purges
            return _answer(200, {"status": "failed" if failed else self.purge_status})
        match = re.fullmatch(r"/v2/rooms/([^/?]+)", path)
        if match and method == "DELETE":
            room_id = unquote(match.group(1))
            room = api.rooms[room_id]
            for user in [u for u in room.members() if api.is_mine(u)]:
                api._membership(room, user, user, "leave", {}, local=True)
            assert not body["purge"]
            self.shut_down.append(room_id)
            return _answer(200, {"delete_id": f"delete{len(self.shut_down)}"})
        if re.fullmatch(r"/v2/rooms/delete_status/[^/]+", path) and method == "GET":
            return _answer(200, {"status": self.delete_status})
        match = re.fullmatch(r"/v1/rooms/([^/?]+)/members", path)
        if match and method == "GET":
            room = api.rooms.get(unquote(match.group(1)))
            if room is None:
                return _answer(404, {"errcode": "M_NOT_FOUND", "error": "Room not found"})
            members = sorted(room.members())
            return _answer(200, {"members": members, "total": len(members)})
        return super()._builtin(method, path, body, admin)


SERVICE = "@usir-service:hs1.usir.test"
CLIENT = "/_usir/client/v1"


@dataclass
class Server:
    """One homeserver running the community package (and others, if asked)."""

    api: RoomServer
    module: UsirModule
    admin: RoomAdminApi
    subpackages: tuple[str, ...] = ("community",)
    tunables: dict[str, Any] = field(default_factory=dict)

    def part(self, name: str) -> Any:
        return self.module.part(name)

    @property
    def community(self) -> Community:
        community: Community = self.module.part("community")
        return community

    def post(self, path: str, body: Any, token: str) -> tuple[int, dict[str, Any]]:
        request = FakeRequest("POST", CLIENT + path, json_body=body, access_token=token)
        result: tuple[int, dict[str, Any]] = resolve(
            self.module.ctx.router.dispatch(Group.CLIENT, request)
        )
        return result

    def create_community(
        self, owner_localpart: str, *, join_mode: str = "open", **fields: Any
    ) -> str:
        token = self.api.login(owner_localpart)
        body = {"v": 1, "name": "读书会", "join_mode": join_mode, **fields}
        status, answer = self.post("/communities", body, token)
        assert status == 200, answer
        return str(answer["space_id"])

    def settle(self, rounds: int = 50, horizon_ms: int = SOON_MS) -> None:
        """Let the reconciler's pending passes run (debounce, retries), in time order.

        Only calls due within ``horizon_ms`` run: a mute ending in an hour does not."""
        for _ in range(rounds):
            limit = self.api.clock.now_ms + horizon_ms
            pending = [c for c in self.api.delayed_calls if c.active() and c.due_ms <= limit]
            if not pending:
                return
            self.api.advance(max(0, min(c.due_ms for c in pending) - self.api.clock.now_ms))
        raise AssertionError("the reconciler did not settle")

    def restart(self) -> Server:
        """A new process on the same database: memory and pending calls are gone."""
        return self._go_on_with(self.api.db, self.api.rooms, self.api.stored_events)

    def back_up(self) -> Callable[..., Server]:
        """Returns what goes back to how it is now, on a new process, as the deployment does it
        with its ``after-restore.sql``. ``left_alone``: the servers that did not answer at that
        time (``FakeOtherServers``); ``horizon_ms`` as for ``settle``."""
        script = AFTER_RESTORE.read_text(encoding="utf-8")
        [of_ours] = re.findall(r"^UPDATE usir_[^;]+;$", script, re.MULTILINE)
        db = SqliteDatabase()
        self.api.db.conn.backup(db.conn)
        rooms, stored = copy.deepcopy((self.api.rooms, self.api.stored_events))

        def bring_back(*, left_alone: Iterable[str] = (), horizon_ms: int = SOON_MS) -> Server:
            restored = SqliteDatabase()
            db.conn.backup(restored.conn)
            place = "CREATE TEMP TABLE events_stream_seq AS SELECT ? AS last_value"
            restored.conn.execute(place, (self.api._stored,))
            restored.conn.execute(of_ours)
            then = copy.deepcopy((rooms, stored))
            return self._go_on_with(restored, *then, left_alone, horizon_ms)

        return bring_back

    def _go_on_with(
        self,
        db: SqliteDatabase,
        rooms: dict[str, FakeRoom],
        stored: dict[str, FakeEvent],
        left_alone: Iterable[str] = (),
        horizon_ms: int = SOON_MS,
    ) -> Server:
        api = RoomServer(self.api.server_name)
        api.db, api.rooms, api.stored_events = db, rooms, stored
        api.users = self.api.users
        api.access_tokens = self.api.access_tokens
        api.clock = self.api.clock
        api._events = self.api._events
        api._stored = self.api._stored
        api.events = self.api.events
        api.profiles = self.api.profiles
        api._room_serial = self.api._room_serial
        api.media = self.api.media
        api.noted_creators = self.api.noted_creators
        api.signature = self.api.signature
        api._hs.others.up = self.api._hs.others.up
        api._hs.others.failing = self.api._hs.others.failing
        api._hs.others.left_alone |= {*left_alone}
        for call in self.api.delayed_calls:
            if call.active():
                call.cancel()
        return _start(api, self.tunables, self.subpackages, horizon_ms)


def start_server(
    server_name: str = "hs1.usir.test",
    *,
    subpackages: Iterable[str] = ("community",),
    **tunables: Any,
) -> Server:
    """A homeserver with the community package (by default only that one), started."""
    return _start(RoomServer(server_name), tunables, tuple(subpackages))


def _hold_to_the_contracts(router: Router) -> None:
    """Whatever a test makes the module answer, the contract has to say too."""
    dispatch = router.dispatch

    async def checked(group: Group, request: Any) -> tuple[int, dict[str, Any]] | None:
        method, path = request.method.decode(), request.path.decode()
        try:
            answer = await dispatch(group, request)
        except SynapseError as e:
            contracts.check(method, path, e.code, e.error_dict(None))
            raise
        if answer is not None:
            contracts.check(method, path, *answer)
        return answer

    router.dispatch = checked  # type: ignore[method-assign]


def _start(
    api: RoomServer,
    tunables: dict[str, Any],
    subpackages: tuple[str, ...],
    horizon_ms: int = SOON_MS,
) -> Server:
    admin = RoomAdminApi(api)
    config = {"subpackages": list(subpackages), "tunables": tunables}
    module = UsirModule(
        UsirModule.parse_config(config),
        api,  # type: ignore[arg-type]
        http=admin,
    )
    assert resolve(module.started)
    _hold_to_the_contracts(module.ctx.router)
    server = Server(api, module, admin, subpackages, dict(tunables))
    server.settle(horizon_ms=horizon_ms)  # the start-up full pass
    return server
