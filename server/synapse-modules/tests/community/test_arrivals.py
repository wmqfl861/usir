# SPDX-License-Identifier: AGPL-3.0-only
"""Letting people into channels comes last and gives way (``Reconciler._let_in``): nothing
else in a community waits for a server that is slow to sign an invitation, or for a new
channel to fill."""

from __future__ import annotations

import itertools
from collections.abc import Callable
from typing import Any

import pytest
from synapse.module_api import NOT_SPAM
from synapse.module_api.errors import Codes, SynapseError
from test_reconciler import OWNER, channels, member_join, write
from twisted.internet import defer
from wp2_fakes import SERVICE, Server, start_server

from usir_synapse.common.testing import resolve, started
from usir_synapse.community import events as ev
from usir_synapse.community import plan, reconciler, together
from usir_synapse.community.reconciler import (
    PATIENCE_MS,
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


def test_a_channel_that_fills_gives_way_to_a_removal(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(reconciler, "TOGETHER", ROOM_CONCURRENCY)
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
    # Who was being let in together with them gets in before, and nobody else.
    assert removed_at == 1 + ROOM_CONCURRENCY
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
@pytest.mark.parametrize(("moment", "come"), [(1, 1), (3, 1 + 4)])
def test_nobody_is_let_into_what_is_gone(
    moment: int, come: int, ends: str, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(reconciler, "TOGETHER", 4)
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
    joined = at_join(server, moment, end)
    server.settle()
    assert len(joined) == come  # the one who came first, and those who were on their way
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


# -- together ---------------------------------------------------------------------------


def new_channel(server: Server, space_id: str) -> str:
    """One more channel, with everybody in it that gets in."""
    add_channel(server, space_id)
    server.settle()
    return channels(server, space_id)["games"]


def test_the_members_of_this_server_come_into_a_channel_together() -> None:
    server = start_server()
    space_id, members = with_members(server, 30)
    server.api.together.clear()
    games = new_channel(server, space_id)
    first, *others = sorted([OWNER, *members])
    assert changes(server, games)[0] == (first, "join")
    assert server.api.together == [others]
    room = server.api.room(games)
    assert room.members() == {SERVICE, OWNER, *members}
    # They say what every join of a channel says.
    one, another = (room.state[(plan.MEMBER, user)].content for user in (first, others[0]))
    allowed_by = {"join_authorised_via_users_server": SERVICE}
    assert another == {**one, **allowed_by}
    assert (
        another[ev.CAUSE_FIELD]["event_id"]
        == server.api.room(space_id).state[(ev.CHANNELS, "")].event_id
    )
    # Synapse does not have others wait for that, who come in on their own.
    counts = server.api._hs.member_handler._join_rate_per_room_limiter.counts
    assert counts[games] == 1


def test_only_so_many_come_in_together(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(reconciler, "TOGETHER", 4)
    server = start_server()
    space_id, members = with_members(server, 11)
    server.api.together.clear()
    games = new_channel(server, space_id)
    everybody = sorted([OWNER, *members])
    assert server.api.together == [everybody[1:5], everybody[6:10]]
    assert server.api.room(games).members() == {SERVICE, *everybody}


def test_one_channel_at_a_time_takes_many_in_together(monkeypatch: pytest.MonkeyPatch) -> None:
    """Whatever comes meanwhile waits for what has begun."""
    server = start_server()
    space_id, members = with_members(server, 20)
    current = server.api.room(space_id).content(ev.CHANNELS)["channels"]
    more = [{"key": f"c{i}", "name": "频道", "kind": "chat", "order": 3 + i} for i in range(3)]
    really_join, waiting = together.join, list[defer.Deferred[None]]()

    async def join_later(*args: Any) -> bool:
        waiting.append(defer.Deferred())
        await waiting[-1]
        return await really_join(*args)

    monkeypatch.setattr(together, "join", join_later)
    write(server, OWNER, space_id, ev.CHANNELS, {"v": 1, "channels": [*current, *more]})
    at_work = run(server, space_id)
    while waiting:
        [begun] = waiting
        waiting.clear()
        begun.callback(None)
    assert at_work.called
    for key, room_id in channels(server, space_id).items():
        assert server.api.room(room_id).members() == {SERVICE, OWNER, *members}, key


WHYS = ["suspended", "a module", "the event", "invited", "banned", "there", "gone"]


@pytest.mark.parametrize("why", WHYS)
def test_who_cannot_come_in_with_the_others_holds_up_nobody(why: str) -> None:
    server = start_server()
    space_id, members = with_members(server, 8)
    who = members[3]
    store = server.api._hs.datastores.main
    refused = [who]

    async def user_may_join_room(user_id: str, _room_id: str, _is_invited: bool) -> Any:
        return Codes.FORBIDDEN if user_id in refused else NOT_SPAM

    async def check_event_allowed(event: Any, _state: Any) -> tuple[bool, None]:
        return not (event.type == plan.MEMBER and event.sender in refused), None

    check_event_allowed.__module__ = Reconciler.__module__  # like one of ours (``room_state``)

    def at_first() -> None:
        """Before the first of them joins, who comes in by themselves."""
        room_id = server.api.membership_calls[-1][2]
        if change := {"invited": "invite", "banned": "ban"}.get(why):
            resolve(server.api.update_room_membership(SERVICE, who, room_id, change))
        elif why == "there":
            resolve(server.api.update_room_membership(who, who, room_id, "join"))
        elif why == "gone":  # and the modules were not told yet
            del server.api.room(space_id).state[(plan.MEMBER, who)]

    if why == "suspended":
        store.suspended.add(who)
    elif why == "a module":
        server.api.register_spam_checker_callbacks(user_may_join_room=user_may_join_room)
    elif why == "the event":
        server.api.register_third_party_rules_callbacks(check_event_allowed=check_event_allowed)
    server.api.together.clear()
    add_channel(server, space_id)
    at_join(server, 1, at_first)
    resolve(server.community.reconciler.run(space_id))
    games = channels(server, space_id)["games"]
    everybody = {OWNER, *members}
    assert server.api.together == [sorted(everybody - {min(everybody), who})]
    expected = everybody if why in {"invited", "there"} else everybody - {who}
    assert server.api.room(games).members() == {SERVICE, *expected}
    # Whatever it was, they get in once it is over.
    store.suspended.clear()
    refused.clear()
    server.settle()
    if why != "gone":
        assert server.api.room(games).membership(who) == "join"


@pytest.mark.parametrize("comes_back", [False, True])
def test_who_goes_as_it_begins_does_not_come_in_with_the_others(comes_back: bool) -> None:
    server = start_server()
    space_id, members = with_members(server, 8)
    server.api.together.clear()
    who = members[4]

    def goes() -> None:
        if comes_back:
            resolve(server.api.update_room_membership(who, who, space_id, "leave"))
            resolve(server.api.update_room_membership(who, who, space_id, "join"))
        else:
            resolve(server.api.update_room_membership(OWNER, who, space_id, "ban"))

    add_channel(server, space_id)
    joined = at_join(server, 1, goes)
    server.settle()
    others = [user for user in sorted([OWNER, *members])[1:] if user != who]
    assert server.api.together == [others]
    assert (who in joined) is comes_back


def test_nobody_comes_into_a_blocked_channel_until_it_is_open_again() -> None:
    server = start_server()
    space_id, members = with_members(server, 8)
    server.api.together.clear()
    blocked = server.api._hs.datastores.main.blocked

    def block() -> None:
        blocked.add(server.api.membership_calls[-1][2])

    add_channel(server, space_id)
    at_join(server, 1, block)
    resolve(server.community.reconciler.run(space_id))
    games = server.api.room(channels(server, space_id)["games"])
    assert games.members() == {SERVICE, min(OWNER, *members)}
    blocked.clear()
    server.settle()
    assert games.members() == {SERVICE, OWNER, *members}


def test_who_comes_in_with_the_others_has_failed_for_the_last_time() -> None:
    server = start_server()
    space_id, members = with_members(server, 8)
    suspended, left_alone = server.api._hs.datastores.main.suspended, members[3]
    suspended.add(left_alone)
    games = new_channel(server, space_id)
    backoff = server.community.reconciler._backoff
    assert list(backoff) == [(games, left_alone)]
    _, again_ms = backoff[games, left_alone]
    server.api.clock.advance(again_ms - server.api.clock.now_ms - 1)
    suspended.clear()
    server.api.together.clear()
    _, second = (member_join(server, space_id, name) for name in ("a1", "a2"))
    server.settle()
    assert server.api.together == [[second, left_alone]]
    assert backoff == {}


def test_if_they_cannot_come_in_together_they_come_one_by_one() -> None:
    server = start_server()
    space_id, members = with_members(server, 8)
    server.api.together.clear()
    add_channel(server, space_id)

    def refused(sender: str, _target: str, _room_id: str, change: str) -> bool:
        return change == "join" and sender == members[5]

    server.api.membership_failures.append((refused, SynapseError(403, "no", "M_FORBIDDEN")))
    resolve(server.community.reconciler.run(space_id))
    games = channels(server, space_id)["games"]
    assert server.api.together == []
    assert server.api.room(games).members() == {SERVICE, OWNER, *members}


def test_they_come_in_together_once_the_history_has_one_end(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Something else was written there in the same moment. The next of them on their own brings
    the two together."""
    server = start_server()
    space_id, members = with_members(server, 8)
    really_join, tried = together.join, list[int]()

    async def join(hs: Any, sender: str, room_id: str, joins: Any) -> bool:
        if not tried:
            server.api.message(SERVICE, room_id, beside=True)
        tried.append(len(joins))
        return await really_join(hs, sender, room_id, joins)

    monkeypatch.setattr(together, "join", join)
    server.api.together.clear()
    add_channel(server, space_id)
    resolve(server.community.reconciler.run(space_id))
    games = channels(server, space_id)["games"]
    everybody = sorted([OWNER, *members])
    assert tried == [8, 7]
    assert server.api.together == [everybody[2:]]
    assert server.api.room(games).members() == {SERVICE, *everybody}


@pytest.mark.parametrize("before", [True, False])
def test_a_fault_while_they_come_in_together_loses_nobody(
    before: bool, monkeypatch: pytest.MonkeyPatch
) -> None:
    server = start_server()
    space_id, members = with_members(server, 8)
    add_channel(server, space_id)
    rooms, asked = server.community.reconciler._rooms, list[str]()
    really = rooms.joined_users

    async def no_database(room_id: str) -> frozenset[str]:
        asked.append(room_id)
        if len(asked) == (1 if before else 2):
            raise RuntimeError("the database is down")
        return await really(room_id)

    def go_wrong() -> None:
        monkeypatch.setattr(rooms, "joined_users", no_database)

    at_join(server, 1, go_wrong)
    resolve(server.community.reconciler.run(space_id))
    games = channels(server, space_id)["games"]
    assert len(server.api.room(games).members()) == (2 if before else 10)
    server.settle()
    assert server.api.room(games).members() == {SERVICE, OWNER, *members}


# -- encrypted communities ----------------------------------------------------------------

ADMIN, ERIN = "@admin:hs1.usir.test", "@erin:hs3.usir.test"


def encrypted(server: Server, *remote: str) -> str:
    """An encrypted community with its owner, an admin, two members and these of other servers."""
    space_id = server.create_community("owner", join_mode="invite")
    for name in ("admin", "zoe", "yan"):
        member_join(server, space_id, name)
    for user in remote:
        resolve(server.api.update_room_membership(OWNER, user, space_id, "invite"))
        server.api.remote(user, user, space_id, "join")
    write(server, OWNER, space_id, ev.ROLES, {"v": 1, "admins": [ADMIN]})
    server.settle()
    return space_id


def test_who_runs_an_encrypted_community_comes_into_a_new_channel_last() -> None:
    """Nobody can read what was written there before they came in, and they write first."""
    server = start_server()
    space_id = encrypted(server, CAROL)
    done = changes(server, new_channel(server, space_id))
    yan, zoe = "@yan:hs1.usir.test", "@zoe:hs1.usir.test"
    assert done == [
        (yan, "join"),
        (zoe, "join"),
        (CAROL, "invite"),
        (ADMIN, "join"),
        (OWNER, "join"),
    ]


def test_they_wait_for_whoever_could_not_come_in_together(monkeypatch: pytest.MonkeyPatch) -> None:
    server = start_server()
    space_id = encrypted(server, CAROL)
    ordinary = ["@yan:hs1.usir.test", "@zoe:hs1.usir.test"]
    ordinary += [member_join(server, space_id, name) for name in ("zara", "zhou")]
    server.settle()

    async def not_now(*_: Any) -> bool:
        return False

    monkeypatch.setattr(together, "join", not_now)
    done = changes(server, new_channel(server, space_id))
    first = [(user, "join") for user in sorted(ordinary)]
    assert done == [*first, (CAROL, "invite"), (ADMIN, "join"), (OWNER, "join")]


def test_they_do_not_wait_for_a_server_that_does_not_answer() -> None:
    server = start_server()
    space_id = encrypted(server, CAROL, DAVE, ERIN)
    add_channel(server, space_id)
    signatures = Signatures(server)
    at_work = run(server, space_id)
    games = server.api.room(channels(server, space_id)["games"])
    here = {"@yan:hs1.usir.test", "@zoe:hs1.usir.test"}
    # As long as they may answer, the others wait.
    assert games.members() == {SERVICE, *here}
    signatures.answer(NO_ANSWER)
    assert games.members() == {SERVICE, *here}
    signatures.answer(NO_ANSWER)
    assert at_work.called
    assert games.members() == {SERVICE, *here, OWNER, ADMIN}
    server.api.signature = None
    server.settle()
    assert games.members("invite") == {CAROL, DAVE, ERIN}


def test_they_do_not_wait_long_for_one_that_takes_its_time(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    each = 5_000
    monkeypatch.setattr(reconciler, "PATIENCE_EACH_MS", each)
    server = start_server()
    strangers = [f"@s{i:02}:hs3.usir.test" for i in range(20)]
    space_id = encrypted(server, *strangers)
    add_channel(server, space_id)
    signatures = Signatures(server)
    at_work = run(server, space_id)
    games = server.api.room(channels(server, space_id)["games"])
    patience, waited = PATIENCE_MS + each * (len(strangers) + 2), 0
    while OWNER not in games.members():
        server.api.clock.advance(7_900)
        waited += 7_900
        signatures.answer()
    assert patience < waited < patience + 7_900
    assert ADMIN in games.members()
    while signatures.waiting:
        signatures.answer()
    assert at_work.called
    assert games.members("invite") == set(strangers)
    resolve(server.community.reconciler.run_full(space_id))
    member_join(server, space_id, "xia")  # the next one is not in a hurry because of that
    server.settle()
    assert server.community.reconciler._communities[space_id].patience == {}


def test_who_wrote_first_matters_in_no_other_community() -> None:
    """What was written before somebody came can be read there."""
    server = start_server()
    space_id = server.create_community("owner")
    member_join(server, space_id, "zoe")
    server.api.remote(CAROL, CAROL, space_id, "join")
    server.settle()
    done = changes(server, new_channel(server, space_id))
    assert done == [(OWNER, "join"), ("@zoe:hs1.usir.test", "join"), (CAROL, "invite")]
