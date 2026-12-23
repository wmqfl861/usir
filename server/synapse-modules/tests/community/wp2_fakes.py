# SPDX-License-Identifier: AGPL-3.0-only
"""A simulated homeserver with rooms, for the community tests.

``RoomServer`` extends common's ``FakeModuleApi`` with the room operations of Synapse's
``ModuleApi`` that the community package uses, and enough of the Matrix rules to
matter: power levels (room version 12: the creator has unlimited power and must not
appear in ``users``), join rules (public, knock, invite, restricted to a space),
kicks and bans needing a higher level, deduplication of identical state. Like
Synapse it calls ``check_event_allowed`` before an event of this server exists
(events of other servers skip it) and ``on_new_event`` after.

Users of other servers act through ``remote_*`` helpers, as if their events came
over federation. Everything resolves synchronously.
"""

from __future__ import annotations

import copy
import json
import re
from collections.abc import Awaitable, Callable, Iterable
from dataclasses import dataclass, field
from types import SimpleNamespace
from typing import Any
from urllib.parse import unquote

import pytest
from canonicaljson import encode_canonical_json
from synapse.api.constants import MAX_DEPTH, MAX_PDU_SIZE, Direction
from synapse.api.errors import EventSizeError, NotFoundError
from synapse.http.client import BodyExceededMaxSize, read_body_with_max_size
from synapse.module_api.errors import Codes, SynapseError
from synapse.types import RoomStreamToken
from synapse.util.clock import Clock
from twisted.internet import task
from twisted.web.iweb import UNKNOWN_LENGTH

from tests import contracts
from usir_synapse import UsirModule
from usir_synapse.common.router import Group, Router
from usir_synapse.common.service import HttpResponse
from usir_synapse.common.testing import FakeAdminApi, FakeModuleApi, FakeRequest, resolve
from usir_synapse.community import Community

INFINITE = 10**9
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
    #: Written without knowledge of the end of the history at that time, which stays one.
    beside: bool = False
    #: Not shown as part of the timeline: state that a purge went over.
    outlier: bool = False
    #: When this server stored it; only told for what it fetched later.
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
    #: ``replaces_state``: the state event it replaced, as Synapse records it.
    unsigned: dict[str, Any] = field(default_factory=dict)
    internal_metadata: FakeMetadata = field(default_factory=FakeMetadata)
    #: When this server got it (``FakeRoom.arrivals``); below zero for what it fetched
    #: later from the past of the room, the last such event first.
    received_ts: int = 0

    def get_state_key(self) -> str | None:
        return self.state_key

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

    def history(self) -> list[FakeEvent]:
        """What the next event builds on: not what this server soft-failed."""
        return [e for e in self.timeline if not e.internal_metadata.is_soft_failed()]

    def ends(self) -> list[FakeEvent]:
        """What the next event follows."""
        ends = []
        for event in reversed(self.history()):
            ends.append(event)
            if not event.internal_metadata.beside:
                break
        return ends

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


class FakeMemberHandler:
    """Synapse's ``RoomMemberHandler.update_membership``, which ``ModuleRooms`` calls
    instead of ``ModuleApi.update_room_membership`` to skip the rate limits."""

    def __init__(self, server: RoomServer) -> None:
        self._server = server
        #: The ``ratelimit`` argument of every call.
        self.ratelimits: list[bool] = []
        # ``community.restricted_joins`` and ``community.withdrawals`` replace them, see
        # ``FakeHomeServer``.
        self._should_perform_remote_join: Any = None
        self.remote_rescind_knock: Any = None

    async def update_membership(
        self,
        requester: Any,
        target: Any,
        room_id: str,
        action: str,
        *,
        content: dict[str, Any] | None = None,
        ratelimit: bool = True,
    ) -> tuple[str, int]:
        self.ratelimits.append(ratelimit)
        event = await self._server.update_room_membership(
            requester.user.to_string(), target.to_string(), room_id, action, content
        )
        return event.event_id, 0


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
    """Synapse's ``FederationSender.wake_destination``, and the transactions that
    ``community.reminders`` sends."""

    def __init__(self, server: RoomServer) -> None:
        self._server = server
        #: Every server woken, in order, with how many events were stored by then.
        self.woken: list[tuple[str, int]] = []
        #: The events of every transaction, in order, with the server it went to.
        self.transactions: list[tuple[str, list[FakeEvent]]] = []
        #: Raised by the next transaction, if set.
        self.failure: Exception | None = None
        self._transaction_manager = SimpleNamespace(send_new_transaction=self._send)

    def wake_destination(self, destination: str) -> None:
        self.woken.append((destination, self._server._stored))

    async def _send(self, destination: str, events: list[FakeEvent], edus: list[Any]) -> None:
        assert not edus
        if self.failure is not None:
            error, self.failure = self.failure, None
            raise error
        self.transactions.append((destination, events))


class FakeFederationHandler:
    """Synapse's ``FederationHandler.on_make_join_request``, by which another server asks
    for a join of one of its users; ``RoomServer.remote`` then brings the join."""

    def __init__(self, server: RoomServer) -> None:
        self._server = server
        self.on_get_missing_events: Any = None
        self.get_persisted_pdu: Any = None

    async def on_make_join_request(self, origin: str, room_id: str, user_id: str) -> FakeEvent:
        room = self._server.rooms[room_id]
        return self._server._event(room, MEMBER, user_id, {"membership": "join"}, user_id)


class FakeStateController:
    """Synapse's ``StateStorageController.get_current_hosts_in_room``."""

    def __init__(self, server: RoomServer) -> None:
        self._server = server

    async def get_current_state_ids(
        self, room_id: str, state_filter: Any, await_full_state: bool = True
    ) -> dict[tuple[str, str], str]:
        state = self._server.rooms[room_id].state
        return state_filter.filter_state({key: event.event_id for key, event in state.items()})

    async def get_current_hosts_in_room(self, room_id: str) -> set[str]:
        return {user.split(":", 1)[1] for user in self._server.rooms[room_id].members()}


class FakeStore:
    """What the module reads through Synapse's main store."""

    def __init__(self, server: RoomServer) -> None:
        self._server = server
        #: People of other servers whose devices this server stopped following.
        self.unsubscribed: set[str] = set()
        #: Those of whose devices it has a list that it takes for current.
        self.devices_known: set[str] = set()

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
    ) -> FakeEvent | None:
        event = self._server.stored_events.get(event_id)
        if event is None or check_room_id not in (None, event.room_id):
            if not allow_none:
                raise NotFoundError(f"no event {event_id}")
            return None
        return event

    async def get_events(
        self, event_ids: Iterable[str], redact_behaviour: Any = None
    ) -> dict[str, FakeEvent]:
        return {event_id: self._server.stored_events[event_id] for event_id in event_ids}

    async def expire_event(self, event_id: str) -> None:
        self._server.stored_events[event_id].content = {}

    # The order of arrival is told by the time here (``FakeRoom.arrivals``).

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
        assert direction is Direction.FORWARDS
        arrivals = self._server.rooms[room_id].arrivals()
        found = [(at, e) for at, e in arrivals if from_key.stream < at <= to_key.stream]
        page = found[:limit]
        place = RoomStreamToken(stream=page[-1][0]) if page else to_key
        return [event for _, event in page], place, len(found) > limit

    @property
    def db_pool(self) -> SimpleNamespace:
        async def run(description: str, function: Callable[..., Any], *args: Any) -> Any:
            return function(None, *args)

        return SimpleNamespace(runInteraction=run)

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

    async def purge_room(self, room_id: str, force: bool) -> None:
        assert force
        if self.failures:
            raise self.failures.pop(0)
        self.server.rooms.pop(room_id, None)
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
        self.clock = Clock(task.Clock(), server.server_name)  # type: ignore[arg-type]
        self.member_handler = FakeMemberHandler(server)
        self.device_messages = FakeDeviceMessageHandler()
        self.federation_sender = FakeFederationSender(server)
        self.pagination = FakePaginationHandler(server)
        self.storage_controllers = SimpleNamespace(state=FakeStateController(server))
        self.datastores = SimpleNamespace(main=FakeStore(server))
        self.event_rules = FakeEventRules(server)
        # The parts that ``community.restricted_joins``, ``community.withdrawals`` and
        # ``community.removals`` build on have tests of their own: the fake rooms check joins
        # themselves, nobody here knocks on rooms of other servers, and no server asks this
        # one what happened in a room.
        self.event_auth = SimpleNamespace(
            get_user_which_could_invite=None, assert_host_in_room=None
        )
        self.federation = FakeFederationHandler(server)
        self.federation_server = SimpleNamespace(
            on_state_ids_request=None, on_room_state_request=None, on_event_auth=None
        )
        # Nor does an invitation go through Synapse's requests here, see
        # ``RoomServer.signature``.
        self.transport = SimpleNamespace(send_invite_v2=None)
        # Events are announced as they come here (``community.held_back``).
        self.notifier = SimpleNamespace(add_replication_callback=lambda announce: None)

    def is_mine(self, user: Any) -> bool:
        return self._server.is_mine(user.to_string())

    def get_clock(self) -> Clock:
        return self.clock

    def get_room_member_handler(self) -> FakeMemberHandler:
        return self.member_handler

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
        return SimpleNamespace(third_party_event_rules=self.event_rules)

    def get_event_auth_handler(self) -> SimpleNamespace:
        return self.event_auth

    def get_federation_handler(self) -> FakeFederationHandler:
        return self.federation

    def get_federation_server(self) -> SimpleNamespace:
        return self.federation_server

    def get_federation_client(self) -> SimpleNamespace:
        return SimpleNamespace()

    def get_federation_transport_client(self) -> SimpleNamespace:
        return self.transport

    def get_notifier(self) -> SimpleNamespace:
        return self.notifier

    def get_profile_handler(self) -> SimpleNamespace:
        return SimpleNamespace()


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
        return FakeEvent(
            event_id=f"$e{self._events}",
            room_id=room.room_id,
            type=event_type,
            sender=sender,
            content=copy.deepcopy(content),
            origin_server_ts=self.clock.now_ms,
            depth=min(room.depth() + 1, MAX_DEPTH),
            state_key=state_key,
        )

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
        before = dict(room.state)
        if local:
            context = FakeEventContext(before)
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
        if event.state_key is not None and (event.type, event.state_key) in before:
            event.unsigned["replaces_state"] = before[(event.type, event.state_key)].event_id
        self._stored += 1
        event.internal_metadata.stream_ordering = self._stored
        event.received_ts = event.origin_server_ts
        room.timeline.append(event)
        # What the admin API's room context answers for it (FakeAdminApi).
        self.events[event.event_id] = client_event(event)
        self.stored_events[event.event_id] = event
        if event.state_key is not None:
            room.state[(event.type, event.state_key)] = event
            if event.type == MEMBER and not any(self.is_mine(u) for u in room.members()):
                room.state.clear()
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

        return self._persist(room, event, local=True, authorize=authorize)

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
        self.membership_calls.append((sender, target, room_id, new_membership))
        for i, (predicate, error) in enumerate(self.membership_failures):
            if predicate(sender, target, room_id, new_membership):
                del self.membership_failures[i]
                raise error
        if room_id not in self.rooms:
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
        current = room.membership(target)
        membership = {"kick": "leave", "unban": "leave"}.get(action, action)

        def authorize() -> None:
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
        event.internal_metadata.beside = beside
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
        event.received_ts = min(earliest, 0) - 1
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

    def settle(self, rounds: int = 50, horizon_ms: int = 120_000) -> None:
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
        api = RoomServer(self.api.server_name)
        api.db = self.api.db
        api.rooms = self.api.rooms
        api.users = self.api.users
        api.access_tokens = self.api.access_tokens
        api.clock = self.api.clock
        api._events = self.api._events
        api._stored = self.api._stored
        api.events = self.api.events
        api.stored_events = self.api.stored_events
        api.profiles = self.api.profiles
        api._room_serial = self.api._room_serial
        api.media = self.api.media
        api.noted_creators = self.api.noted_creators
        api.signature = self.api.signature
        for call in self.api.delayed_calls:
            if call.active():
                call.cancel()
        return _start(api, self.tunables, self.subpackages)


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


def _start(api: RoomServer, tunables: dict[str, Any], subpackages: tuple[str, ...]) -> Server:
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
    server.settle()  # the start-up full pass
    return server
