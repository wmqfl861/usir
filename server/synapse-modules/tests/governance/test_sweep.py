# SPDX-License-Identifier: AGPL-3.0-only
"""After a block, this server's users leave what they share with the blocked server (AC8);
its users are removed from this server's communities (``test_removals``)."""

from __future__ import annotations

import contextlib
import logging
from collections.abc import Iterable
from types import SimpleNamespace
from typing import Any
from urllib.parse import quote

import pytest
from synapse.api.errors import SynapseError

from usir_synapse import UsirModule
from usir_synapse.common import constants
from usir_synapse.common.error_codes import (
    USIR_GOVERNANCE_COMMUNITY_BLOCKED,
    USIR_GOVERNANCE_SERVER_BLOCKED,
)
from usir_synapse.common.rooms import RoomClass, RoomKind
from usir_synapse.common.router import ADMIN_SESSION_COOKIE, AdminSession, Group
from usir_synapse.common.service import RoomPage, RoomSummary
from usir_synapse.common.testing import (
    FakeAdminApi,
    FakeClock,
    FakeModuleApi,
    FakeRequest,
    resolve,
)
from usir_synapse.governance import Governance
from usir_synapse.governance.causes import CAUSE_FIELD
from usir_synapse.governance.removals import RemovalResult
from usir_synapse.governance.servers import BlockedServers
from usir_synapse.governance.sweep import (
    EVERY_MS,
    PAGE_SIZE,
    TASK,
    TICK_MS,
    Sweep,
    SweepResult,
)

HERE = "hs1.usir.test"
SERVICE = f"@usir-service:{HERE}"
ALICE, BOB = f"@alice:{HERE}", f"@bob:{HERE}"
SPAMMER, OTHER = "@spammer:spam.example", "@carol:hs2.usir.test"
#: The reason in the leave event that undoes the join ``$joined``.
BLOCKED = {
    "v": 1,
    "event_id": "$joined",
    "error": {"errcode": USIR_GOVERNANCE_SERVER_BLOCKED},
}


def room_id(n: int) -> str:
    return "!" + f"{n:04d}".ljust(43, "r")


class Rooms:
    """The admin API's room list and members, and the leaves the sweep makes."""

    def __init__(self) -> None:
        self.rooms: dict[str, tuple[str, set[str]]] = {}
        self.pages: list[int] = []
        self.asked: list[str] = []
        self.left: list[tuple[str, str]] = []
        #: The reason given for leaving each room.
        self.reasons: dict[str, str] = {}
        self.failing: set[str] = set()
        self.deleted: set[str] = set()
        #: What Synapse's list says of who created a room, where that is something else.
        self.listed: dict[str, str] = {}
        self.no_list = False

    def add(self, room: str, creator: str, *members: str, from_invite: bool = False) -> str:
        self.rooms[room] = (creator, set(members))
        if from_invite:  # this server first knew the room from an invite
            self.listed[room] = ""
        return room

    def members(self, room: str) -> set[str]:
        return self.rooms[room][1]

    async def list_rooms(self, start: int = 0, limit: int = 100) -> RoomPage:
        self.pages.append(start)
        if self.no_list:
            raise SynapseError(502, "no answer")
        ids = sorted(self.rooms)
        rooms = tuple(
            RoomSummary(
                r,
                self.listed.get(r, self.rooms[r][0]),
                sum(m.endswith(":" + HERE) for m in self.members(r)),
            )
            for r in ids[start : start + limit]
        )
        return RoomPage(rooms, start + limit if start + limit < len(ids) else None)

    async def creator_of(self, room: str) -> str | None:
        return self.rooms[room][0] or None

    async def room_members(self, room: str) -> list[str]:
        self.asked.append(room)
        if room in self.deleted:
            raise SynapseError(404, f"no room {room}")
        return sorted(self.members(room))

    async def leave(self, user_id: str, room: str, errcode: str) -> None:
        if room in self.failing:
            raise SynapseError(502, f"cannot reach the servers of {room}")
        self.members(room).discard(user_id)
        self.left.append((user_id, room))
        self.reasons[room] = errcode


class Communities:
    """Blocked communities as the sweep sees them: which rooms belong to one."""

    def __init__(self, rooms: set[str] | None = None) -> None:
        self.rooms = rooms or set()
        self.asked: list[str] = []
        self.unreadable: set[str] = set()

    def has_entries(self) -> bool:
        return bool(self.rooms)

    async def check(self, room_id: str) -> bool:
        self.asked.append(room_id)
        if room_id in self.unreadable:
            raise SynapseError(500, f"cannot read {room_id}")
        return room_id in self.rooms


class Removals:
    """The removals as the sweep sees them: what it hands over."""

    def __init__(self, result: RemovalResult | None = None) -> None:
        self.result = result or RemovalResult()
        self.rooms: list[str] = []
        self.failing: set[str] = set()

    async def run(self, room_id: str) -> RemovalResult:
        self.rooms.append(room_id)
        if room_id in self.failing:
            raise SynapseError(500, f"cannot read {room_id}")
        return self.result


def sweep(
    entries: list[str],
    communities: Communities | None = None,
    removals: Removals | None = None,
    clock: FakeClock | None = None,
) -> tuple[Sweep, Rooms, BlockedServers]:
    rooms, blocked, clock = Rooms(), BlockedServers(None), clock or FakeClock()
    blocked.replace(entries)
    s = Sweep(
        rooms,
        rooms.creator_of,
        rooms.leave,
        lambda user_id: user_id.endswith(":" + HERE),
        lambda server: server != HERE and blocked.blocks(server),
        blocked.has_entries,
        SERVICE,
        lambda: clock.now_ms,
        communities=communities,
        removals=removals,  # type: ignore[arg-type]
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


def test_rooms_first_known_from_an_invite_are_left_too() -> None:
    """A chat somebody there started and alice accepted; a community she was invited to."""
    s, rooms, _ = sweep(["spam.example"])
    chat = rooms.add(room_id(1), SPAMMER, ALICE, SPAMMER, from_invite=True)
    space = rooms.add(
        room_id(2), "@usir-service:spam.example", ALICE, SPAMMER, OTHER, from_invite=True
    )
    with_friend = rooms.add(room_id(3), OTHER, ALICE, OTHER, from_invite=True)
    elsewhere = rooms.add(
        room_id(4), "@usir-service:hs2.usir.test", ALICE, SPAMMER, from_invite=True
    )
    result = resolve(s.run())
    assert rooms.members(chat) == {SPAMMER} and rooms.members(space) == {SPAMMER, OTHER}
    assert rooms.members(with_friend) == {ALICE, OTHER}
    assert rooms.members(elsewhere) == {ALICE, SPAMMER}
    assert result is not None and (result.left, result.failed) == (2, 0)


def test_synapses_list_does_not_say_who_created_a_room() -> None:
    """A server can answer the join of any room with a create event of its own. The join
    fails, but Synapse goes on listing what the event said (pull request 569, review)."""
    removals = Removals()
    s, rooms, _ = sweep(["spam.example"], removals=removals)
    community = rooms.add(room_id(1), "@usir-service:hs2.usir.test", ALICE, OTHER)
    rooms.listed[community] = SPAMMER
    as_ours = rooms.add(room_id(2), "@usir-service:spam.example", ALICE, SPAMMER)
    rooms.listed[as_ours] = SERVICE
    as_anothers = rooms.add(room_id(3), SPAMMER, BOB, SPAMMER)
    rooms.listed[as_anothers] = "@usir-service:hs2.usir.test"
    ours = rooms.add(room_id(4), SERVICE, SERVICE, ALICE, SPAMMER)
    rooms.listed[ours] = SPAMMER
    resolve(s.run())
    assert rooms.members(community) == {ALICE, OTHER}
    assert rooms.members(as_ours) == rooms.members(as_anothers) == {SPAMMER}
    assert rooms.members(ours) == {SERVICE, ALICE, SPAMMER}
    assert removals.rooms == [ours]


def test_private_chats_started_here_with_a_blocked_user_are_left() -> None:
    s, rooms, _ = sweep(["spam.example"])
    with_spammer = rooms.add(room_id(1), ALICE, ALICE, SPAMMER)
    with_friend = rooms.add(room_id(2), ALICE, ALICE, OTHER)
    resolve(s.run())
    assert rooms.members(with_spammer) == {SPAMMER}
    assert rooms.members(with_friend) == {ALICE, OTHER}


def test_nobody_leaves_a_community_created_here() -> None:
    """The blocked server's users are removed instead."""
    removals = Removals()
    s, rooms, _ = sweep(["spam.example"], removals=removals)
    ours = rooms.add(room_id(1), SERVICE, SERVICE, ALICE, SPAMMER)
    channel = rooms.add(room_id(3), SERVICE, SERVICE, ALICE, SPAMMER)
    rooms.add(room_id(2), "@usir-service:hs2.usir.test", ALICE, OTHER, SPAMMER)
    resolve(s.run())
    assert rooms.left == [] and rooms.asked == []
    assert removals.rooms == [ours, channel]


def test_nobody_is_removed_when_only_a_community_is_blocked() -> None:
    removals, communities = Removals(), Communities({room_id(9)})
    s, rooms, _ = sweep([], communities, removals)
    ours = rooms.add(room_id(1), SERVICE, SERVICE, ALICE, SPAMMER)
    resolve(s.run())
    assert removals.rooms == []
    # A community of this server cannot be blocked, so its rooms are not asked about.
    assert ours not in communities.asked


def test_removals_are_counted_and_logged(caplog: pytest.LogCaptureFixture) -> None:
    removals = Removals(RemovalResult(removed=3, failed=1))
    s, rooms, _ = sweep(["spam.example"], removals=removals)
    unreadable = rooms.add(room_id(1), SERVICE, SERVICE)
    removals.failing.add(unreadable)
    for n in (2, 3):
        rooms.add(room_id(n), SERVICE, SERVICE, ALICE, SPAMMER)
    rooms.add(room_id(4), SPAMMER, BOB)
    with caplog.at_level(logging.INFO):
        result = resolve(s.run())
    assert result == SweepResult(rooms=4, left=1, removed=6, failed=3)
    assert "left 1 rooms, removed 6 members of communities here, 3 failures" in caplog.text
    for text in (unreadable, SPAMMER, BOB, "spam.example"):
        assert text not in caplog.text


def test_a_room_deleted_meanwhile_does_not_stop_the_rest() -> None:
    s, rooms, _ = sweep(["spam.example"])
    rooms.deleted.add(rooms.add(room_id(1), SPAMMER, ALICE))
    other = rooms.add(room_id(2), SPAMMER, BOB)
    result = resolve(s.run())
    assert result is not None and (result.left, result.failed) == (1, 1)
    assert rooms.members(other) == set()


def test_rooms_of_other_servers_are_left_alone() -> None:
    s, rooms, _ = sweep(["spam.example"])
    elsewhere = rooms.add(room_id(1), "@usir-service:hs2.usir.test", ALICE, OTHER, SPAMMER)
    resolve(s.run())
    assert rooms.members(elsewhere) == {ALICE, OTHER, SPAMMER}
    assert rooms.asked == []


def test_rooms_without_local_members_or_creator_are_not_asked_about() -> None:
    s, rooms, _ = sweep(["spam.example"])
    rooms.add(room_id(1), SPAMMER, SPAMMER)
    rooms.add(room_id(2), "", ALICE)  # nobody knows the creator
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


@pytest.mark.parametrize("what", ["a server", "a server in private chats", "a community"])
def test_unblocking_in_the_middle_stops_the_leaves(what: str) -> None:
    """Nobody is brought back, so an operator who takes a mistake back keeps the others."""
    communities = Communities({room_id(1)}) if what == "a community" else None
    s, rooms, blocked = sweep([] if communities else ["spam.example"], communities)
    started_by = ALICE if what == "a server in private chats" else SPAMMER
    for n in (1, 2):
        rooms.add(room_id(n), started_by, ALICE, BOB, SPAMMER)
    leave = rooms.leave

    async def then_unblocked(user_id: str, room: str, errcode: str) -> None:
        await leave(user_id, room, errcode)
        blocked.replace([])
        if communities is not None:
            communities.rooms.clear()

    s._leave = then_unblocked
    assert resolve(s.run()) == SweepResult(rooms=2, left=1)
    assert rooms.left == [(ALICE, room_id(1))]
    assert rooms.members(room_id(1)) == {BOB, SPAMMER}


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


class Ticks:
    """What the looping call does: every ``TICK_MS`` it asks whether a sweep is due."""

    def __init__(self, s: Sweep, rooms: Rooms, clock: FakeClock) -> None:
        self._sweep, self._rooms, self._clock = s, rooms, clock
        self._count = 0

    def until(self, last: int) -> list[int]:
        """The ticks up to ``last`` that began a sweep, counted from the start."""
        found = []
        while self._count < last:
            self._count += 1
            self._clock.advance(TICK_MS)
            before = len(self._rooms.pages)
            with contextlib.suppress(SynapseError):  # the looping call logs it
                resolve(self._sweep.run_if_due())
            if len(self._rooms.pages) > before:
                found.append(self._count)
        return found


DAY = EVERY_MS // TICK_MS


def test_a_sweep_runs_soon_after_a_start_and_then_once_a_day() -> None:
    """The server may have stopped in the middle of one, and nobody has written that down."""
    clock = FakeClock()
    s, rooms, _ = sweep(["spam.example"], clock=clock)
    rooms.add(room_id(1), SPAMMER, ALICE)
    ticks = Ticks(s, rooms, clock)
    assert ticks.until(1) == [1]
    assert rooms.left == [(ALICE, room_id(1))]
    assert ticks.until(3 * DAY) == [1 + DAY, 1 + 2 * DAY]


def test_the_day_is_counted_from_the_last_sweep() -> None:
    clock = FakeClock()
    s, rooms, _ = sweep(["spam.example"], clock=clock)
    ticks = Ticks(s, rooms, clock)
    assert ticks.until(5) == [1]
    resolve(s.run())  # an operator blocked another one
    assert ticks.until(2 * DAY) == [5 + DAY]


@pytest.mark.parametrize("what", ["the list", "a member", "a room", "a community"])
def test_what_failed_is_tried_again_before_the_day_is_over(what: str) -> None:
    """Ten minutes later, then twice as long each time, in case it never works."""
    clock = FakeClock()
    removals, communities = Removals(), Communities({room_id(3)})
    s, rooms, _ = sweep(["spam.example"], communities, removals, clock)
    rooms.add(room_id(1), SERVICE, ALICE)
    rooms.add(room_id(2), SPAMMER, ALICE)
    rooms.add(room_id(3), OTHER, ALICE)
    if what == "the list":
        rooms.no_list = True
    elif what == "a member":
        rooms.failing = {room_id(2)}
    elif what == "a room":
        removals.failing = {room_id(1)}
    else:
        communities.unreadable = {room_id(3)}
    ticks = Ticks(s, rooms, clock)
    tried = [1, 2, 4, 8, 16, 32, 64, 128, 256, 256 + DAY, 256 + 2 * DAY]
    assert ticks.until(2 * 256 + DAY) == tried
    rooms.no_list = False
    rooms.failing = removals.failing = communities.unreadable = set()
    good = tried[-1] + DAY
    assert ticks.until(good + DAY) == [good, good + DAY]
    assert sorted(rooms.left) == [(ALICE, room_id(2)), (ALICE, room_id(3))]
    rooms.no_list = True
    bad = good + 2 * DAY
    assert ticks.until(bad + 3) == [bad, bad + 1, bad + 3]


def test_a_new_entry_does_not_wait_as_long_as_one_that_keeps_failing() -> None:
    clock = FakeClock()
    s, rooms, blocked = sweep(["spam.example"], clock=clock)
    rooms.failing.add(rooms.add(room_id(1), SPAMMER, ALICE))
    rooms.add(room_id(2), OTHER, ALICE)
    ticks = Ticks(s, rooms, clock)
    assert ticks.until(140) == [1, 2, 4, 8, 16, 32, 64, 128]
    # It comes in while a sweep is going on, and then the list cannot be read.
    leave = rooms.leave

    async def while_another_is_blocked(user_id: str, room: str, errcode: str) -> None:
        if not blocked.blocks("hs2.usir.test"):
            blocked.replace(["spam.example", "hs2.usir.test"])
            assert resolve(s.run()) is None
            rooms.no_list = True
        await leave(user_id, room, errcode)

    s._leave = while_another_is_blocked
    assert ticks.until(256) == [256]
    rooms.no_list = False
    assert ticks.until(260) == [257, 259]
    assert rooms.left == [(ALICE, room_id(2))]


def test_a_later_round_that_went_well_counts() -> None:
    clock = FakeClock()
    s, rooms, _ = sweep(["spam.example"], clock=clock)
    stuck = rooms.add(room_id(1), SPAMMER, ALICE)
    rooms.failing.add(stuck)
    leave = rooms.leave

    async def once_more(user_id: str, room: str, errcode: str) -> None:
        if room in rooms.failing:
            assert resolve(s.run()) is None
        try:
            await leave(user_id, room, errcode)
        finally:
            rooms.failing.clear()

    s._leave = once_more
    assert resolve(s.run()) == SweepResult(rooms=2, left=1, failed=1)
    assert Ticks(s, rooms, clock).until(DAY) == [DAY]


def test_a_tick_during_a_sweep_does_nothing() -> None:
    s, rooms, _ = sweep(["spam.example"])
    rooms.add(room_id(1), SPAMMER, ALICE)
    leave = rooms.leave

    async def while_it_ticks(user_id: str, room: str, errcode: str) -> None:
        resolve(s.run_if_due())
        await leave(user_id, room, errcode)

    s._leave = while_it_ticks
    resolve(s.run())
    assert rooms.pages == [0]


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
    chat = rooms.add(room_id(3), ALICE, ALICE, SPAMMER)
    result = resolve(s.run())
    assert rooms.members(community_room) == set() and rooms.members(of_spammer) == set()
    assert result is not None and result.left == 3
    assert rooms.reasons == {
        community_room: USIR_GOVERNANCE_COMMUNITY_BLOCKED,
        of_spammer: USIR_GOVERNANCE_SERVER_BLOCKED,
        chat: USIR_GOVERNANCE_SERVER_BLOCKED,
    }


# -- through the module: the admin API starts the sweep ----------------------------------


class Api(FakeModuleApi):
    def __init__(self) -> None:
        super().__init__()
        self.memberships: list[tuple[str, str, str, str]] = []
        self.causes: dict[tuple[str, str], Any] = {}
        self.members: dict[str, set[str]] = {}
        self.creators: dict[str, str] = {}

    async def update_room_membership(
        self,
        sender: str,
        target: str,
        room_id: str,
        new_membership: str,
        content: dict[str, Any] | None = None,
    ) -> SimpleNamespace:
        self.memberships.append((sender, target, room_id, new_membership))
        self.causes[(target, room_id)] = (content or {}).get(CAUSE_FIELD)
        self.members.get(room_id, set()).discard(target)
        return SimpleNamespace(event_id="$removed")

    async def get_room_state(
        self, room_id: str, event_filter: Iterable[tuple[str, str | None]]
    ) -> dict[tuple[str, str], SimpleNamespace]:
        wanted = list(event_filter)
        if wanted == [("m.room.create", "")]:
            return {wanted[0]: SimpleNamespace(sender=self.creators[room_id])}
        if wanted == [("m.space.child", None)]:
            children = [room for room in self.members if room != room_id]
            return {("m.space.child", room): SimpleNamespace() for room in children}
        users = {user for _, user in wanted}
        return {
            ("m.room.member", user): SimpleNamespace(
                event_id="$joined", content={"membership": "join"}
            )
            for user in self.members.get(room_id, ())
            if None in users or user in users
        }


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
    space, dm, theirs, community = room_id(1), room_id(2), room_id(3), room_id(4)
    listed = {space: "@usir-service:spam.example", dm: ALICE, theirs: "", community: SPAMMER}
    # Alice accepted an invite to the third. The last is a community of hs2, whatever the
    # blocked server made Synapse write down about it.
    api.creators = {**listed, theirs: SPAMMER, community: "@usir-service:hs2.usir.test"}
    listing: dict[str, Any] = {
        "offset": 0,
        "total_rooms": 4,
        "rooms": [
            {"room_id": room, "creator": creator, "joined_local_members": 1}
            for room, creator in listed.items()
        ],
    }
    http.respond("GET", r"/v1/rooms\?from=0&limit=100", 200, listing)
    for room in listed:
        api.members[room] = {ALICE, SPAMMER}
        http.respond("GET", f"/v1/rooms/{quote(room)}/members", 200, {"members": [ALICE, SPAMMER]})
    assert admin_put(m, "spam.example") == 200
    assert api.memberships == []  # in the background, not in the request
    api.advance(0)
    left = (space, dm, theirs)
    assert sorted(api.memberships) == [(ALICE, ALICE, room, "leave") for room in left]
    assert api.causes == {(ALICE, room): BLOCKED for room in left}


def test_blocking_through_the_admin_api_removes_its_users_from_communities_here() -> None:
    m, api, http = module()
    space, channel = room_id(1), room_id(2)
    classes = {
        space: RoomClass(RoomKind.SPACE, space),
        channel: RoomClass(RoomKind.CHAT, space, "general"),
    }

    async def classify(room: str) -> RoomClass | None:
        return classes.get(room)

    m.ctx.rooms.register("test", classify)
    service = m.ctx.service.user_id
    for room in (space, channel):
        api.creators[room] = service
        api.members[room] = {service, ALICE, SPAMMER, OTHER}
    listing = {
        "offset": 0,
        "total_rooms": 2,
        "rooms": [
            {"room_id": room, "creator": service, "joined_local_members": 2}
            for room in (channel, space)
        ],
    }
    http.respond("GET", r"/v1/rooms\?from=0&limit=100", 200, listing)
    assert admin_put(m, "spam.example") == 200
    assert api.memberships == []  # in the background, not in the request
    api.advance(0)
    assert api.memberships == [
        (service, SPAMMER, space, "kick"),
        (service, SPAMMER, channel, "kick"),
    ]
    assert api.causes == {
        (SPAMMER, space): BLOCKED,
        (SPAMMER, channel): {"v": 1, "event_id": "$removed"},
    }


def test_changing_only_the_note_does_not_sweep_again() -> None:
    m, api, http = module()
    assert admin_put(m, "spam.example") == 200
    api.advance(0)
    listed = [c for c in http.calls if c.path.startswith("/v1/rooms")]
    assert admin_put(m, "spam.example") == 200
    api.advance(0)
    assert [c for c in http.calls if c.path.startswith("/v1/rooms")] == listed


def test_the_module_looks_whether_a_sweep_is_due() -> None:
    m, api, http = module()
    governance = m.part("governance")
    assert isinstance(governance, Governance)
    assert [c.msec for c in api.looping_calls if c.desc == f"usir_{TASK}"] == [TICK_MS]
    resolve(governance.blocked.put("spam.example", None, api.clock.now_ms))
    http.respond(
        "GET", r"/v1/rooms\?from=0&limit=100", 200, {"offset": 0, "total_rooms": 0, "rooms": []}
    )
    for _ in range(2):  # the second time none is due
        api.run_looping_call(f"usir_{TASK}")
        assert sum(c.path.startswith("/v1/rooms?from=0") for c in http.calls) == 1
