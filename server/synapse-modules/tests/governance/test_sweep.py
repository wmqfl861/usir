# SPDX-License-Identifier: AGPL-3.0-only
"""After a block, this server's users leave what they share with the blocked server (AC8)."""

from __future__ import annotations

import logging
from typing import Any
from urllib.parse import quote

import pytest
from synapse.api.errors import SynapseError

from usir_synapse import UsirModule
from usir_synapse.common import constants
from usir_synapse.common.router import ADMIN_SESSION_COOKIE, AdminSession, Group
from usir_synapse.common.service import RoomPage, RoomSummary
from usir_synapse.common.testing import FakeAdminApi, FakeModuleApi, FakeRequest, resolve
from usir_synapse.governance import Governance
from usir_synapse.governance.servers import BlockedServers
from usir_synapse.governance.sweep import PAGE_SIZE, TASK, Sweep

HERE = "hs1.usir.test"
SERVICE = f"@usir-service:{HERE}"
ALICE, BOB = f"@alice:{HERE}", f"@bob:{HERE}"
SPAMMER, OTHER = "@spammer:spam.example", "@carol:hs2.usir.test"


def room_id(n: int) -> str:
    return "!" + f"{n:04d}".ljust(43, "r")


class Rooms:
    """The admin API's room list and members, and the leaves the sweep makes."""

    def __init__(self) -> None:
        self.rooms: dict[str, tuple[str, set[str]]] = {}
        self.pages: list[int] = []
        self.asked: list[str] = []
        self.left: list[tuple[str, str]] = []
        self.failing: set[str] = set()

    def add(self, room: str, creator: str, *members: str) -> str:
        self.rooms[room] = (creator, set(members))
        return room

    def members(self, room: str) -> set[str]:
        return self.rooms[room][1]

    async def list_rooms(self, start: int = 0, limit: int = 100) -> RoomPage:
        self.pages.append(start)
        ids = sorted(self.rooms)
        rooms = tuple(
            RoomSummary(r, self.rooms[r][0], sum(m.endswith(":" + HERE) for m in self.members(r)))
            for r in ids[start : start + limit]
        )
        return RoomPage(rooms, start + limit if start + limit < len(ids) else None)

    async def room_members(self, room: str) -> list[str]:
        self.asked.append(room)
        return sorted(self.members(room))

    async def leave(self, user_id: str, room: str) -> None:
        if room in self.failing:
            raise SynapseError(502, f"cannot reach the servers of {room}")
        self.members(room).discard(user_id)
        self.left.append((user_id, room))


class Communities:
    """Blocked communities as the sweep sees them: which rooms belong to one."""

    def __init__(self, rooms: set[str] | None = None) -> None:
        self.rooms = rooms or set()
        self.asked: list[str] = []

    def has_entries(self) -> bool:
        return bool(self.rooms)

    async def blocks_now(self, room_id: str) -> bool:
        self.asked.append(room_id)
        return room_id in self.rooms


def sweep(
    entries: list[str], communities: Communities | None = None
) -> tuple[Sweep, Rooms, BlockedServers]:
    rooms, blocked = Rooms(), BlockedServers(None)
    blocked.replace(entries)
    s = Sweep(
        rooms,
        rooms.leave,
        lambda user_id: user_id.endswith(":" + HERE),
        lambda server: server != HERE and blocked.blocks(server),
        blocked.has_entries,
        SERVICE,
        communities=communities,
    )
    return s, rooms, blocked


def test_local_members_leave_rooms_created_on_a_blocked_server() -> None:
    s, rooms, _ = sweep(["spam.example"])
    space = rooms.add(room_id(1), "@usir-service:spam.example", ALICE, BOB, SPAMMER)
    dm = rooms.add(room_id(2), SPAMMER, ALICE, SPAMMER)
    result = resolve(s.run())
    assert rooms.members(space) == {SPAMMER}
    assert rooms.members(dm) == {SPAMMER}
    assert result is not None and (result.rooms, result.left, result.failed) == (2, 3, 0)


def test_private_chats_started_here_with_a_blocked_user_are_left() -> None:
    s, rooms, _ = sweep(["spam.example"])
    with_spammer = rooms.add(room_id(1), ALICE, ALICE, SPAMMER)
    with_friend = rooms.add(room_id(2), ALICE, ALICE, OTHER)
    resolve(s.run())
    assert rooms.members(with_spammer) == {SPAMMER}
    assert rooms.members(with_friend) == {ALICE, OTHER}


def test_communities_created_here_keep_their_members() -> None:
    s, rooms, _ = sweep(["spam.example"])
    ours = rooms.add(room_id(1), SERVICE, SERVICE, ALICE, SPAMMER)
    resolve(s.run())
    assert rooms.members(ours) == {SERVICE, ALICE, SPAMMER}
    assert rooms.asked == []


def test_rooms_of_other_servers_are_left_alone() -> None:
    s, rooms, _ = sweep(["spam.example"])
    elsewhere = rooms.add(room_id(1), "@usir-service:hs2.usir.test", ALICE, OTHER, SPAMMER)
    resolve(s.run())
    assert rooms.members(elsewhere) == {ALICE, OTHER, SPAMMER}
    assert rooms.asked == []


def test_rooms_without_local_members_or_creator_are_not_asked_about() -> None:
    s, rooms, _ = sweep(["spam.example"])
    rooms.add(room_id(1), SPAMMER, SPAMMER)
    rooms.add(room_id(2), "", ALICE)  # only invited: Synapse does not know the creator
    result = resolve(s.run())
    assert rooms.asked == [] and rooms.left == []
    assert result is not None and result.rooms == 2


def test_wildcard_entries_cover_the_servers_below_the_domain() -> None:
    s, rooms, _ = sweep(["*.bad.example"])
    below = rooms.add(room_id(1), "@x:a.bad.example", ALICE)
    domain = rooms.add(room_id(2), "@x:bad.example", ALICE)
    resolve(s.run())
    assert rooms.members(below) == set()
    assert rooms.members(domain) == {ALICE}


def test_every_page_is_swept() -> None:
    s, rooms, _ = sweep(["spam.example"])
    total = 2 * PAGE_SIZE + 5
    for n in range(total):
        rooms.add(room_id(n), SPAMMER, ALICE)
    result = resolve(s.run())
    assert rooms.pages == [0, PAGE_SIZE, 2 * PAGE_SIZE]
    assert result is not None and (result.rooms, result.left) == (total, total)


def test_a_room_that_cannot_be_left_does_not_stop_the_rest(
    caplog: pytest.LogCaptureFixture,
) -> None:
    s, rooms, _ = sweep(["spam.example"])
    stuck = rooms.add(room_id(1), SPAMMER, ALICE)
    other = rooms.add(room_id(2), SPAMMER, BOB)
    rooms.failing.add(stuck)
    with caplog.at_level(logging.INFO):
        result = resolve(s.run())
    assert result is not None and (result.left, result.failed) == (1, 1)
    assert rooms.members(other) == set()
    for text in (stuck, other, ALICE, BOB, "spam.example"):
        assert text not in caplog.text


def test_running_again_finds_nothing_left_to_do() -> None:
    s, rooms, _ = sweep(["spam.example"])
    rooms.add(room_id(1), SPAMMER, ALICE)
    resolve(s.run())
    again = resolve(s.run())
    assert again is not None and again.left == 0


def test_a_request_during_a_sweep_makes_it_go_round_again() -> None:
    s, rooms, blocked = sweep(["spam.example"])
    rooms.add(room_id(1), "@x:hs3.usir.test", ALICE)
    calls = 0
    list_rooms = rooms.list_rooms

    async def listing(start: int = 0, limit: int = 100) -> RoomPage:
        nonlocal calls
        calls += 1
        if calls == 1:
            blocked.replace(["spam.example", "hs3.usir.test"])
            assert resolve(s.run()) is None  # already running
        return await list_rooms(start, limit)

    rooms.list_rooms = listing  # type: ignore[method-assign]
    result = resolve(s.run())
    assert calls == 2
    assert result is not None and result.left == 1


def test_nothing_is_asked_without_entries() -> None:
    communities = Communities()
    s, rooms, _ = sweep([], communities)
    rooms.add(room_id(1), SPAMMER, ALICE)
    resolve(s.run())
    assert rooms.pages == [] and communities.asked == []


def test_local_members_leave_the_rooms_of_blocked_communities() -> None:
    space, channel = room_id(1), room_id(2)
    communities = Communities({space, channel})
    s, rooms, _ = sweep([], communities)
    rooms.add(space, "@usir-service:hs2.usir.test", ALICE, BOB, OTHER)
    rooms.add(channel, "@usir-service:hs2.usir.test", ALICE, OTHER)
    other = rooms.add(room_id(3), "@usir-service:hs2.usir.test", ALICE, OTHER)
    ours = rooms.add(room_id(4), SERVICE, SERVICE, ALICE)
    elsewhere = rooms.add(room_id(5), "@usir-service:hs2.usir.test", OTHER)
    result = resolve(s.run())
    assert rooms.members(space) == {OTHER} and rooms.members(channel) == {OTHER}
    assert rooms.members(other) == {ALICE, OTHER} and rooms.members(ours) == {SERVICE, ALICE}
    # Only rooms with members of this server are asked about, and no creator is needed.
    assert elsewhere not in communities.asked
    assert result is not None and (result.left, result.failed) == (3, 0)


def test_both_lists_are_swept_together() -> None:
    community_room = room_id(1)
    s, rooms, _ = sweep(["spam.example"], Communities({community_room}))
    rooms.add(community_room, "", ALICE)  # Synapse does not know the creator
    of_spammer = rooms.add(room_id(2), SPAMMER, BOB)
    result = resolve(s.run())
    assert rooms.members(community_room) == set() and rooms.members(of_spammer) == set()
    assert result is not None and result.left == 2


# -- through the module: the admin API starts the sweep ----------------------------------


class Api(FakeModuleApi):
    def __init__(self) -> None:
        super().__init__()
        self.memberships: list[tuple[str, str, str, str]] = []

    async def update_room_membership(
        self, sender: str, target: str, room_id: str, new_membership: str
    ) -> None:
        self.memberships.append((sender, target, room_id, new_membership))


class Sessions:
    async def verify(self, token: str) -> AdminSession | None:
        return AdminSession("s1", "ak", 2**50) if token == "cookie" else None


def module() -> tuple[UsirModule, Api, FakeAdminApi]:
    api = Api()
    http = FakeAdminApi(api)
    m = UsirModule(  # type: ignore[arg-type]
        UsirModule.parse_config({"subpackages": ["governance"]}), api, http=http
    )
    m.ctx.router.install_admin_sessions(Sessions(), owner="test")
    assert resolve(m.started)
    return m, api, http


def admin_put(m: UsirModule, entry: str) -> int:
    request = FakeRequest(
        "PUT",
        constants.HTTP_ADMIN_V1 + "/blocked_servers/" + quote(entry, safe=""),
        json_body={"v": 1},
        cookies={ADMIN_SESSION_COOKIE: "cookie"},
    )
    status, _ = resolve(m.ctx.router.dispatch(Group.ADMIN, request))  # type: ignore[arg-type]
    return int(status)


def test_blocking_through_the_admin_api_starts_the_sweep() -> None:
    m, api, http = module()
    space, dm = room_id(1), room_id(2)
    listing: dict[str, Any] = {
        "offset": 0,
        "total_rooms": 2,
        "rooms": [
            {"room_id": space, "creator": "@usir-service:spam.example", "joined_local_members": 1},
            {"room_id": dm, "creator": ALICE, "joined_local_members": 1},
        ],
    }
    http.respond("GET", r"/v1/rooms\?from=0&limit=100", 200, listing)
    http.respond("GET", f"/v1/rooms/{quote(space)}/members", 200, {"members": [ALICE, SPAMMER]})
    http.respond("GET", f"/v1/rooms/{quote(dm)}/members", 200, {"members": [ALICE, SPAMMER]})
    assert admin_put(m, "spam.example") == 200
    assert api.memberships == []  # in the background, not in the request
    api.advance(0)
    assert sorted(api.memberships) == sorted(
        [(ALICE, ALICE, space, "leave"), (ALICE, ALICE, dm, "leave")]
    )


def test_changing_only_the_note_does_not_sweep_again() -> None:
    m, api, http = module()
    assert admin_put(m, "spam.example") == 200
    api.advance(0)
    listed = [c for c in http.calls if c.path.startswith("/v1/rooms")]
    assert admin_put(m, "spam.example") == 200
    api.advance(0)
    assert [c for c in http.calls if c.path.startswith("/v1/rooms")] == listed


def test_the_sweep_also_runs_every_day() -> None:
    m, api, http = module()
    governance = m.part("governance")
    assert isinstance(governance, Governance)
    assert any(c.desc == f"usir_{TASK}" for c in api.looping_calls)
    resolve(governance.blocked.put("spam.example", None, api.clock.now_ms))
    api.run_looping_call(f"usir_{TASK}")
    assert any(c.path.startswith("/v1/rooms?from=0") for c in http.calls)
