# SPDX-License-Identifier: AGPL-3.0-only
"""Letting people into channels comes last and gives way (``Reconciler._let_in``): nothing
else in a community waits for a server that is slow to sign an invitation, or for a new
channel to fill."""

from __future__ import annotations

import itertools
from collections.abc import Callable
from typing import Any

import pytest
from synapse.module_api.errors import SynapseError
from test_reconciler import OWNER, channels, member_join, write
from twisted.internet import defer
from wp2_fakes import SERVICE, Server, start_server

from usir_synapse.common.testing import resolve, started
from usir_synapse.community import events as ev
from usir_synapse.community import plan
from usir_synapse.community.reconciler import (
    REPORTED_MS,
    RETRY_MIN_MS,
    ROOM_CONCURRENCY,
    Reconciler,
    Scope,
)

CAROL, DAVE = "@carol:hs2.usir.test", "@dave:hs2.usir.test"
#: What Synapse says of an invitation that the other server did not answer.
NO_ANSWER = SynapseError(502, "Can't connect to server hs2.usir.test")


class Signatures:
    """Invitations of other servers' users, each waiting until the test has it signed."""

    def __init__(self, server: Server) -> None:
        #: What waits, by user and room.
        self.waiting: dict[tuple[str, str], defer.Deferred[None]] = {}
        server.api.signature = self.sign

    async def sign(self, user_id: str, room_id: str) -> None:
        self.waiting[(user_id, room_id)] = signed = defer.Deferred[None]()
        await signed

    def answer(self, error: Exception | None = None, *, only: str | None = None) -> None:
        for key in [key for key in self.waiting if only in (None, key[0])]:
            signed = self.waiting.pop(key)
            signed.callback(None) if error is None else signed.errback(error)


def run(server: Server, space_id: str) -> defer.Deferred[None]:
    """The reconciler at work on a community; it may have to wait for a signature."""
    return started(server.community.reconciler.run(space_id))


def memberships(server: Server, rooms: dict[str, str], user_id: str) -> list[str | None]:
    return [server.api.room(room_id).membership(user_id) for room_id in rooms.values()]


def changes(server: Server, room_id: str) -> list[tuple[str, str]]:
    """The reconciler's membership changes in a room, in order."""
    calls = server.api.membership_calls
    return [(target, change) for _, target, room, change in calls if room == room_id]


def at_join(server: Server, number: int, do: Callable[[], None]) -> list[str]:
    """Have ``do`` happen just before the ``number``-th join of a channel that the
    reconciler makes from here on. The answer lists who joined, as they do."""
    joined: list[str] = []

    def happens(_sender: str, target: str, _room_id: str, change: str) -> bool:
        if change == "join":
            joined.append(target)
            if len(joined) == number:
                do()
        return False  # it does not fail

    server.api.membership_failures.append((happens, RuntimeError()))
    return joined


def add_channel(server: Server, space_id: str) -> None:
    current = server.api.room(space_id).content(ev.CHANNELS)["channels"]
    added = {"key": "games", "name": "游戏", "kind": "chat", "order": 3}
    write(server, OWNER, space_id, ev.CHANNELS, {"v": 1, "channels": [*current, added]})


def with_members(server: Server, count: int) -> tuple[str, list[str]]:
    space_id = server.create_community("owner")
    members = [member_join(server, space_id, f"m{i:02}") for i in range(count)]
    server.settle()
    return space_id, members


def test_a_removal_waits_for_no_invitation_but_the_one_under_way() -> None:
    server = start_server()
    space_id, [bob] = with_members(server, 1)
    rooms = channels(server, space_id)
    signatures = Signatures(server)
    server.api.remote(CAROL, CAROL, space_id, "join")
    at_work = run(server, space_id)
    assert len(signatures.waiting) == 1
    resolve(server.api.update_room_membership(OWNER, bob, space_id, "ban"))
    before = len(server.api.membership_calls)
    signatures.answer(NO_ANSWER)
    assert at_work.called
    assert memberships(server, rooms, bob) == ["ban"] * 3
    # Her server did not answer: the other two invitations are not even tried for now.
    assert [change for *_, change in server.api.membership_calls[before:]] == ["ban"] * 3
    signatures.answer()
    server.api.signature = None
    server.settle()
    assert memberships(server, rooms, CAROL) == ["invite"] * 3


def test_a_server_gets_one_invitation_at_a_time_until_it_answers() -> None:
    server = start_server()
    space_id = server.create_community("owner")
    rooms = channels(server, space_id)
    signatures = Signatures(server)
    for user in (CAROL, DAVE):
        server.api.remote(user, user, space_id, "join")
    at_work = run(server, space_id)
    assert len(signatures.waiting) == 1
    signatures.answer()
    assert len(signatures.waiting) == len(rooms)  # one in each room, as Synapse has it
    signatures.answer(NO_ANSWER)
    assert at_work.called
    assert signatures.waiting == {}
    server.api.advance(RETRY_MIN_MS)
    at_work = run(server, space_id)
    assert len(signatures.waiting) == 1  # it is asked again, once
    while signatures.waiting:
        signatures.answer()
    assert at_work.called
    invited = [memberships(server, rooms, user) for user in (CAROL, DAVE)]
    assert invited == [["invite"] * 3] * 2


def test_a_server_that_does_not_answer_is_left_alone_longer_each_time() -> None:
    server = start_server()
    space_id = server.create_community("owner")
    rooms = channels(server, space_id)
    asked: list[int] = []

    async def silent(_user_id: str, _room_id: str) -> None:
        asked.append(server.api.clock.now_ms)
        raise NO_ANSWER

    server.api.signature = silent
    for user in (CAROL, DAVE):
        server.api.remote(user, user, space_id, "join")
    server.settle()
    gaps = [later - before for before, later in itertools.pairwise(asked)]
    assert gaps == [RETRY_MIN_MS * 2**i for i in range(len(gaps))]
    assert len(gaps) > 4
    # Once it answers, everybody is invited, and nothing is held against it.
    server.api.signature = None
    server.settle(horizon_ms=RETRY_MIN_MS * 2 ** len(asked))
    assert [memberships(server, rooms, user) for user in (CAROL, DAVE)] == [["invite"] * 3] * 2
    asked.clear()
    server.api.signature = silent
    server.api.remote("@erin:hs2.usir.test", "@erin:hs2.usir.test", space_id, "join")
    server.settle(horizon_ms=RETRY_MIN_MS)
    assert asked[-1] - asked[0] == RETRY_MIN_MS


def test_another_server_does_not_wait_for_one_that_does_not_answer() -> None:
    server = start_server()
    space_id = server.create_community("owner")
    rooms = channels(server, space_id)
    signatures = Signatures(server)
    erin = "@erin:hs3.usir.test"
    for user in (CAROL, erin):
        server.api.remote(user, user, space_id, "join")
    at_work = run(server, space_id)
    assert sorted(user for user, _ in signatures.waiting) == [CAROL, erin]
    signatures.answer(only=erin)
    signatures.answer(only=erin)
    # Only in the room that is held until Carol's server answers does Erin have to wait.
    assert sorted(memberships(server, rooms, erin), key=str) == [None, "invite", "invite"]
    signatures.answer(NO_ANSWER)
    signatures.answer()
    assert at_work.called
    assert memberships(server, rooms, erin) == ["invite"] * 3


def test_a_failure_that_nobody_expected_loses_nobody(monkeypatch: pytest.MonkeyPatch) -> None:
    server = start_server()
    space_id = server.create_community("owner")
    rooms = channels(server, space_id)
    signatures = Signatures(server)
    erin = "@erin:hs3.usir.test"
    for user in (CAROL, erin):
        server.api.remote(user, user, space_id, "join")

    async def no_database(_self: Reconciler, _action: Any) -> bool:
        raise RuntimeError("the database is down")

    at_work = run(server, space_id)
    with monkeypatch.context() as down:
        down.setattr(Reconciler, "_moot", no_database)
        signatures.answer(SynapseError(403, "no", "M_FORBIDDEN"), only=erin)
        assert not at_work.called  # what has begun is finished first
        signatures.answer()
    assert at_work.called
    assert signatures.waiting == {}  # and nothing else is begun
    server.api.signature = None
    server.settle()
    assert [memberships(server, rooms, user) for user in (CAROL, erin)] == [["invite"] * 3] * 2


def test_whoever_waits_for_no_other_server_goes_first() -> None:
    server = start_server()
    space_id = server.create_community("owner")
    server.api.remote(CAROL, CAROL, space_id, "join")
    zoe = member_join(server, space_id, "zoe")
    server.settle()
    add_channel(server, space_id)
    server.settle()
    games = channels(server, space_id)["games"]
    assert changes(server, games) == [(OWNER, "join"), (zoe, "join"), (CAROL, "invite")]


def test_a_channel_that_fills_gives_way_to_a_removal() -> None:
    server = start_server()
    space_id, members = with_members(server, 30)
    first, last = members[0], members[-1]

    def remove_two() -> None:
        for user in (first, last):
            resolve(server.api.update_room_membership(OWNER, user, space_id, "ban"))

    add_channel(server, space_id)
    joined = at_join(server, 3, remove_two)
    server.settle()
    games = channels(server, space_id)["games"]
    done = changes(server, games)
    removed_at = done.index((first, "ban"))
    # A few of those whom the removal does not concern get in before.
    assert removed_at == ROOM_CONCURRENCY
    assert (first, "join") in done[:removed_at]
    assert last not in joined
    room = server.api.room(games)
    assert {user: room.membership(user) for user in members[1:-1]} == dict.fromkeys(
        members[1:-1], "join"
    )


def test_a_join_that_broke_off_is_not_taken_for_one_that_was_made() -> None:
    """Nothing would look at the next join of the user there, which is their own."""
    server = start_server()
    space_id, _ = with_members(server, 0)
    broken: list[tuple[str, str]] = []

    def breaks(_sender: str, target: str, room_id: str, change: str) -> bool:
        if change != "join" or broken:
            return False
        broken.append((room_id, target))
        return True

    member_join(server, space_id, "dan")
    server.api.membership_failures.append((breaks, RuntimeError("a fault")))
    resolve(server.community.reconciler.run(space_id))
    assert not server.community.reconciler.made_join(*broken[0])


@pytest.mark.parametrize("ends", ["channel", "community"])
def test_nobody_is_let_into_what_is_gone(ends: str) -> None:
    server = start_server()
    space_id, _ = with_members(server, 12)
    before = server.api.room(space_id).content(ev.CHANNELS)

    def end() -> None:
        now = server.api.clock.now_ms
        if ends == "channel":
            write(server, OWNER, space_id, ev.CHANNELS, before)
        else:
            write(server, OWNER, space_id, ev.DISSOLVED, {"v": 1, "dissolved_ts": now})

    add_channel(server, space_id)
    joined = at_join(server, 3, end)
    server.settle()
    assert len(joined) == 3
    calls = server.api.membership_calls
    games = next(room for _, _, room, change in calls[::-1] if change == "join")
    assert server.api.room(games).members() == {SERVICE, *joined}


def test_people_get_in_where_something_else_happens_all_the_time(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    server = start_server()
    space_id = server.create_community("owner")
    rooms = channels(server, space_id)
    real_pass = Reconciler._pass
    alice = "@alice:hs1.usir.test"
    seen: list[int] = []

    async def busy(self: Reconciler, space: str, scope: Scope, state: Any) -> None:
        seen.append(memberships(server, rooms, alice).count("join"))
        if len(seen) < 10:
            member_join(server, space_id, f"visitor{len(seen)}")
        await real_pass(self, space, scope, state)

    monkeypatch.setattr(Reconciler, "_pass", busy)
    member_join(server, space_id, "alice")
    server.settle()
    assert seen[:2] == [0, 3]
    assert len(seen) == 10
    assert memberships(server, rooms, "@visitor9:hs1.usir.test") == ["join"] * 3


def test_a_full_pass_over_all_communities_waits_for_no_invitation() -> None:
    server = start_server()
    space_id = server.create_community("owner")
    rooms = channels(server, space_id)
    signatures = Signatures(server)
    server.api.remote(CAROL, CAROL, space_id, "join")
    resolve(server.community.full_passes())  # which must not wait
    assert signatures.waiting == {}
    server.api.signature = None
    server.settle()
    assert memberships(server, rooms, CAROL) == ["invite"] * 3


def test_the_reconcilers_own_joins_start_no_pass(monkeypatch: pytest.MonkeyPatch) -> None:
    server = start_server()
    space_id, members = with_members(server, 3)
    scopes: list[Scope] = []
    real_pass = Reconciler._pass

    async def recorded(self: Reconciler, space: str, scope: Scope, state: Any) -> None:
        scopes.append(scope)
        await real_pass(self, space, scope, state)

    monkeypatch.setattr(Reconciler, "_pass", recorded)
    add_channel(server, space_id)
    server.settle()
    games = channels(server, space_id)["games"]
    assert scopes == [Scope(settings=True)]
    # What members do themselves does.
    for change in ("leave", "join"):
        resolve(server.api.update_room_membership(members[0], members[0], games, change))
        server.settle()
    assert scopes[1:] == [Scope(members={members[0]})] * 2


def test_a_join_that_synapse_never_reported_is_forgotten() -> None:
    server = start_server()
    space_id, [bob] = with_members(server, 1)
    general = channels(server, space_id)["general"]
    reconciler = server.community.reconciler
    assert not reconciler.made_join(general, bob)
    reconciler._joins[(general, bob)] = server.api.clock.now_ms
    server.api.clock.advance(REPORTED_MS)
    assert not reconciler.made_join(general, bob)


def test_an_invitation_says_when_someone_of_another_server_has_no_name() -> None:
    server = start_server()
    space_id = server.create_community("owner")
    general = server.api.room(channels(server, space_id)["general"])
    server.api.remote(CAROL, CAROL, space_id, "join", displayname="Carol")
    alice = member_join(server, space_id, "alice")
    server.settle()
    invitation = general.state[(plan.MEMBER, CAROL)]
    assert invitation.sender == SERVICE
    assert (invitation.content["displayname"], invitation.content["avatar_url"]) == ("Carol", None)
    # Synapse fills in the names of its own users.
    assert "displayname" not in general.state[(plan.MEMBER, alice)].content
