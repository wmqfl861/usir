# SPDX-License-Identifier: AGPL-3.0-only
"""Blocking communities created on other servers (AC12, R10-07)."""

from __future__ import annotations

import logging
from collections.abc import Mapping
from dataclasses import dataclass, field
from typing import Any
from urllib.parse import quote

import pytest
from synapse.api.errors import SynapseError
from synapse.api.room_versions import KNOWN_ROOM_VERSIONS
from synapse.events import make_event_from_dict
from synapse.util.frozenutils import freeze
from twisted.internet import defer

from usir_synapse import UsirModule
from usir_synapse.common import constants
from usir_synapse.common.error_codes import USIR_GOVERNANCE_COMMUNITY_BLOCKED
from usir_synapse.common.rooms import RoomClass, RoomKind
from usir_synapse.common.router import ADMIN_SESSION_COOKIE, AdminSession, Group
from usir_synapse.common.testing import (
    FakeAdminApi,
    FakeModuleApi,
    FakeRequest,
    resolve,
    started,
)
from usir_synapse.governance import Governance
from usir_synapse.governance.blocked_communities import (
    CHANNEL_MARKER,
    PAGE_SIZE,
    SPACE_CHILD,
    SPACE_PARENT,
    BlockedCommunities,
)
from usir_synapse.governance.causes import CAUSE_FIELD
from usir_synapse.governance.guard import NOT_SPAM
from usir_synapse.governance.servers import BlockedServers
from usir_synapse.governance.sweep import TASK as SWEEP_TASK
from usir_synapse.governance.sweep import TICK_MS

HERE, THERE = "hs1.usir.test", "hs2.usir.test"
COOKIE = "session-of-ak"
SERVICE_HERE, SERVICE_THERE = f"@usir:{HERE}", f"@usir:{THERE}"
ALICE, BOB, CAROL = f"@alice:{HERE}", f"@bob:{HERE}", f"@carol:{THERE}"


def rid(c: str) -> str:
    return "!" + c * 43


#: The community of hs2 that gets blocked, and its rooms.
SPACE = rid("s")
CHAT = rid("c")  # listed by the space, with its marker and its parent
FILES = rid("f")  # not listed: only its marker names the space
PARENTED = rid("p")  # only its m.space.parent names the space
REMOVED = rid("r")  # was listed, the entry is now empty
COPY = rid("w")  # WP2's classes of other servers' communities place it in the space
#: Other rooms.
OTHER_SPACE = rid("o")  # another community of hs2
OTHER_ROOM = rid("x")  # a room of hs2 that is not a space
LOCAL_SPACE = rid("l")  # a community of this server
LOCAL_CHANNEL = rid("m")
LOCAL_DM = rid("d")  # a private chat started here
UNKNOWN = rid("u")  # a room this server has none of


#: Why the app says the join was undone.
UNDONE = {
    "v": 1,
    "event_id": "$" + "e" * 43,
    "error": {"errcode": USIR_GOVERNANCE_COMMUNITY_BLOCKED},
}


class Unsigned:
    """Like the ``unsigned`` of Synapse's events (a Rust type): ``get``, but no Mapping."""

    def __init__(self, values: dict[str, Any] | None = None) -> None:
        self._values = dict(values or {})

    def get(self, key: str, default: Any = None) -> Any:
        return self._values.get(key, default)


@dataclass
class Event:
    sender: str
    type: str
    state_key: str | None
    content: Any = field(default_factory=dict)
    room_id: str = ""
    unsigned: Unsigned = field(default_factory=Unsigned)
    event_id: str = "$" + "e" * 43

    def is_state(self) -> bool:
        return self.state_key is not None


class Api(FakeModuleApi):
    """The rooms this server has, as their current state, and the leaves made."""

    def __init__(self) -> None:
        super().__init__(HERE)
        self.state: dict[str, dict[tuple[str, str], Event]] = {}
        self.reads: list[str] = []
        self.unreadable: set[str] = set()
        self.memberships: list[tuple[str, str, str]] = []
        #: The reason each leave event gives.
        self.causes: list[Any] = []

    def put(
        self,
        room_id: str,
        event_type: str,
        state_key: str,
        content: dict[str, Any],
        sender: str = SERVICE_THERE,
    ) -> None:
        # Synapse freezes event content: immutable mappings, lists become tuples.
        event = Event(sender, event_type, state_key, freeze(content), room_id)
        self.state.setdefault(room_id, {})[(event_type, state_key)] = event

    def create(self, room_id: str, sender: str, *, space: bool = False) -> None:
        self.put(room_id, "m.room.create", "", {"type": "m.space"} if space else {}, sender)

    async def get_room_state(self, room_id: str, event_filter: Any = None) -> dict[Any, Any]:
        self.reads.append(room_id)
        if room_id in self.unreadable:
            raise SynapseError(500, "the state is not available")
        state = self.state.get(room_id, {})
        if event_filter is None:
            return dict(state)
        wanted = list(event_filter)
        return {
            key: event
            for key, event in state.items()
            if any(key[0] == t and (k is None or key[1] == k) for t, k in wanted)
        }

    def join(self, room_id: str, user_id: str) -> None:
        self.put(room_id, "m.room.member", user_id, {"membership": "join"}, user_id)

    async def update_room_membership(
        self,
        sender: str,
        target: str,
        room_id: str,
        new_membership: str,
        content: dict[str, Any],
    ) -> None:
        assert sender == target
        self.memberships.append((target, room_id, new_membership))
        self.causes.append(content.get(CAUSE_FIELD))


def marker(space_id: str, key: str = "general", kind: str = "chat") -> dict[str, Any]:
    return {"v": 1, "space_id": space_id, "key": key, "kind": kind}


def build_rooms(api: Api) -> None:
    api.create(SPACE, SERVICE_THERE, space=True)
    api.put(SPACE, "m.room.name", "", {"name": "桌游俱乐部"})
    api.put(SPACE, SPACE_CHILD, CHAT, {"via": [THERE], "order": "0"})
    api.put(SPACE, SPACE_CHILD, REMOVED, {})
    api.create(CHAT, SERVICE_THERE)
    api.put(CHAT, CHANNEL_MARKER, "", marker(SPACE))
    api.put(CHAT, SPACE_PARENT, SPACE, {"via": [THERE], "canonical": True})
    api.create(FILES, SERVICE_THERE)
    api.put(FILES, CHANNEL_MARKER, "", marker(SPACE, "files", "files"))
    api.create(PARENTED, SERVICE_THERE)
    api.put(PARENTED, SPACE_PARENT, SPACE, {"via": [THERE]})
    api.create(REMOVED, SERVICE_THERE)
    api.put(REMOVED, SPACE_PARENT, SPACE, {})
    api.create(COPY, SERVICE_THERE)
    api.create(OTHER_SPACE, SERVICE_THERE, space=True)
    api.put(OTHER_SPACE, "m.room.name", "", {"name": "读书会"})
    api.create(OTHER_ROOM, CAROL)
    api.create(LOCAL_SPACE, SERVICE_HERE, space=True)
    api.create(LOCAL_CHANNEL, SERVICE_HERE)
    api.create(LOCAL_DM, ALICE)


class Sessions:
    async def verify(self, token: str) -> AdminSession | None:
        if token == COOKIE:
            return AdminSession(session_id="s1", actor="ak", expires_ts=2**50)
        return None


class World:
    def __init__(self) -> None:
        self.api = Api()
        build_rooms(self.api)
        self.http = FakeAdminApi(self.api)
        self.module = UsirModule(  # type: ignore[arg-type]
            UsirModule.parse_config({"subpackages": ["governance"]}), self.api, http=self.http
        )
        ctx = self.module.ctx
        ctx.router.install_admin_sessions(Sessions(), owner="test")
        ctx.rooms.register("test", self._classify)
        ctx.rooms.register("test-remote", self._classify_remote, remote=True)
        assert resolve(self.module.started)
        #: Rooms of other servers that cannot be classed at the moment.
        self.unclassed: set[str] = set()

    async def _classify(self, room_id: str) -> RoomClass | None:
        # As WP2 answers: only the rooms of this server's communities.
        if room_id == LOCAL_SPACE:
            return RoomClass(RoomKind.SPACE, space_id=LOCAL_SPACE)
        if room_id == LOCAL_CHANNEL:
            return RoomClass(RoomKind.CHAT, space_id=LOCAL_SPACE, channel_key="general")
        return None

    async def _classify_remote(self, room_id: str) -> RoomClass | None:
        if room_id in self.unclassed:
            raise SynapseError(500, "the database is busy")
        if room_id == COPY:
            return RoomClass(RoomKind.FILES, space_id=SPACE, channel_key="files")
        return None

    @property
    def governance(self) -> Governance:
        part = self.module.part("governance")
        assert isinstance(part, Governance)
        return part

    @property
    def blocked(self) -> BlockedCommunities:
        return self.governance.blocked_communities

    def request(
        self,
        method: str,
        path: str,
        body: Any = None,
        *,
        cookie: str | None = COOKIE,
        query: dict[str, str] | None = None,
    ) -> tuple[int, dict[str, Any]]:
        request = FakeRequest(
            method,
            constants.HTTP_ADMIN_V1 + path,
            json_body=body,
            headers={"Content-Type": "application/json"} if body is not None else None,
            cookies={ADMIN_SESSION_COOKIE: cookie} if cookie is not None else None,
            query=query,
        )
        try:
            return resolve(self.module.ctx.router.dispatch(Group.ADMIN, request))  # type: ignore[arg-type]
        except SynapseError as e:
            return e.code, e.error_dict(None)

    def block(
        self, space_id: str, note: str | None = None, **kwargs: Any
    ) -> tuple[int, dict[str, Any]]:
        body = {"v": 1} if note is None else {"v": 1, "note": note}
        return self.request(
            "PUT", f"/blocked_communities/{quote(space_id, safe='')}", body, **kwargs
        )

    def unblock(self, space_id: str, **kwargs: Any) -> tuple[int, dict[str, Any]]:
        return self.request("DELETE", f"/blocked_communities/{quote(space_id, safe='')}", **kwargs)

    def actions(self) -> list[tuple[str, str, str, str | None]]:
        rows = resolve(self.governance.log.recent())
        return [(a.actor, a.action, a.target, a.note) for a in reversed(rows)]

    def check(self, name: str, *args: Any) -> Any:
        """Synapse's way: the callbacks in turn, the first that does not pass decides."""
        for callback in self.api.module_callbacks[name]:
            answer = resolve(callback(*args))
            if answer != NOT_SPAM:
                return answer
        return NOT_SPAM


@pytest.fixture
def world() -> World:
    return World()


def refused(answer: Any) -> bool:
    return (
        isinstance(answer, tuple)
        and answer[0] == "M_FORBIDDEN"
        and answer[1] == {"errcode": USIR_GOVERNANCE_COMMUNITY_BLOCKED}
    )


# ---- The admin API -----------------------------------------------------------------------


def test_blocking_a_community_of_another_server(world: World) -> None:
    status, body = world.block(SPACE, "spam")
    assert status == 200
    assert body == {
        "v": 1,
        "community": {
            "space_id": SPACE,
            "server_name": THERE,
            "name": "桌游俱乐部",
            "note": "spam",
            "blocked_ts": world.api.clock.now_ms,
        },
    }
    assert world.actions() == [("ak", "community.block", SPACE, "spam")]
    assert world.module.ctx.policy.community_blocked(SPACE)
    assert not world.module.ctx.policy.community_blocked(OTHER_SPACE)
    # The space and the rooms it lists are known from memory at once.
    assert world.blocked.blocks(SPACE) and world.blocked.blocks(CHAT)
    assert not world.blocked.blocks(REMOVED) and not world.blocked.blocks(OTHER_SPACE)


def test_blocking_again_changes_only_the_note(world: World) -> None:
    world.block(SPACE, "spam")
    first = world.api.clock.now_ms
    world.api.advance(60_000)
    world.api.put(SPACE, "m.room.name", "", {"name": "改了名字"})
    status, body = world.block(SPACE, "spam and scams")
    assert status == 200
    assert body["community"] == {
        "space_id": SPACE,
        "server_name": THERE,
        "name": "桌游俱乐部",
        "note": "spam and scams",
        "blocked_ts": first,
    }
    assert [a[1] for a in world.actions()] == ["community.block", "community.note"]


def test_a_community_this_server_does_not_have_can_be_blocked_ahead(world: World) -> None:
    status, body = world.block(UNKNOWN)
    assert status == 200
    assert body["community"] == {"space_id": UNKNOWN, "blocked_ts": world.api.clock.now_ms}
    assert world.blocked.blocks(UNKNOWN)


def test_long_names_are_cut_to_the_contract(world: World) -> None:
    world.api.put(OTHER_SPACE, "m.room.name", "", {"name": "名" * 100})
    _, body = world.block(OTHER_SPACE)
    assert body["community"]["name"] == "名" * 64


def test_a_name_the_database_cannot_keep_does_not_stop_the_block(world: World) -> None:
    world.api.put(OTHER_SPACE, "m.room.name", "", {"name": "读书\x00会"})
    status, body = world.block(OTHER_SPACE)
    assert (status, body["community"]["name"]) == (200, "读书\ufffd会")


@pytest.mark.parametrize("room_id", [LOCAL_SPACE, LOCAL_CHANNEL, LOCAL_DM])
def test_this_servers_rooms_cannot_be_blocked(world: World, room_id: str) -> None:
    status, body = world.block(room_id)
    assert (status, body["errcode"]) == (409, "USIR_GOVERNANCE_IS_LOCAL")
    assert world.actions() == [] and not world.blocked.has_entries()


def test_a_room_that_is_not_a_space_is_refused(world: World) -> None:
    status, body = world.block(OTHER_ROOM)
    assert (status, body["errcode"]) == (400, "M_INVALID_PARAM")
    assert OTHER_ROOM not in body["error"]
    assert not world.blocked.has_entries()


@pytest.mark.parametrize(
    ("space_id", "body"),
    [
        ("not-a-room", {"v": 1}),
        ("!" + "a" * 300, {"v": 1}),
        (SPACE, {"v": 2}),
        (SPACE, {"v": 1, "note": "n" * 1001}),
        (SPACE, {"v": 1, "note": 7}),
    ],
)
def test_bad_requests_are_refused(world: World, space_id: str, body: dict[str, Any]) -> None:
    status, answer = world.request("PUT", f"/blocked_communities/{quote(space_id, safe='')}", body)
    assert status == 400 and answer["errcode"] in ("M_INVALID_PARAM", "M_MISSING_PARAM")
    assert space_id not in answer["error"]
    assert not world.blocked.has_entries()


def test_the_admin_session_is_needed(world: World) -> None:
    for status, body in (
        world.block(SPACE, cookie=None),
        world.unblock(SPACE, cookie=None),
        world.request("GET", "/blocked_communities", cookie=None),
        world.block(SPACE, cookie="forged"),
    ):
        assert status == 401
        assert body["errcode"] in ("USIR_ADMIN_SESSION_REQUIRED", "USIR_ADMIN_SESSION_INVALID")
    assert not world.blocked.has_entries()


def test_lifting_a_block(world: World) -> None:
    world.block(SPACE)
    assert world.unblock(SPACE) == (200, {"v": 1})
    assert not world.module.ctx.policy.community_blocked(SPACE)
    assert not world.blocked.blocks(SPACE) and not world.blocked.blocks(CHAT)
    assert [a[1] for a in world.actions()] == ["community.block", "community.unblock"]
    status, body = world.unblock(SPACE)
    assert (status, body["errcode"]) == (404, "M_NOT_FOUND")


def test_the_list_is_newest_first_in_pages(world: World) -> None:
    total = 2 * PAGE_SIZE + 1
    for n in range(total):
        # Two entries in every millisecond, so that the order within one also counts.
        when = world.api.clock.now_ms + n // 2
        resolve(world.blocked.put("!" + f"{n:04d}".ljust(43, "b"), None, None, None, when))
    seen: list[dict[str, Any]] = []
    query: dict[str, str] = {}
    pages = 0
    while True:
        status, body = world.request("GET", "/blocked_communities", query=query)
        assert status == 200
        pages += 1
        seen.extend(body["items"])
        if "next_cursor" not in body:
            break
        query = {"cursor": body["next_cursor"]}
    assert pages == 3
    keys = [(item["blocked_ts"], item["space_id"]) for item in seen]
    assert keys == sorted(keys, reverse=True) and len(set(keys)) == total


@pytest.mark.parametrize("cursor", ["%%%", "x" * 401, "MTIz", "YWJjfCFy"])
def test_a_bad_cursor_is_refused(world: World, cursor: str) -> None:
    status, body = world.request("GET", "/blocked_communities", query={"cursor": cursor})
    assert (status, body["errcode"]) == (400, "M_INVALID_PARAM")


# ---- Joins and invites -------------------------------------------------------------------


@pytest.mark.parametrize("room_id", [SPACE, CHAT, FILES, PARENTED, COPY])
def test_joins_into_a_blocked_community_are_refused(world: World, room_id: str) -> None:
    world.block(SPACE)
    assert refused(world.check("user_may_join_room", ALICE, room_id, False))
    assert refused(world.check("user_may_join_room", ALICE, room_id, True))


@pytest.mark.parametrize("room_id", [REMOVED, OTHER_SPACE, OTHER_ROOM, LOCAL_SPACE, UNKNOWN])
def test_other_joins_pass(world: World, room_id: str) -> None:
    world.block(SPACE)
    assert world.check("user_may_join_room", ALICE, room_id, False) == NOT_SPAM


def test_invites_into_a_blocked_community_are_refused(world: World) -> None:
    world.block(SPACE)
    assert refused(world.check("user_may_invite", ALICE, BOB, CHAT))
    assert refused(world.check("user_may_invite", ALICE, CAROL, SPACE))
    assert world.check("user_may_invite", ALICE, CAROL, OTHER_SPACE) == NOT_SPAM

    def invite(room_id: str, stripped: Any = None) -> Event:
        unsigned = Unsigned({} if stripped is None else {"invite_room_state": stripped})
        return Event(CAROL, "m.room.member", ALICE, {"membership": "invite"}, room_id, unsigned)

    assert refused(world.check("federated_user_may_invite", invite(SPACE)))
    assert refused(world.check("federated_user_may_invite", invite(FILES)))
    # A room this server has none of: the stripped state the invite carries.
    new = rid("n")
    channel = {"type": CHANNEL_MARKER, "state_key": "", "content": marker(SPACE)}
    parent = {"type": SPACE_PARENT, "state_key": SPACE, "content": {"via": [THERE]}}
    assert refused(world.check("federated_user_may_invite", invite(new, [channel])))
    assert refused(world.check("federated_user_may_invite", invite(new, [parent])))
    assert world.check("federated_user_may_invite", invite(new)) == NOT_SPAM
    other = {"type": CHANNEL_MARKER, "state_key": "", "content": marker(OTHER_SPACE)}
    assert world.check("federated_user_may_invite", invite(new, [other])) == NOT_SPAM


@pytest.mark.parametrize(
    "stripped",
    [
        "not a list",
        [7, None, "x"],
        [{"type": CHANNEL_MARKER, "state_key": "", "content": {"space_id": [SPACE]}}],
        [{"type": CHANNEL_MARKER, "state_key": "", "content": [SPACE]}],
        [{"type": CHANNEL_MARKER, "state_key": "x", "content": marker(SPACE)}],
        [{"type": SPACE_PARENT, "state_key": {"room": SPACE}, "content": {"via": [THERE]}}],
        [{"type": SPACE_PARENT, "state_key": SPACE, "content": {"via": []}}],
        [{"type": SPACE_PARENT, "state_key": SPACE, "content": {"via": "hs2"}}],
    ],
)
def test_odd_stripped_state_neither_breaks_nor_blocks(world: World, stripped: Any) -> None:
    world.block(SPACE)
    event = Event(
        CAROL,
        "m.room.member",
        ALICE,
        {"membership": "invite"},
        rid("n"),
        Unsigned({"invite_room_state": stripped}),
    )
    assert world.check("federated_user_may_invite", event) == NOT_SPAM


def real_invite(room_id: str, stripped: list[dict[str, Any]] | None) -> Any:
    """An invite as Synapse hands it to the callback: its own event type, whose
    ``unsigned`` is no Mapping."""
    unsigned = {} if stripped is None else {"invite_room_state": stripped}
    return make_event_from_dict(
        {
            "type": "m.room.member",
            "state_key": ALICE,
            "sender": CAROL,
            "room_id": room_id,
            "content": {"membership": "invite"},
            "origin_server_ts": 1,
            "auth_events": [],
            "prev_events": [],
            "depth": 1,
            "hashes": {"sha256": "aGFzaA"},
            "signatures": {},
            "unsigned": unsigned,
        },
        KNOWN_ROOM_VERSIONS["12"],
    )


def test_the_stripped_state_of_synapses_own_events_is_read(world: World) -> None:
    world.block(SPACE)
    new = rid("n")
    channel = {"type": CHANNEL_MARKER, "state_key": "", "content": marker(SPACE)}
    event = real_invite(new, [channel])
    assert not isinstance(event.unsigned, Mapping)

    assert refused(world.check("federated_user_may_invite", event))
    assert world.check("federated_user_may_invite", real_invite(new, None)) == NOT_SPAM
    other = {"type": CHANNEL_MARKER, "state_key": "", "content": marker(OTHER_SPACE)}
    assert world.check("federated_user_may_invite", real_invite(new, [other])) == NOT_SPAM


def test_nothing_is_read_without_blocked_communities(world: World) -> None:
    guard = world.governance.community_guard
    world.api.reads.clear()
    assert resolve(guard.user_may_join_room(ALICE, CHAT, False)) == NOT_SPAM
    assert resolve(guard.user_may_invite(ALICE, BOB, CHAT)) == NOT_SPAM
    join = Event(ALICE, "m.room.member", ALICE, {"membership": "join"}, CHAT)
    resolve(guard.on_new_event(join, {}))
    world.api.advance(0)
    assert world.api.reads == [] and world.api.memberships == []


def test_a_room_that_cannot_be_read_counts_as_not_blocked(
    world: World, caplog: pytest.LogCaptureFixture
) -> None:
    world.block(SPACE)
    world.api.unreadable.add(OTHER_ROOM)
    with caplog.at_level(logging.WARNING):
        answer = resolve(
            world.governance.community_guard.user_may_join_room(ALICE, OTHER_ROOM, False)
        )
    assert answer == NOT_SPAM
    assert "could not read a room" in caplog.text and OTHER_ROOM not in caplog.text


def test_a_join_that_could_not_be_checked_is_undone(world: World) -> None:
    world.block(SPACE)
    new = rid("n")
    assert world.check("user_may_join_room", ALICE, new, False) == NOT_SPAM
    # The join brings the room's state; Synapse tells the module about the join.
    world.api.create(new, SERVICE_THERE)
    world.api.put(new, CHANNEL_MARKER, "", marker(SPACE, "games"))
    world.api.join(new, ALICE)
    guard = world.governance.community_guard
    for event in (
        Event(ALICE, "m.room.member", ALICE, {"membership": "join"}, new),
        Event(CAROL, "m.room.member", CAROL, {"membership": "join"}, new),
        Event(ALICE, "m.room.member", ALICE, {"membership": "join"}, OTHER_SPACE),
        Event(BOB, "m.room.member", BOB, {"membership": "leave"}, new),
        Event(BOB, "m.room.message", None, {"body": "hi"}, new),
    ):
        resolve(guard.on_new_event(event, {}))
    assert world.api.memberships == []  # nothing inline: Synapse waits for on_new_event
    world.api.advance(0)
    assert world.api.memberships == [(ALICE, new, "leave")]
    assert world.api.causes == [UNDONE]


# ---- The sweep after a block -------------------------------------------------------------


def listing(*rooms: tuple[str, str, int]) -> dict[str, Any]:
    return {
        "offset": 0,
        "total_rooms": len(rooms),
        "rooms": [{"room_id": r, "creator": c, "joined_local_members": n} for r, c, n in rooms],
    }


def test_blocking_has_this_servers_members_leave(
    world: World, caplog: pytest.LogCaptureFixture
) -> None:
    world.http.respond(
        "GET",
        r"/v1/rooms\?from=0&limit=100",
        200,
        listing(
            (SPACE, SERVICE_THERE, 2),
            (CHAT, SERVICE_THERE, 1),
            (FILES, SERVICE_THERE, 0),
            (OTHER_SPACE, SERVICE_THERE, 1),
            (LOCAL_SPACE, SERVICE_HERE, 1),
        ),
    )
    members = {
        SPACE: [ALICE, BOB, CAROL],
        CHAT: [ALICE, CAROL],
        FILES: [CAROL],
        OTHER_SPACE: [ALICE, CAROL],
        LOCAL_SPACE: [SERVICE_HERE, ALICE, CAROL],
    }
    for room_id, ids in members.items():
        world.http.respond("GET", f"/v1/rooms/{quote(room_id)}/members", 200, {"members": ids})
        for user_id in ids:
            world.api.join(room_id, user_id)
    assert world.block(SPACE)[0] == 200
    assert world.api.memberships == []  # in the background, not in the request
    with caplog.at_level(logging.INFO):
        world.api.advance(0)
    assert sorted(world.api.memberships) == sorted(
        [(ALICE, SPACE, "leave"), (BOB, SPACE, "leave"), (ALICE, CHAT, "leave")]
    )
    assert world.api.causes == [UNDONE] * 3
    asked = {c.path for c in world.http.calls if c.path.endswith("/members")}
    assert f"/v1/rooms/{quote(FILES)}/members" not in asked  # no members of this server
    logged = "\n".join(r.getMessage() for r in caplog.records)
    assert "block sweep: left 3 rooms" in logged
    for text in (SPACE, CHAT, ALICE, BOB, THERE):
        assert text not in logged


def test_the_daily_sweep_covers_blocked_communities(world: World) -> None:
    resolve(world.blocked.put(SPACE, THERE, None, None, world.api.clock.now_ms))
    world.http.respond(
        "GET", r"/v1/rooms\?from=0&limit=100", 200, listing((CHAT, SERVICE_THERE, 1))
    )
    world.http.respond("GET", f"/v1/rooms/{quote(CHAT)}/members", 200, {"members": [ALICE]})
    world.api.run_looping_call(f"usir_{SWEEP_TASK}")
    assert world.api.memberships == [(ALICE, CHAT, "leave")]


def test_a_room_that_could_not_be_read_is_swept_ten_minutes_later(world: World) -> None:
    rooms = listing((COPY, SERVICE_THERE, 1))
    world.http.respond("GET", r"/v1/rooms\?from=0&limit=100", 200, rooms)
    world.http.respond("GET", f"/v1/rooms/{quote(COPY)}/members", 200, {"members": [ALICE]})
    world.unclassed.add(COPY)
    assert world.block(SPACE)[0] == 200
    world.api.advance(0)
    assert world.api.memberships == []
    world.unclassed.clear()
    for ms, left in ((TICK_MS - 1, []), (1, [(ALICE, COPY, "leave")])):
        world.api.advance(ms)
        world.api.run_looping_call(f"usir_{SWEEP_TASK}")
        assert world.api.memberships == left


# ---- What other sub-packages ask: ctx.policy ----------------------------------------------


def test_governance_installs_the_policy(world: World) -> None:
    policy = world.module.ctx.policy
    assert policy.server_allowed(HERE) and policy.server_allowed(THERE)
    resolve(world.governance.blocked.put("spam.example", None, world.api.clock.now_ms))
    assert not policy.server_allowed("spam.example")
    assert not policy.server_allowed("spam.example:8448")
    assert policy.server_allowed(THERE)
    assert not policy.community_blocked(SPACE)
    world.block(SPACE)
    assert policy.community_blocked(SPACE)
    assert not policy.community_blocked(CHAT)  # the question is about spaces


def test_the_list_is_read_again_every_minute(world: World) -> None:
    # Another process (later: a worker) changed the table.
    other = BlockedCommunities(world.api, world.api, world.module.ctx.rooms)
    resolve(other.put(SPACE, THERE, None, None, world.api.clock.now_ms))
    assert not world.blocked.blocks(SPACE)
    world.api.run_looping_call("usir_governance_blocked_communities")
    assert world.blocked.blocks(SPACE) and world.blocked.blocks(CHAT)


# ---- Loads that began before a change -----------------------------------------------------


class SlowDb:
    """Answers the next read of a whole list late: read at once, delivered on release."""

    def __init__(self, api: FakeModuleApi, desc: str) -> None:
        self._api = api
        self._desc = desc
        self.hold = False
        self.held: list[defer.Deferred[None]] = []

    async def run_db_interaction(self, desc: str, func: Any, *args: Any) -> Any:
        result = self._api.db.run(desc, func, *args)
        if self.hold and desc == self._desc:
            self.hold = False
            wait: defer.Deferred[None] = defer.Deferred()
            self.held.append(wait)
            await wait
        return result


def test_a_load_that_began_before_a_change_does_not_undo_it(world: World) -> None:
    db = SlowDb(world.api, "usir_governance_blocked_community_ids")
    store = BlockedCommunities(db, world.api, world.module.ctx.rooms)  # type: ignore[arg-type]
    db.hold = True
    stale = started(store.load())  # reads the empty list, its answer comes late
    assert not stale.called
    resolve(store.put(SPACE, THERE, None, None, world.api.clock.now_ms))
    assert store.blocks(SPACE) and store.blocks(CHAT)
    db.held.pop().callback(None)
    assert stale.called
    assert store.blocks(SPACE) and store.blocks(CHAT)


def test_the_same_holds_for_the_server_block_list(world: World) -> None:
    db = SlowDb(world.api, "usir_governance_blocked_list")
    store = BlockedServers(db)  # type: ignore[arg-type]
    db.hold = True
    stale = started(store.load())
    resolve(store.put("spam.example", None, world.api.clock.now_ms))
    assert store.blocks("spam.example")
    db.held.pop().callback(None)
    assert stale.called and store.blocks("spam.example")
