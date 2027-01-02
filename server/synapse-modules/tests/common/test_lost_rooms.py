# SPDX-License-Identifier: AGPL-3.0-only
"""The rooms that this server lost by going back to a backup (``common.lost_rooms``), with
Synapse's own signatures and events. On two real servers: tests/e2e/wp2/test_recovery.py."""

from __future__ import annotations

import inspect
import itertools
import json
import logging
import re
from collections.abc import Callable
from pathlib import Path
from types import SimpleNamespace
from typing import Any
from urllib.parse import unquote

import pytest
from signedjson.key import (
    encode_signing_key_base64,
    encode_verify_key_base64,
    generate_signing_key,
    get_verify_key,
)
from synapse.api.errors import HttpResponseException, RequestSendFailed, SynapseError
from synapse.api.room_versions import RoomVersions
from synapse.app.homeserver import SynapseHomeServer
from synapse.config.homeserver import HomeServerConfig
from synapse.crypto.event_signing import add_hashes_and_signatures
from synapse.events import make_event_from_dict
from synapse.federation.federation_client import FederationClient
from synapse.federation.federation_server import FederationServer
from synapse.handlers.message import EventCreationHandler
from synapse.handlers.room_member import RoomMemberHandler
from synapse.http.matrixfederationclient import MatrixFederationHttpClient, _handle_response
from synapse.server import HomeServer
from synapse.storage.databases.main import DataStore
from synapse.util.clock import Clock
from twisted.internet import defer, task
from twisted.web.http_headers import Headers
from twisted.web.iweb import UNKNOWN_LENGTH

from tests.restores import AFTER_RESTORE, note_a_restore
from usir_synapse import UsirModule
from usir_synapse.common import lost_rooms
from usir_synapse.common.lost_rooms import (
    ACCEPTED_S,
    ASK_AFTER_MS,
    ASK_AGAIN_MAX_MS,
    ASK_AGAIN_MIN_MS,
    ASK_FOR_MS,
    AT_ONCE,
    MOST_JOINS,
    REFUSED_MS,
    RETRY_MAX_MS,
    SHORT_ANSWER,
    TASK,
    TELL_AFTER_MS,
)
from usir_synapse.common.rooms import RoomClass, RoomKind
from usir_synapse.common.router import Gate
from usir_synapse.common.testing import (
    START_MS,
    FakeAdminApi,
    FakeModuleApi,
    FakePolicy,
    FakeUser,
    resolve,
    started,
)

HS1, HS2, HS3, MADE_UP = "hs1.usir.test", "hs2.usir.test", "hs3.usir.test", "x.usir.test"
ANN, ZOE, SERVICE = f"@ann:{HS1}", f"@zoe:{HS1}", f"@usir-service:{HS1}"
BOB, CAT, THEIR_SERVICE = f"@bob:{HS2}", f"@cat:{HS3}", f"@usir-service:{HS2}"
KEYS = {host: generate_signing_key("a_test") for host in (HS1, HS2, HS3, MADE_UP)}

MINUTE_MS = 60_000
#: Now is ``START_MS``. A backup of an hour ago was restored five minutes ago.
BACKUP_MS, RESTORED_MS = START_MS - 60 * MINUTE_MS, START_MS - 5 * MINUTE_MS
SINCE_MS = START_MS - 30 * MINUTE_MS

Pdu = dict[str, Any]
SERIAL = itertools.count()

#: What is read of Synapse's own tables. tests/community/test_synapse_two_servers.py reads the
#: real ones.
SYNAPSES_TABLES = [
    "DROP TABLE IF EXISTS events",  # of ``note_a_restore``
    "CREATE TABLE events (event_id TEXT, sender TEXT)",
    "CREATE TABLE current_state_events"
    " (event_id TEXT, room_id TEXT, type TEXT, state_key TEXT, membership TEXT)",
    "CREATE TABLE local_current_membership (room_id TEXT, user_id TEXT, membership TEXT)",
]


def signed(pdu: Pdu, host: str = HS1, key: Any = None) -> Pdu:
    pdu = {"prev_events": [], "auth_events": [], "depth": 7, **pdu, "hashes": {}, "signatures": {}}
    add_hashes_and_signatures(RoomVersions.V12, pdu, host, key or KEYS[host])
    return pdu


def id_of(pdu: Pdu) -> str:
    return make_event_from_dict(dict(pdu), RoomVersions.V12).event_id


class Room:
    """A room as the other servers have it."""

    def __init__(self, creator: str) -> None:
        content = {"room_version": "12", "org.usir.test": next(SERIAL)}
        self.create = self._event(creator, "m.room.create", "", content, SINCE_MS)
        self.room_id = "!" + id_of(self.create)[1:]
        self.state = {("m.room.create", ""): self.create}
        #: What is not in the state yet, as it came last.
        self.latest: Pdu = {}
        #: Others that came at the same time.
        self.latest_as_well: list[Pdu] = []

    def _event(
        self, sender: str, event_type: str, state_key: str | None, content: Pdu, ts: int
    ) -> Pdu:
        pdu = {"type": event_type, "sender": sender, "content": content, "origin_server_ts": ts}
        if state_key is not None:
            pdu["state_key"] = state_key
        if event_type != "m.room.create":
            pdu["room_id"] = self.room_id
        return signed(pdu, sender.split(":", 1)[1])

    def put(self, sender: str, event_type: str, state_key: str, content: Pdu) -> Pdu:
        pdu = self._event(sender, event_type, state_key, content, SINCE_MS)
        self.state[event_type, state_key] = pdu
        return pdu

    def joins(self, *user_ids: str, ts: int = SINCE_MS, **content: Any) -> Room:
        for user_id in user_ids:
            content = {"membership": "join", **content}
            pdu = self._event(user_id, "m.room.member", user_id, content, ts)
            self.state["m.room.member", user_id] = pdu
        return self

    def says(self, sender: str, text: str = "还在吗") -> Pdu:
        self.latest = self._event(sender, "m.room.message", None, {"body": text}, START_MS)
        return self.latest

    def changes(self, sender: str, event_type: str, state_key: str, content: Pdu) -> Pdu:
        """The state has it only for whoever asks for a later event."""
        self.latest = self._event(sender, event_type, state_key, content, START_MS)
        return self.latest


def chat(creator: str = BOB, *others: str) -> Room:
    return Room(creator).joins(creator, *(others or (ANN,)))


def members_of(room: Room) -> list[str]:
    return [key for kind, key in room.state if kind == "m.room.member"]


def community(*in_space: str, parent: str = "", service: str = THEIR_SERVICE) -> tuple[Room, Room]:
    """The space of a community of hs2, and a channel that ANN is in."""
    space, channel = Room(service).joins(BOB, *in_space), chat(service)
    space.says(BOB)
    channel.put(service, "m.space.parent", parent or space.room_id, {"via": [HS2]})
    return space, channel


class Others:
    """What the other servers answer, over Synapse's client."""

    def __init__(self) -> None:
        self.rooms: list[Room] = []
        self.asked: list[tuple[str, str]] = []
        self.asked_about: list[str] = []
        #: Who is said to want to join, and who may not.
        self.named: list[str] = []
        self.removed: dict[str, int] = {}
        self.silent: set[str] = set()
        #: Requests wait for this, if there is one.
        self.wait: defer.Deferred[None] | None = None
        self.change: Callable[[Any], Any] = lambda answer: answer

    async def get_json(
        self,
        destination: str,
        path: str,
        args: Any = None,
        retry_on_dns_fail: bool = True,
        timeout: int | None = None,
        ignore_backoff: bool = False,
        try_trailing_slash_on_400: bool = False,
        parser: Any = None,
    ) -> Any:
        assert (retry_on_dns_fail, timeout, ignore_backoff) == (False, 20_000, True)
        what, _, rest = path.removeprefix("/_matrix/federation/v1/").partition("/")
        self.asked.append((destination, what))
        self.asked_about.append(unquote(rest.split("/")[0]))
        if self.wait is not None:
            await self.wait
        if destination in self.silent:
            raise RequestSendFailed(TimeoutError(), can_retry=True)
        answer = getattr(self, f"_{what}")(*map(unquote, rest.split("/")), **(args or {}))
        text = json.dumps(self.change(answer)).encode()
        if len(text) >= parser.MAX_RESPONSE_SIZE:
            raise RequestSendFailed(ValueError("too long"), can_retry=False)
        parser.write(text[:100])
        parser.write(text[100:])
        picked = parser.finish()
        assert not isinstance(picked, dict) or "pdus" not in picked  # the answer is gone
        return picked

    def _state(self, room_id: str, event_id: str) -> Any:
        [room] = [room for room in self.rooms if room.room_id == room_id]
        assert event_id == id_of(room.latest)
        return {"pdus": list(room.state.values()), "auth_chain": []}

    def _make_join(self, room_id: str, user_id: str, ver: str) -> Any:
        [room] = [room for room in self.rooms if room.room_id == room_id]
        assert ver == "12"
        self.named.append(user_id)
        if user_id in self.removed:
            raise HttpResponseException(self.removed[user_id], "no", b"{}")
        latest = [id_of(pdu) for pdu in (room.latest, *room.latest_as_well)]
        return {"room_version": "12", "event": {"prev_events": latest}}

    def _event(self, event_id: str) -> Any:
        latest = [pdu for room in self.rooms for pdu in (room.latest, *room.latest_as_well)]
        return {"pdus": [pdu for pdu in latest if pdu and id_of(pdu) == event_id]}

    async def get_pdu(
        self, destinations: Any, event_id: str, room_version: Any, timeout: int | None = None
    ) -> Any:
        """Of ``FederationClient``: with its signatures, or none."""
        [server] = destinations
        self.asked.append((server, "pdu"))
        pdus = [] if server in self.silent else self.change(self._event(event_id)["pdus"])
        for pdu in pdus:
            return SimpleNamespace(pdu=make_event_from_dict(dict(pdu), room_version))


class Store:
    def __init__(self) -> None:
        #: The rooms that this server is in.
        self.here: set[str] = set()
        #: What it knows of the memberships of its users.
        self.known: dict[tuple[str, str], Pdu] = {}
        #: Who is in them, and their state.
        self.members: dict[str, list[str]] = {}
        self.state: dict[str, dict[tuple[str, str], Pdu]] = {}
        #: The events that it has.
        self.timeline: set[str] = set()
        #: How often it was asked for the state of a room.
        self.looked = 0
        #: The latest events of the rooms.
        self.latest: dict[str, list[Pdu]] = {}
        #: The answers left until what somebody else sent shows, and the room as it is then.
        self.coming: dict[str, tuple[int, Room]] = {}

    def has(self, room: Room, members: list[str]) -> None:
        self.here.add(room.room_id)
        self.members[room.room_id] = members
        self.state[room.room_id] = room.state

    def takes(self, room: Room) -> None:
        """What somebody else sent last."""
        self.timeline.add(id_of(room.latest))
        self.members[room.room_id] = members_of(room)
        self.latest.setdefault(room.room_id, []).append(room.latest)

    async def is_host_joined(self, room_id: str, host: str) -> bool:
        if host == HS1:
            return room_id in self.here
        if room_id in self.coming:
            answers, room = self.coming.pop(room_id)
            if answers:
                self.coming[room_id] = (answers - 1, room)
            else:
                self.takes(room)
        return any(user_id.endswith(f":{host}") for user_id in self.members[room_id])

    async def get_latest_event_ids_in_room(self, room_id: str) -> frozenset[str]:
        return frozenset(map(id_of, self.latest[room_id]))

    async def get_events(self, event_ids: Any) -> dict[str, Any]:
        events = [pdu for latest in self.latest.values() for pdu in latest]
        found = {id_of(pdu): make_event_from_dict(dict(pdu), RoomVersions.V12) for pdu in events}
        return {event_id: found[event_id] for event_id in event_ids}

    async def get_local_users_in_room(self, room_id: str) -> list[str]:
        return [user_id for user_id in self.members[room_id] if user_id.endswith(f":{HS1}")]

    async def have_events_in_timeline(self, event_ids: Any) -> set[str]:
        return self.timeline & {*event_ids}

    async def get_room_state(self, room_id: str, event_filter: Any) -> Any:
        """Of the module API."""
        assert event_filter == [("m.space.parent", None)]
        self.looked += 1
        return {
            key: SimpleNamespace(sender=pdu["sender"], state_key=pdu["state_key"])
            for key, pdu in self.state[room_id].items()
            if key[0] == "m.space.parent"
        }

    async def get_local_current_membership_for_user_in_room(
        self, user_id: str, room_id: str
    ) -> tuple[str | None, str | None]:
        pdu = self.known.get((user_id, room_id))
        return (None, None) if pdu is None else (pdu["content"]["membership"], id_of(pdu))

    async def get_event(self, event_id: str, allow_none: bool = False) -> Any:
        assert allow_none
        [pdu] = [pdu for pdu in self.known.values() if id_of(pdu) == event_id]
        return make_event_from_dict(dict(pdu), RoomVersions.V12)


class Server:
    """Synapse's ``HomeServer``, as far as it takes part."""

    hostname = HS1
    signing_key = KEYS[HS1]

    def __init__(self, others: Others) -> None:
        self.others, self.store = others, Store()
        self.reactor = task.Clock()
        self.clock = Clock(self.reactor, HS1)  # type: ignore[arg-type]
        self.joined: list[dict[str, Any]] = []
        #: What a join is refused with.
        self.refused: dict[str, SynapseError] = {}
        self.handled: list[Any] = []
        #: How many answers it takes until what came shows, in a room that this server has.
        #: None if it is refused, because nobody has what came before it any more.
        self.slow: int | None = 0
        #: The rooms in which something was written that follows all of the latest.
        self.told: list[str] = []

    def get_clock(self) -> Clock:
        return self.clock

    def get_datastores(self) -> Any:
        return SimpleNamespace(main=self.store)

    def get_federation_transport_client(self) -> Any:
        return SimpleNamespace(client=self.others)

    def get_federation_client(self) -> Any:
        return self.others

    def get_federation_server(self) -> Any:
        return self

    def get_room_member_handler(self) -> Any:
        return self

    def get_event_creation_handler(self) -> Any:
        return self

    async def _handle_pdus_in_txn(self, origin: str, transaction: Any, request_time: int) -> Any:
        """Synapse answers, and goes on by itself, also to get what came before."""
        self.handled.append((origin, transaction, request_time))
        for room in self.others.rooms if self.slow is not None else ():
            if room.latest in transaction.pdus and room.room_id in self.store.latest:
                self.store.coming[room.room_id] = (self.slow, room)
        return {"$event": {"error": "of Synapse's own"}}

    async def _send_dummy_event_after_room_join(self, room_id: str) -> None:
        self.told.append(room_id)

    async def update_membership(self, **options: Any) -> tuple[str, int]:
        user_id = options["requester"].user.to_string()
        assert (options["target"].to_string(), options["action"]) == (user_id, "join")
        assert options["ratelimit"] is False
        assert isinstance(options["remote_room_hosts"], list)  # Synapse adds to it
        self.joined.append(options)
        if user_id in self.refused:
            raise self.refused[user_id]
        for room in self.others.rooms:
            if room.room_id == options["room_id"]:
                self.store.has(room, members_of(room))
        return "$join", 1


class World:
    """hs1, which was restored from a backup, and the others."""

    def __init__(self, *restores: tuple[int, int]) -> None:
        self.others = Others()
        self.server = Server(self.others)
        self.api = FakeModuleApi(HS1)
        self.api._hs = self.server  # type: ignore[attr-defined]
        self.api.get_room_state = self.server.store.get_room_state  # type: ignore[attr-defined]
        for user_id in (ANN, ZOE):
            self.api.users[user_id] = FakeUser(creation_ts=BACKUP_MS // 1000)
        for backup_ms, restored_ms in restores:  # of a backup that does not have the table
            note_a_restore(self.api.db, backup_ms, restored_ms)
        for table in SYNAPSES_TABLES:
            self.api.db.query(table)
        config = UsirModule.parse_config({"subpackages": []})
        self.module = UsirModule(config, self.api, http=FakeAdminApi(self.api))  # type: ignore[arg-type]
        self.policy = Policy()
        self.module.ctx.policy.install(self.policy, owner="test")
        resolve(self.module.started)

    def with_rooms(self, *rooms: Room) -> World:
        self.others.rooms += rooms
        return self

    def in_there_before(self, *rooms: Room, others: tuple[str, ...] = (BOB,)) -> World:
        """ZOE was in these rooms already when the backup was made, with these others."""
        for room in rooms:
            self.server.store.has(room, [*others, ZOE])
        return self.with_rooms(*rooms)

    def had_invited(self, *rooms: Room, kind: RoomKind = RoomKind.DM) -> World:
        """In these rooms, as this server has them, all but their creator are invited."""
        store, query = self.server.store, self.api.db.query
        for room in rooms:
            creator, *others = members_of(room)
            store.has(room, [creator])
            store.latest[room.room_id] = [room.says(creator, "在这里写的")]
            for user_id in (creator, *others):
                event_id, invited = f"${next(SERIAL)}", user_id != creator
                state = (event_id, room.room_id, user_id, "invite" if invited else "join")
                query(
                    "INSERT INTO current_state_events VALUES (?, ?, 'm.room.member', ?, ?)", state
                )
                query("INSERT INTO events VALUES (?, ?)", (event_id, creator))
            room.latest = room.state["m.room.member", others[0]]
        kinds = {room.room_id: RoomClass(kind) for room in rooms}

        async def classify(room_id: str) -> RoomClass | None:
            return kinds.get(room_id)

        self.module.ctx.rooms.register(f"test {next(SERIAL)}", classify)
        return self.with_rooms(*rooms)

    def sends(self, *pdus: Pdu, server: str = HS2) -> Any:
        transaction = SimpleNamespace(pdus=list(pdus))
        return self.server._handle_pdus_in_txn(server, transaction, 5)

    def hears(self, *pdus: Pdu, server: str = HS2) -> None:
        assert resolve(self.sends(*pdus, server=server)) == {
            "$event": {"error": "of Synapse's own"}
        }

    @property
    def back(self) -> list[tuple[str, str, list[str]]]:
        return [
            (o["requester"].user.to_string(), o["room_id"], o["remote_room_hosts"])
            for o in self.server.joined
        ]


class Policy(FakePolicy):
    def __init__(self) -> None:
        super().__init__()
        self.asked: list[str] = []

    def server_allowed(self, server_name: str) -> bool:
        self.asked.append(server_name)
        return super().server_allowed(server_name)


@pytest.fixture
def world() -> World:
    return World((BACKUP_MS, RESTORED_MS))


# -- a room comes back -----------------------------------------------------------


def test_a_private_chat_is_back_once_the_other_writes(world: World) -> None:
    called = {"displayname": "安", "avatar_url": "mxc://hs1.usir.test/a"}
    room = Room(BOB).joins(BOB).joins(ANN, **called)
    world.with_rooms(room).hears(room.says(BOB))
    assert world.back == [(ANN, room.room_id, [HS2])]
    assert world.server.joined[0]["content"] == called
    # Synapse had it first, as it came.
    [(origin, transaction, request_time)] = world.server.handled
    assert (origin, transaction.pdus, request_time) == (HS2, [room.latest], 5)
    world.hears(room.says(BOB))
    assert world.others.asked == [(HS2, "state")] and len(world.back) == 1


def test_a_server_that_was_never_restored_asks_nobody() -> None:
    room, world = chat(), World()
    world.with_rooms(room).hears(room.says(BOB))
    assert world.others.asked == world.back == []


@pytest.mark.parametrize("earlier", [True, False])
def test_what_came_since_any_of_the_backups_counts(earlier: bool) -> None:
    room = Room(BOB).joins(ANN, ts=5 * MINUTE_MS)
    restores = [(BACKUP_MS, RESTORED_MS), (0, 9 * MINUTE_MS)][: 1 + earlier]
    for order in (restores, restores[::-1]):
        world = World(*order).with_rooms(room)
        world.api.users[ANN].creation_ts = 1
        world.hears(room.says(BOB))
        assert len(world.back) == earlier


def test_a_restore_creates_the_table_as_the_module_does() -> None:
    migration = Path(lost_rooms.__file__).parent / "migrations" / "005_restores.sql"
    [ours, theirs] = [
        re.findall(r"^CREATE TABLE [^;]+;$", script.read_text(encoding="utf-8"), re.MULTILINE)
        for script in (migration, AFTER_RESTORE)
    ]
    assert len(ours) == 1 and ours == theirs


@pytest.mark.parametrize("ts", [BACKUP_MS - lost_rooms.UNDER_WAY_MS, RESTORED_MS - 1])
def test_the_first_and_the_last_moment(world: World, ts: int) -> None:
    """A join may have been under way when the backup was made."""
    world.api.users[ANN].creation_ts = ts // 1000  # in the same second
    room = Room(BOB).joins(ANN, ts=ts)
    world.with_rooms(room).hears(room.says(BOB))
    assert len(world.back) == 1


def test_the_space_of_a_channel_is_back_as_well(world: World) -> None:
    space, channel = community(ANN, ZOE)
    world.with_rooms(space, channel).hears(channel.says(BOB))
    [in_channel, in_space] = world.back
    assert in_channel == (ANN, channel.room_id, [HS2])
    assert in_space[0] in (ANN, ZOE) and in_space[1:] == (space.room_id, [HS2])
    assert [what for _, what in world.others.asked] == ["state", "make_join", "event", "state"]


def test_a_space_that_nobody_was_in_stays_away(world: World) -> None:
    """Any room can name any other one as its space."""
    space, channel = community()
    world.with_rooms(space, channel).hears(channel.says(BOB))
    assert [room_id for _, room_id, _ in world.back] == [channel.room_id]


def test_a_space_that_is_not_to_be_had_comes_with_a_later_message(world: World) -> None:
    space, channel = community(ANN)
    world.with_rooms(space, channel)
    world.others.change = lambda real: {} if world.others.asked[-1][1] == "event" else real
    world.hears(channel.says(BOB))
    assert world.server.store.here == {channel.room_id}
    world.others.change = lambda real: real
    member = space.state.pop(("m.room.member", ANN))  # they left it, and came again
    for came_again in (False, True):
        world.api.clock.advance(4 * MINUTE_MS)
        if came_again:
            space.state["m.room.member", ANN] = member
        world.hears(channel.says(BOB))
        assert (space.room_id in world.server.store.here) is came_again


def test_a_space_that_is_no_room_of_ours_is_not_asked_for(world: World) -> None:
    lost, here = (community(ANN, parent="!space:hs2.usir.test")[1] for _ in range(2))
    world.in_there_before(here).with_rooms(lost).hears(lost.says(BOB), here.says(BOB))
    assert [room_id for _, room_id, _ in world.back] == [lost.room_id]
    assert world.others.asked == [(HS2, "state")]


def test_they_join_through_the_server_that_created_the_room(world: World) -> None:
    theirs, ours = chat(THEIR_SERVICE, CAT, ANN), chat(ANN, BOB)
    world.with_rooms(theirs, ours).hears(theirs.says(CAT), server=HS3)
    world.hears(ours.says(BOB))
    assert world.back == [(ANN, theirs.room_id, [HS2, HS3]), (ANN, ours.room_id, [HS2])]


# -- a space that is still here, as it was ----------------------------------------


def test_what_is_missing_of_a_space_comes_with_the_next_message(world: World) -> None:
    """ANN came into the community since the backup, and ZOE was in there before."""
    space, channel = community(ANN, ZOE)
    world.in_there_before(space, channel).hears(channel.says(BOB))
    # Synapse gets what is missing of the channel by itself. The latest of the space it is
    # given as if it had just come from there, and gets what came before that.
    assert world.others.asked == [(HS2, "make_join"), (HS2, "event")]
    assert world.others.named == [ZOE]
    [_, (origin, transaction, request_time)] = world.server.handled
    assert (origin, transaction.pdus, request_time) == (HS2, [space.latest], START_MS)
    assert world.back == []


def test_that_is_done_once(world: World) -> None:
    space, channel = community()
    other = chat(THEIR_SERVICE)
    other.put(THEIR_SERVICE, "m.space.parent", space.room_id, {"via": [HS2]})
    world.in_there_before(space, channel, other).hears(channel.says(BOB))
    asked = world.others.asked
    assert len(asked) == 2
    # It takes Synapse a while.
    world.hears(channel.says(BOB), other.says(BOB))
    world.api.clock.advance(MINUTE_MS - 1)
    world.hears(channel.says(BOB))
    assert len(asked) == 2
    world.api.clock.advance(1)
    world.server.store.timeline.add(id_of(space.latest))
    world.hears(channel.says(BOB))
    assert asked[2:] == [(HS2, "make_join")]
    # From now on what is new of the space comes by itself, and the state of the rooms is only
    # looked at once more.
    looked = world.server.store.looked
    for _ in range(3):
        world.api.clock.advance(RETRY_MAX_MS)
        world.hears(channel.says(BOB), other.says(BOB), space.says(BOB))
    assert len(asked) == 3 and world.server.store.looked == looked + 3


def test_if_that_did_not_work_it_is_tried_again(world: World) -> None:
    space, channel = community()
    world.in_there_before(space, channel)
    for number, wait_ms in enumerate((MINUTE_MS, 2 * MINUTE_MS, 4 * MINUTE_MS), 1):
        world.hears(channel.says(BOB))
        assert world.others.asked == [(HS2, "make_join"), (HS2, "event")] * number
        world.api.clock.advance(wait_ms)


def test_a_server_that_names_no_event_is_asked_again(world: World) -> None:
    space, channel = community()
    world.others.change = lambda real: {"event": {"prev_events": []}}
    world.in_there_before(space, channel).hears(channel.says(BOB))
    world.others.change = lambda real: real
    world.api.clock.advance(MINUTE_MS)
    world.hears(channel.says(BOB))
    assert [what for _, what in world.others.asked] == ["make_join", "make_join", "event"]


def test_the_latest_of_a_space_is_asked_for_in_the_name_of_somebody_who_may_come_in(
    world: World,
) -> None:
    """Some were removed since the backup, which this server does not know yet."""
    gone = [f"@gone{n}:{HS1}" for n in range(lost_rooms.MOST_NAMED - 1)]
    world.others.removed = dict.fromkeys(gone, 403)
    for _ in range(3):  # who is named first is a matter of luck
        space, channel = community()
        world.others.named.clear()
        world.in_there_before(space, channel, others=(BOB, *gone)).hears(channel.says(BOB))
        *refused, named = world.others.named
        assert named == ZOE and len({*refused}) == len(refused) and {*refused} <= {*gone}
        assert world.server.handled[-1][1].pdus == [space.latest]


@pytest.mark.parametrize(("code", "asked"), [(403, lost_rooms.MOST_NAMED), (404, 1), (500, 1)])
def test_so_many_are_named_at_most(world: World, code: int, asked: int) -> None:
    """And no other one if it is not because of who it is. The next time it may be others."""
    gone = [f"@gone{n}:{HS1}" for n in range(3 * lost_rooms.MOST_NAMED)]
    world.others.removed = dict.fromkeys((*gone, ZOE), code)
    space, channel = community()
    world.in_there_before(space, channel, others=(BOB, *gone)).hears(channel.says(BOB))
    world.hears(channel.says(BOB))  # it is too early
    assert world.others.asked == [(HS2, "make_join")] * asked
    assert len({*world.others.named}) == asked
    for number in range(2, 6):
        world.api.clock.advance(RETRY_MAX_MS)
        world.hears(channel.says(BOB))
        assert len(world.others.asked) == number * asked
    assert len({*world.others.named}) > asked


def test_only_what_is_missing_is_asked_for(world: World) -> None:
    space, channel = community()
    space.latest_as_well = [space.says(user_id) for user_id in (BOB, CAT)]
    world.server.store.timeline.add(id_of(space.says(ZOE)))
    world.in_there_before(space, channel).hears(channel.says(BOB))
    assert world.others.asked == [(HS2, "make_join"), (HS2, "event"), (HS2, "event")]
    [_, (_, transaction, _)] = world.server.handled
    assert transaction.pdus == space.latest_as_well


def test_an_event_that_came_for_a_space_does_not_mean_that_nothing_is_missing(
    world: World,
) -> None:
    """Whether it was one, Synapse has yet to find out."""
    space, channel = community()
    world.in_there_before(space, channel).hears(space.says(CAT), server=HS3)
    assert world.others.asked == []
    world.hears(channel.says(BOB))
    assert world.others.asked == [(HS2, "make_join"), (HS2, "event")]


@pytest.fixture
def first(world: World, monkeypatch: pytest.MonkeyPatch) -> list[tuple[str, str]]:
    """The events that Synapse refused at first, because nobody has what came before them any
    more, and took then, each with the server that gave it."""
    world.server.slow = None
    taken: list[tuple[str, str]] = []

    async def take_first(hs: Any, server: str, event: Any) -> bool:
        assert hs is world.server
        taken.append((server, event.event_id))
        for room in world.others.rooms:
            if id_of(room.latest) == event.event_id:
                world.server.store.takes(room)
        return True

    monkeypatch.setattr(lost_rooms, "take_first", take_first)
    return taken


def test_what_follows_something_that_nobody_has_any_more(
    world: World, first: list[tuple[str, str]]
) -> None:
    space, channel = community()
    space.latest_as_well = [space.says(BOB, "几乎同时")]
    space.says(BOB)
    world.in_there_before(space, channel).hears(channel.says(BOB))
    world.api.advance(REFUSED_MS - 1)
    assert first == []
    world.api.advance(1)
    latest = [(HS2, id_of(pdu)) for pdu in (space.latest, *space.latest_as_well)]
    assert first == latest
    world.server.store.timeline |= {event_id for _, event_id in latest}
    world.api.advance(MINUTE_MS)
    world.hears(channel.says(BOB))
    world.api.advance(REFUSED_MS)
    assert first == latest


def test_what_synapse_took_it_is_not_given_again(
    world: World, first: list[tuple[str, str]]
) -> None:
    space, channel = community()
    world.in_there_before(space, channel).hears(channel.says(BOB))
    world.server.store.timeline.add(id_of(space.latest))
    world.api.advance(REFUSED_MS)
    assert first == [] and (HS2, "pdu") not in world.others.asked


def test_each_server_has_what_it_named_taken(world: World, first: list[tuple[str, str]]) -> None:
    space, channel = community(CAT)
    channel.joins(CAT)
    world.in_there_before(space, channel, others=(BOB, CAT)).hears(channel.says(BOB))
    of_bob = space.latest
    of_cat = space.says(CAT)
    world.hears(channel.says(CAT), server=HS3)
    space.latest_as_well = [of_bob]
    world.api.advance(REFUSED_MS)
    assert first == [(HS2, id_of(of_bob)), (HS3, id_of(of_cat))]


@pytest.mark.parametrize("answer", ["nothing", "of another room"])
def test_only_an_event_of_that_room_is_taken(
    world: World, first: list[tuple[str, str]], answer: str, caplog: pytest.LogCaptureFixture
) -> None:
    space, channel = community()
    world.in_there_before(space, channel).hears(channel.says(BOB))
    world.others.change = lambda pdus: [] if answer == "nothing" else [channel.latest]
    world.api.advance(REFUSED_MS)
    assert first == [] and world.others.asked[-1] == (HS2, "pdu")
    assert "Error" not in caplog.text


def test_a_new_channel_of_a_space_that_is_here(world: World) -> None:
    space, channel = community(ZOE)
    world.in_there_before(space).with_rooms(channel).hears(channel.says(BOB))
    assert world.back == [(ANN, channel.room_id, [HS2])]
    assert [what for _, what in world.others.asked] == ["state", "make_join", "event"]
    assert world.server.handled[1][1].pdus == [space.latest]
    world.server.store.timeline.add(id_of(space.latest))
    world.api.clock.advance(MINUTE_MS)
    world.hears(channel.says(BOB))
    del world.others.asked[:]
    other = chat(THEIR_SERVICE)
    other.put(THEIR_SERVICE, "m.space.parent", space.room_id, {"via": [HS2]})
    world.with_rooms(other).hears(other.says(BOB))
    assert len(world.back) == 2 and world.others.asked == [(HS2, "state")]


def test_who_is_in_a_channel_is_told_to_nobody_who_is_not(world: World) -> None:
    space, channel = community()
    world.in_there_before(space, channel).hears(channel.says(CAT), server=HS3)
    assert world.others.asked == []
    world.hears(channel.says(BOB))
    assert world.others.asked == [(HS2, "make_join"), (HS2, "event")]


def test_if_the_last_one_has_just_left(world: World) -> None:
    channels, room = [community()[1] for _ in range(AT_ONCE)], chat()
    world.in_there_before(*channels).with_rooms(room)
    for channel in channels:
        world.server.store.members[channel.room_id].remove(ZOE)
    world.hears(*(channel.says(BOB) for channel in channels), room.says(BOB))
    assert world.others.asked == [(HS2, "state")] and len(world.back) == 1


def test_there_is_nothing_to_ask_about_a_community_of_this_server(world: World) -> None:
    space, channel = community(service=SERVICE)
    private = chat()
    world.in_there_before(space, channel, private)
    world.hears(*(room.says(BOB) for room in (space, channel, private)))
    assert world.others.asked == []


# -- who is not put into a room --------------------------------------------------


def again(pdu: Pdu, host: str = HS1, key: Any = None, **changes: Any) -> Pdu:
    return signed({**pdu, **changes}, host, key)


def forged(pdu: Pdu, world: World) -> Pdu:
    return again(pdu, key=generate_signing_key("a_test"))


def signed_before_the_key_was_replaced(pdu: Pdu, world: World) -> Pdu:
    """As after ``install.sh --restore … --new-secrets``."""
    world.server.signing_key = generate_signing_key("b_test")
    return pdu


def signed_by_another(pdu: Pdu, world: World) -> Pdu:
    return again(pdu, HS2)


def changed(pdu: Pdu, world: World) -> Pdu:
    return {**pdu, "content": {**pdu["content"], "displayname": "somebody else"}}


def of_another_room(pdu: Pdu, world: World) -> Pdu:
    return dict(chat().state["m.room.member", ANN])


def said_to_be_of_this_room(pdu: Pdu, world: World) -> Pdu:
    return {**of_another_room(pdu, world), "room_id": pdu["room_id"]}


def by_somebody_else(pdu: Pdu, world: World) -> Pdu:
    return again(pdu, sender=ZOE)


def of_somebody_elsewhere(pdu: Pdu, world: World) -> Pdu:
    """This server signs their join as well when it lets them in."""
    world.api.users[BOB] = FakeUser()
    return again(pdu, sender=BOB, state_key=BOB)


def no_join(pdu: Pdu, world: World) -> Pdu:
    return again(pdu, content={"membership": "leave"})


def no_membership(pdu: Pdu, world: World) -> Pdu:
    return again(pdu, type="org.usir.test")


def before_the_backup(pdu: Pdu, world: World) -> Pdu:
    world.api.users[ANN].creation_ts = 1
    return again(pdu, origin_server_ts=BACKUP_MS - lost_rooms.UNDER_WAY_MS - 1)


def after_the_restore(pdu: Pdu, world: World) -> Pdu:
    return again(pdu, origin_server_ts=RESTORED_MS)


def of_nobody(pdu: Pdu, world: World) -> Pdu:
    del world.api.users[ANN]
    return pdu


def of_a_closed_account(pdu: Pdu, world: World) -> Pdu:
    world.api.users[ANN].deactivated = True
    return pdu


def of_a_younger_account(pdu: Pdu, world: World) -> Pdu:
    world.api.users[ANN].creation_ts = SINCE_MS // 1000 + 1
    return pdu


def known(pdu: Pdu, world: World) -> Pdu:
    world.server.store.known[ANN, pdu["room_id"]] = pdu
    return pdu


def left_again_since(pdu: Pdu, world: World) -> Pdu:
    known(again(pdu, content={"membership": "leave"}, origin_server_ts=RESTORED_MS + 1), world)
    return pdu


def of_no_event(pdu: Pdu, world: World) -> Pdu:
    return {**pdu, "content": {**pdu["content"], "x": "\ud800"}}


def longer_than_an_event(pdu: Pdu, world: World) -> Pdu:
    return again(pdu, content={**pdu["content"], "x": "x" * lost_rooms.MAX_EVENT})


@pytest.mark.parametrize(
    "trick",
    [
        forged,
        signed_before_the_key_was_replaced,
        signed_by_another,
        changed,
        of_another_room,
        said_to_be_of_this_room,
        by_somebody_else,
        of_somebody_elsewhere,
        no_join,
        no_membership,
        before_the_backup,
        after_the_restore,
        of_nobody,
        of_a_closed_account,
        of_a_younger_account,
        known,
        left_again_since,
        of_no_event,
        longer_than_an_event,
    ],
)
def test_nobody_is_put_into_a_room_that_they_did_not_lose(
    world: World, trick: Callable[[Pdu, World], Pdu]
) -> None:
    room = Room(CAT).joins(CAT, ANN)
    pdu = trick(room.state.pop(("m.room.member", ANN)), world)
    room.state[pdu["type"], pdu["state_key"]] = pdu
    world.with_rooms(room).hears(room.says(CAT), server=HS3)
    assert world.others.asked == [(HS3, "state")] and world.back == []


def test_what_is_wrong_with_one_join_does_not_matter_to_the_others(world: World) -> None:
    for trick in (forged, changed, of_no_event) * 4:  # who is tried first is a matter of luck
        room = chat(CAT, ANN, ZOE)
        pdu = room.state["m.room.member", ANN]
        room.state["m.room.member", ANN] = trick(pdu, world)
        world.with_rooms(room).hears(room.says(CAT), server=HS3)
        assert world.back.pop() == (ZOE, room.room_id, [HS3])


@pytest.mark.parametrize("membership", ["invite", "leave"])
def test_what_is_known_from_before_does_not_count(world: World, membership: str) -> None:
    """They were invited before the backup, or had left before that."""
    room = chat()
    pdu = room.state["m.room.member", ANN]
    known(again(pdu, content={"membership": membership}, origin_server_ts=BACKUP_MS - 1), world)
    world.with_rooms(room).hears(room.says(BOB))
    assert len(world.back) == 1


def test_the_latest_event_counts_and_the_answer_is_from_before_it(world: World) -> None:
    removed, renamed, topic = chat(), chat(), chat()
    world.with_rooms(removed, renamed, topic)
    world.hears(removed.changes(BOB, "m.room.member", ANN, {"membership": "leave"}))
    assert world.back == []
    called = {"displayname": "安"}
    joined = renamed.joins(ANN, **called).state["m.room.member", ANN]
    renamed.joins(ANN).latest = joined
    world.hears(joined)
    assert [o["content"] for o in world.server.joined] == [called]
    world.hears(topic.changes(BOB, "m.room.topic", "", {"topic": "x"}))
    assert len(world.back) == 2


def test_the_communities_of_this_server_are_left_alone(world: World) -> None:
    channel = chat(SERVICE, ANN, BOB)
    world.with_rooms(channel).hears(channel.says(BOB))
    assert world.others.asked == [(HS2, "state")] and world.back == []


def test_the_state_has_to_be_of_that_room(world: World) -> None:
    """Else a server could say who created it, and so where to join."""
    room = chat(THEIR_SERVICE, ANN, CAT)
    room.state["m.room.create", ""] = Room(CAT).create
    world.with_rooms(room).hears(room.says(CAT), server=HS3)
    assert world.others.asked == [(HS3, "state")] and world.back == []


def test_a_blocked_server_is_not_asked(world: World) -> None:
    room = chat()
    world.policy.blocked_servers.add(HS2)
    world.with_rooms(room).hears(room.says(BOB))
    assert world.others.asked == world.back == []


def test_nobody_goes_back_to_a_blocked_server(world: World) -> None:
    room = chat(THEIR_SERVICE, CAT, ANN)
    world.policy.blocked_servers.add(HS2)
    world.with_rooms(room).hears(room.says(CAT), server=HS3)
    assert world.others.asked == [(HS3, "state")] and world.back == []


def test_a_name_that_somebody_made_up_is_not_looked_up(world: World) -> None:
    """The policy gets in touch with a server that it does not know."""
    room = chat(f"@any:{MADE_UP}", CAT)
    room.state["m.room.member", ANN] = forged(chat().state["m.room.member", ANN], world)
    room.state["m.room.member", ANN]["room_id"] = room.room_id
    world.with_rooms(room).hears(room.says(CAT), server=HS3)
    assert world.others.asked == [(HS3, "state")] and world.policy.asked == [HS3]


# -- who accepted a chat since the backup ------------------------------------------


def test_whoever_accepted_a_chat_since_the_backup_gets_what_is_written_here(world: World) -> None:
    """This server still has them as invited, and would not send them anything."""
    room = chat(ANN, BOB)
    world.had_invited(room)
    world.api.advance(ASK_AFTER_MS - 1)
    assert world.others.asked == []
    world.api.advance(1)
    assert world.others.asked == [(HS2, "make_join"), (HS2, "event")]
    assert world.others.named == [ANN]
    # What they sent last, Synapse is given as if it had just come from there.
    [(origin, transaction, request_time)] = world.server.handled
    assert (origin, transaction.pdus) == (HS2, [room.latest])
    assert request_time == world.api.clock.now_ms
    # Synapse sends them everything from now on. What was being written just then is stored soon.
    world.api.advance(TELL_AFTER_MS - 1)
    assert world.server.told == []
    world.api.advance(1)
    assert world.server.told == [room.room_id]
    world.api.advance(ASK_FOR_MS)
    assert len(world.others.asked) == 2 and len(world.server.told) == 1


@pytest.mark.parametrize("latest", [[ANN], [BOB], [BOB, CAT], [ANN, BOB], [ANN, ANN]])
def test_only_what_they_would_not_ask_for_themselves_is_told(
    world: World, latest: list[str]
) -> None:
    """What follows all of the rest they were sent, or have sent it."""
    room = chat(ANN, BOB, CAT)
    world.had_invited(room)
    world.api.advance(ASK_AFTER_MS)
    wrote = [room.says(user_id, f"第 {number} 句") for number, user_id in enumerate(latest)]
    world.server.store.latest[room.room_id] = wrote
    world.api.advance(TELL_AFTER_MS)
    assert len(world.server.told) == (len(latest) > 1 and ANN in latest)


@pytest.mark.parametrize("code", [404, 403])
def test_whoever_did_not_accept_is_not_asked_again(world: World, code: int) -> None:
    """Nobody of that server is in there, or they do not want to have to do with ANN."""
    world.others.removed[ANN] = code
    world.had_invited(chat(ANN, BOB))
    world.api.advance(ASK_AFTER_MS)
    assert world.others.asked == [(HS2, "make_join")]
    for _ in range(10):
        world.api.advance(ASK_AGAIN_MAX_MS)
    assert len(world.others.asked) == 1 and world.server.told == world.server.handled == []


def test_a_server_that_does_not_answer_is_asked_for_a_week(world: World) -> None:
    """About one chat at a time, and not again about what is known."""
    late, other = [chat(ANN, BOB) for _ in range(2)], chat(ANN, CAT)
    world.others.silent.add(HS2)
    world.had_invited(*late, other)
    world.api.advance(ASK_AFTER_MS)
    assert sorted(world.others.asked) == [(HS2, "make_join"), (HS3, "event"), (HS3, "make_join")]
    waits = [ASK_AGAIN_MIN_MS * 2**n for n in range(7)]
    assert waits[-1] < ASK_AGAIN_MAX_MS < 2 * waits[-1]
    for wait_ms in (*waits, ASK_AGAIN_MAX_MS, ASK_AGAIN_MAX_MS):
        world.others.asked.clear()
        world.api.advance(wait_ms - 1)
        assert world.others.asked == []
        world.api.advance(1)
        assert world.others.asked == [(HS2, "make_join")]
    world.others.silent.clear()
    world.api.advance(ASK_AGAIN_MAX_MS)
    world.api.advance(TELL_AFTER_MS)
    assert len(world.server.told) == 3
    assert {room.room_id for room in late} <= {*world.others.asked_about}


def test_a_server_that_has_trouble_is_asked_again(world: World) -> None:
    world.others.removed[ANN] = 500
    world.had_invited(chat(ANN, BOB))
    world.api.advance(ASK_AFTER_MS + TELL_AFTER_MS)
    assert world.server.told == []
    world.others.removed.clear()
    world.api.advance(ASK_AGAIN_MIN_MS)
    world.api.advance(TELL_AFTER_MS)
    assert len(world.server.told) == 1


def test_after_a_week_nobody_is_asked_any_more() -> None:
    for ago_ms, asked in ((ASK_FOR_MS - ASK_AFTER_MS, True), (ASK_FOR_MS, False)):
        world = World((0, 1), (0, START_MS - ago_ms)).had_invited(chat(ANN, BOB))
        world.others.silent.add(HS2)
        world.api.advance(ASK_AFTER_MS)
        assert len(world.others.asked) == asked
        world.api.advance(ASK_AGAIN_MIN_MS)
        assert len(world.others.asked) == asked


def test_a_server_that_was_never_restored_does_not_ask_who_accepted() -> None:
    world = World().had_invited(chat(ANN, BOB))
    assert not any("ask_the_invited" in str(call.desc) for call in world.api.delayed_calls)
    world.api.advance(ASK_AFTER_MS)
    assert world.others.asked == []


@pytest.mark.parametrize("answers", [0, 1, ACCEPTED_S - 1, ACCEPTED_S])
def test_it_takes_synapse_a_while_until_it_shows(world: World, answers: int) -> None:
    """If it takes too long, another one is asked for the time being, and this one again."""
    world.server.slow = answers
    world.had_invited(chat(ANN, BOB), chat(ANN, BOB))
    world.api.advance(ASK_AFTER_MS)
    in_time = answers < ACCEPTED_S
    world.api.advance(TELL_AFTER_MS)
    assert len(world.server.told) == 2 * in_time
    world.server.slow = 0
    world.api.advance(ASK_AGAIN_MIN_MS)
    world.api.advance(TELL_AFTER_MS)
    assert len(world.server.told) == 2


def test_an_acceptance_that_follows_what_nobody_has_any_more(
    world: World, first: list[tuple[str, str]]
) -> None:
    """ANN had written something since the backup, and BOB accepted after that."""
    room = chat(ANN, BOB)
    world.had_invited(room)
    world.api.advance(ASK_AFTER_MS)
    assert first == [] and world.server.handled[0][1].pdus == [room.latest]
    world.api.advance(0)  # so long was waited for it that he is only asked again after this
    assert first == [(HS2, id_of(room.latest))]
    world.api.advance(ASK_AGAIN_MIN_MS)
    world.api.advance(TELL_AFTER_MS)
    assert world.server.told == [room.room_id]
    assert [what for _, what in world.others.asked] == ["make_join", "event", "pdu", "make_join"]


def test_only_chats_that_people_of_this_server_began_are_asked_about(world: World) -> None:
    """Of a community, ``community.recovery`` asks all who are in it. Whoever was invited by
    others is told of it by them."""
    world.had_invited(chat(ANN, BOB), kind=RoomKind.NONE)
    world.had_invited(chat(ANN, ZOE), chat(CAT, BOB), chat(BOB, ANN))
    world.api.advance(ASK_AFTER_MS)
    assert world.others.asked == []


def test_a_blocked_server_is_not_asked_who_accepted(world: World) -> None:
    world.policy.blocked_servers.add(HS2)
    world.had_invited(chat(ANN, BOB), chat(ANN, CAT))
    world.api.advance(ASK_AFTER_MS)
    assert {server for server, _ in world.others.asked} == {HS3}
    world.policy.blocked_servers.clear()
    world.api.advance(ASK_AGAIN_MIN_MS)
    world.api.advance(TELL_AFTER_MS)
    assert len(world.server.told) == 2


def test_so_many_servers_are_asked_at_a_time(world: World) -> None:
    servers = [f"s{n}.usir.test" for n in range(AT_ONCE + 1)]
    KEYS.update({server: generate_signing_key("a_test") for server in servers})
    world.had_invited(*(chat(ANN, f"@bob:{server}") for server in servers))
    world.others.wait = waiting = defer.Deferred()
    world.module.ctx.tasks.cancel(TASK)
    asking = started(world.module._lost_rooms._ask_the_invited())
    assert len(world.others.asked) == AT_ONCE and not asking.called
    waiting.callback(None)
    assert asking.called
    world.api.advance(TELL_AFTER_MS)
    assert len(world.server.told) == AT_ONCE + 1


def test_that_nobody_can_be_told_what_was_written_is_no_harm(
    world: World, caplog: pytest.LogCaptureFixture
) -> None:
    """They ask for it once something else comes."""
    world.server._send_dummy_event_after_room_join = None  # type: ignore
    world.had_invited(chat(ANN, BOB))
    world.api.advance(ASK_AFTER_MS)
    world.api.advance(TELL_AFTER_MS)
    assert "could not send what was written meanwhile: TypeError" in caplog.text
    world.api.advance(ASK_AGAIN_MAX_MS)
    assert len(world.others.asked) == 2


# -- if it does not work ---------------------------------------------------------


@pytest.mark.parametrize("refused", [ANN, ZOE])
def test_if_one_is_not_let_in_another_one_gets_the_room_back(world: World, refused: str) -> None:
    for _ in range(5):
        room = chat(BOB, ANN, ZOE)
        world.server.refused = {refused: SynapseError(403, "suspended")}
        world.with_rooms(room).hears(room.says(BOB))
        assert room.room_id in world.server.store.here


def test_if_no_server_answers_nobody_else_tries(world: World) -> None:
    room = chat(BOB, ANN, ZOE)
    world.server.refused = dict.fromkeys((ANN, ZOE), SynapseError(502, "via no server"))
    world.with_rooms(room).hears(room.says(BOB))
    assert len(world.back) == 1
    world.server.refused = {}
    world.hears(room.says(BOB))
    assert len(world.back) == 1  # it is too early
    world.api.clock.advance(MINUTE_MS)
    world.hears(room.says(BOB))
    assert len(world.back) == 2 and room.room_id in world.server.store.here


def test_asked_in_vain_a_server_is_left_alone_for_longer_and_longer(world: World) -> None:
    room, other = chat(), chat()
    world.with_rooms(room, other).others.silent.add(HS2)
    asked = world.others.asked_about
    waits = [MINUTE_MS * 2**n for n in range(11)] + [RETRY_MAX_MS] * 3
    for number, wait_ms in enumerate(waits, 1):
        world.hears(room.says(BOB))
        assert len(asked) == number
        world.api.clock.advance(wait_ms - 1)
        world.hears(room.says(BOB))
        assert len(asked) == number
        world.api.clock.advance(1)
    world.hears(room.says(BOB))
    # About another room it is asked at once, and so is another server about this one.
    world.others.silent.clear()
    world.hears(room.says(BOB), other.says(BOB))
    assert world.server.store.here == {other.room_id}
    world.hears(room.says(BOB), server=HS3)
    assert world.server.store.here == {other.room_id, room.room_id}


@pytest.mark.parametrize(("code", "warned"), [(403, False), (404, True), (500, True)])
def test_that_somebody_is_not_in_there_any_more_is_no_error(
    world: World, caplog: pytest.LogCaptureFixture, code: int, warned: bool
) -> None:
    """Whoever is not in a room is told nothing of it."""

    def change(answer: Any) -> Any:
        if world.others.asked[-1][1] == "make_join":  # they could come in again
            return answer
        raise HttpResponseException(code, "no", b"{}")

    world.others.change = change
    (space, channel), room = community(), chat()
    world.in_there_before(space, channel).with_rooms(room)
    for number in (1, 2):
        world.hears(channel.says(BOB))
        world.hears(room.says(BOB))
        assert [what for _, what in world.others.asked] == ["make_join", "event", "state"] * number
        warnings = [r for r in caplog.records if r.levelno >= logging.WARNING]
        assert len(warnings) == 2 * number * warned
        world.hears(channel.says(BOB), room.says(BOB))  # it is too early
        world.api.clock.advance(MINUTE_MS)
    assert world.back == []


def test_once_a_room_is_back_it_is_forgotten_that_it_was_not(world: World) -> None:
    room = chat()
    world.with_rooms(room)
    for silent, wait_min in ((True, 1), (True, 2), (False, 0), (True, 1), (False, 0)):
        world.others.silent = {HS2} if silent else set()
        world.server.store.here.clear()
        world.hears(room.says(BOB))
        assert bool(world.server.store.here) is not silent
        world.api.clock.advance(wait_min * MINUTE_MS)


def test_only_so_many_are_kept_in_mind(world: World, monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(lost_rooms, "MOST_IN_VAIN", 2)
    first, second, third, fourth = rooms = [chat(CAT, CAT) for _ in range(4)]
    world.with_rooms(*rooms)

    def asked(*heard: Room) -> list[Room]:
        world.others.asked_about.clear()
        for room in heard:
            world.hears(room.says(CAT))
        return [room for r in world.others.asked_about for room in rooms if room.room_id == r]

    assert asked(first, second) == [first, second]
    world.api.clock.advance(MINUTE_MS)
    assert asked(first, third) == [first, third]  # the second one is forgotten
    assert asked(first, third) == []
    assert asked(fourth, first) == [fourth, first]


SENSELESS = [{}, [], "x", {"pdus": 5}, {"pdus": []}, {"pdus": [5]}, {"pdus": [{}]}]


@pytest.mark.parametrize(
    ("what", "answer"),
    [(what, answer) for what in ("state", "event") for answer in SENSELESS]
    + [("state", {"pdus": [{"type": "m.room.create", "state_key": "", "sender": 5}]})]
    + [
        ("make_join", {"event": {"prev_events": ids}})
        for ids in ([], [5], ["$" + "x" * 99], ["$" + "x" * 43] * (lost_rooms.MOST_LATEST + 1))
    ],
)
def test_an_answer_that_makes_no_sense(world: World, what: str, answer: Any) -> None:
    space, channel = community(ANN)
    world.others.change = lambda real: answer if world.others.asked[-1][1] == what else real
    world.with_rooms(space, channel).hears(channel.says(BOB))
    assert len(world.back) == (what != "state") and world.others.asked[-1] == (HS2, what)


def test_an_event_in_the_space_that_is_too_long(world: World) -> None:
    space, channel = community(ANN)
    space.says(BOB, "x" * lost_rooms.MAX_EVENT)
    world.with_rooms(space, channel).hears(channel.says(BOB))
    assert len(world.back) == 1 and world.others.asked[-1] == (HS2, "event")


def test_an_error_about_a_space_does_not_matter_to_other_rooms(world: World) -> None:
    channels, chats = [community(ANN)[1] for _ in range(AT_ONCE)], [chat(), chat()]
    rooms = channels + chats
    world.with_rooms(*rooms).hears(*(room.says(BOB) for room in rooms))
    assert world.server.store.here == {room.room_id for room in rooms}


def test_what_is_no_room_of_ours_is_not_asked_about(world: World) -> None:
    message = chat().says(BOB)
    for room_id in ("!room:hs2.usir.test", f"{message['room_id']}\n", 5, None, ["x"]):
        world.hears({**message, "room_id": room_id})
    world.hears({"room_id": message["room_id"]}, Room(BOB).create)
    assert world.others.asked == []


def test_an_error_does_not_reach_the_other_server(world: World) -> None:
    room = chat()
    world.policy.server_allowed = lambda _: 1 / 0  # type: ignore[method-assign,assignment]
    world.with_rooms(room).hears(room.says(BOB))
    assert len(world.server.handled) == 1


# -- what it costs ---------------------------------------------------------------


def test_an_answer_has_a_limit(world: World) -> None:
    room = chat()
    world.others.change = lambda answer: {**answer, "x": "x" * lost_rooms.MAX_ANSWER}
    world.with_rooms(room).hears(room.says(BOB))
    assert world.others.asked == [(HS2, "state")] and world.back == []


def test_long_answers_have_a_limit_together(world: World, monkeypatch: pytest.MonkeyPatch) -> None:
    """Whoever they are from. One as short as that of a private chat is always read."""
    monkeypatch.setattr(lost_rooms, "MAX_PER_MINUTE", 3 * SHORT_ANSWER)
    first, second, third, short = rooms = [chat(BOB, ANN, CAT) for _ in range(4)]
    more = {room.room_id: "x" * 2 * SHORT_ANSWER for room in (first, second, third)}
    world.others.change = lambda answer: {**answer, "x": more.get(world.others.asked_about[-1])}
    world.with_rooms(*rooms).hears(first.says(BOB))
    world.hears(second.says(CAT), server=HS3)
    world.hears(short.says(BOB))
    assert [room_id for _, room_id, _ in world.back] == [first.room_id, short.room_id]
    world.api.clock.advance(MINUTE_MS - 1)
    world.hears(third.says(BOB))
    assert len(world.back) == 2
    world.api.clock.advance(1)
    world.hears(second.says(CAT), server=HS3)
    assert world.back[2][1] == second.room_id


def test_what_came_of_an_answer_without_an_end_does_not_stay() -> None:
    reactor, parser = task.Clock(), lost_rooms._Answer(lambda answer: answer, lambda length: None)
    response: Any = SimpleNamespace(
        headers=Headers({"Content-Type": ["application/json"]}),
        length=UNKNOWN_LENGTH,
        deliverBody=lambda body: body.dataReceived(b'{"pdus": [5, '),
    )
    request: Any = SimpleNamespace(txn_id="", destination=HS2, method="GET", uri=b"")
    clock = Clock(reactor, HS1)  # type: ignore[arg-type]
    reading = started(_handle_response(clock, reactor, 20, request, response, 0, parser))  # type: ignore[arg-type]
    assert not parser._buffer.closed
    reactor.advance(20)
    assert parser._buffer.closed
    with pytest.raises(RequestSendFailed):
        resolve(reading)


def test_only_so_many_joins_are_tried_and_others_the_next_time(world: World) -> None:
    room = Room(BOB).joins(*(f"@u{n}:{HS1}" for n in range(MOST_JOINS + 20)))
    tried: list[str] = []

    async def get_userinfo_by_id(user_id: str) -> None:
        tried.append(user_id)

    world.api.get_userinfo_by_id = get_userinfo_by_id  # type: ignore[method-assign]
    world.with_rooms(room).hears(room.says(BOB))
    assert len(set(tried)) == len(tried) == MOST_JOINS
    world.api.clock.advance(MINUTE_MS)
    world.hears(room.says(BOB))
    assert len(set(tried)) > MOST_JOINS


def test_so_many_rooms_are_seen_to_at_a_time(world: World) -> None:
    rooms = [chat() for _ in range(AT_ONCE + 2)]
    world.others.wait = waiting = defer.Deferred()
    done = started(world.with_rooms(*rooms).sends(*(room.says(BOB) for room in rooms)))
    assert len(world.others.asked) == AT_ONCE and not done.called
    waiting.callback(None)
    assert done.called and world.server.store.here == {room.room_id for room in rooms}


def test_two_servers_that_write_in_a_room_at_once(world: World) -> None:
    room = chat(BOB, ANN, CAT)
    message = room.says(BOB)
    world.others.wait = waiting = defer.Deferred()
    first = started(world.with_rooms(room).sends(message))
    second = started(world.sends(message, server=HS3))
    assert not first.called and second.called  # nobody has to wait for an answer of another one
    waiting.callback(None)
    assert first.called
    assert world.others.asked == [(HS2, "state")] and len(world.back) == 1


def test_it_waits_until_the_module_has_started(world: World) -> None:
    room, gate = chat(), Gate()
    object.__setattr__(world.module.ctx, "gate", gate)
    waiting = started(world.with_rooms(room).sends(room.says(BOB)))
    assert world.server.handled and world.others.asked == [] and not waiting.called
    gate.open()
    assert waiting.called and len(world.back) == 1


# -- Synapse ---------------------------------------------------------------------


def synapses(owner: Any, name: str) -> Any:
    """A method, without the cache that it may have."""
    method = inspect.getattr_static(owner, name)
    return getattr(method, "orig", method)


def parameters(function: Any) -> list[str]:
    return list(inspect.signature(function).parameters)


@pytest.mark.parametrize(
    ("ours", "owner"),
    [
        (Server._handle_pdus_in_txn, FederationServer),
        (Others.get_json, MatrixFederationHttpClient),
        (Others.get_pdu, FederationClient),
        (Store.is_host_joined, DataStore),
        (Store.get_local_users_in_room, DataStore),
        (Store.have_events_in_timeline, DataStore),
        (Store.get_local_current_membership_for_user_in_room, DataStore),
        (Store.get_latest_event_ids_in_room, DataStore),
        (Server._send_dummy_event_after_room_join, EventCreationHandler),
    ],
)
def test_synapse_still_has_what_it_uses(ours: Any, owner: Any) -> None:
    """None of it is part of the module API, and only the nightly tests run it for real."""
    method = synapses(owner, ours.__name__)
    assert inspect.iscoroutinefunction(method)
    assert parameters(method) == parameters(ours)


def test_synapse_still_takes_what_it_is_given(world: World) -> None:
    room = chat()
    world.with_rooms(room).hears(room.says(BOB))
    assert {*world.server.joined[0]} <= {*parameters(RoomMemberHandler.update_membership)}
    assert "allow_none" in parameters(synapses(DataStore, "get_event"))
    for name in (name for name in vars(Server) if name.startswith("get_")):
        assert callable(getattr(HomeServer, name))


def test_a_server_has_none_of_the_keys_that_were_replaced() -> None:
    """Only as those of before: others still check with them what it signed then."""
    now, before = generate_signing_key("a_now"), generate_signing_key("a_before")
    config = HomeServerConfig()
    config.parse_config_dict(
        {
            "server_name": HS1,
            "report_stats": False,
            "trusted_key_servers": [],
            "macaroon_secret_key": "not a secret",
            "signing_key": f"{now.alg} {now.version} {encode_signing_key_base64(now)}",
            "old_signing_keys": {
                f"{before.alg}:{before.version}": {
                    "key": encode_verify_key_base64(get_verify_key(before)),
                    "expired_ts": RESTORED_MS,
                }
            },
        },
        "",
        "",
    )
    assert SynapseHomeServer(HS1, config, reactor=task.Clock()).signing_key == now  # type: ignore[arg-type]
