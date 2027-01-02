# SPDX-License-Identifier: AGPL-3.0-only
"""Getting what other servers have of a room and this one has not (``community.catch_up``)."""

from __future__ import annotations

from typing import Any

import pytest
from synapse.api.errors import HttpResponseException, RequestSendFailed
from synapse.handlers.worker_lock import NEW_EVENT_DURING_PURGE_LOCK_NAME
from synapse.http.client import BodyExceededMaxSize
from synapse.util.retryutils import NotRetryingDestination
from test_reconciler import OWNER
from test_recovery import (
    HS1,
    HS3,
    RITA,
    TOM,
    gaps,
    hears,
    joins,
    last,
    renames,
    same,
    two_servers,
)
from wp2_fakes import FakeEvent, Server, start_server

from usir_synapse.common.testing import resolve, started
from usir_synapse.community import catch_up
from usir_synapse.community.catch_up import ANSWER_S, MAX_LATEST, CatchUp, Gained


def gets(
    server: Server,
    room_id: str,
    servers: tuple[str, ...] = (HS1,),
    most: int = 1000,
    insist: tuple[str, ...] = (),
) -> Gained:
    getting = CatchUp(server.api._hs, server.api.get_current_time_msec)
    return resolve(getting.room(room_id, RITA, servers, most, insist=insist))


def rejoins(server: Server, room_id: str, *servers: str) -> bool | None:
    getting = CatchUp(server.api._hs, server.api.get_current_time_msec)
    return resolve(getting.rejoin(room_id, RITA, servers))


def happens(server: Server, room_id: str, times: int) -> list[FakeEvent]:
    """Events of a room that another server does not hear of."""
    somebody = {HS1: OWNER, HS3: TOM}[server.api.server_name]
    return [renames(server, somebody, room_id, f"第 {n} 个名字") for n in range(times)]


def beside(server: Server, after: FakeEvent, event_id: str) -> FakeEvent:
    """A message from somebody who has not heard of anything after this event."""
    room = server.api.room(after.room_id)
    event = server.api._event(room, "m.room.encrypted", OWNER, {"ciphertext": "x"}, None)
    event.event_id, event.follows, event.depth = event_id, [after.event_id], after.depth + 1
    server.api._store(room, event)
    return event


def a_third(here: Server, there: Server, room_id: str) -> Server:
    """A server that is in a room of the first one as well, and has all of it. The second one
    reaches it."""
    joins(here, TOM, [room_id])
    hears(there, here, room_id)
    third = start_server(HS3)
    third.api.login("tom")
    third.api.copy_rooms(here.api, [room_id])
    there.api._hs.others.up[HS3] = third.api
    return third


def questions(server: Server, question: str = "backfill") -> list[str]:
    return [name for name, what, _ in server.api._hs.others.asked if what == question]


def latest(server: Server, room_id: str, number: int) -> list[str]:
    return [event.event_id for event in server.api.room(room_id).timeline][-number:]


# -- all of it ----------------------------------------------------------------


def test_all_that_is_missing_comes_in_order_however_much_it_is() -> None:
    here, there, space_id, _ = two_servers()
    happens(here, space_id, 250)
    assert gets(there, space_id) == Gained(answered=[HS1], events=250)
    assert same(here, there, space_id)
    assert gaps(there) == []
    assert len(questions(there)) == 3
    # Synapse does not purge the room meanwhile.
    assert there.api._hs.locks == [(NEW_EVENT_DURING_PURGE_LOCK_NAME, space_id, False)]
    assert gets(there, space_id) == Gained(answered=[HS1])
    assert len(questions(there)) == 3


def test_the_order_is_that_of_what_follows_what() -> None:
    """How deep an event lies is what its server says. The two ends of a fork both come."""
    here, there, space_id, _ = two_servers()
    before = last(here, space_id)
    happened = happens(here, space_id, 3)
    beside(here, before, "$beside").depth = 10**6
    happened[0].depth, happened[1].depth = 10**9, 10**8
    assert gets(there, space_id).events == 4
    came = latest(there, space_id, 4)
    came.remove("$beside")
    assert came == [event.event_id for event in happened]
    assert gaps(there) == []


@pytest.mark.parametrize("its_id", ["$a", "$z"])
@pytest.mark.parametrize("came_too_late", [False, True])
def test_what_this_server_lost_comes_as_it_came_at_first(came_too_late: bool, its_id: str) -> None:
    """Somebody wrote a lot without having heard of the last three events, and that came here
    before the fourth, which shows it, or after that."""
    here, there, space_id, _ = two_servers()
    follows = last(here, space_id)
    theirs: list[FakeEvent] = []

    def writes() -> None:
        for number in reversed(range(12)):
            theirs.append(beside(here, (theirs or [follows])[-1], f"{its_id}{number}"))

    bring_back = there.back_up()
    mine = [renames(there, RITA, space_id, f"第 {n} 个名字") for n in range(3)]
    if not came_too_late:
        writes()
        for event in theirs:
            there.api.sent(event)
    mine.append(renames(there, RITA, space_id, "最后的名字"))
    for event in mine:
        here.api.sent(event)
    if came_too_late:
        writes()

    there = bring_back()
    assert gets(there, space_id) == Gained(answered=[HS1], events=16)
    came = [*mine, *theirs] if came_too_late else [*mine[:3], *theirs, mine[3]]
    assert latest(there, space_id, 16) == [event.event_id for event in came]
    assert gaps(there) == []


def test_what_several_servers_have_is_put_together() -> None:
    here, there, space_id, _ = two_servers()
    third = a_third(here, there, space_id)
    both = happens(here, space_id, 2)
    hears(third, here, space_id)
    assert gets(there, space_id, (HS1, HS3)) == Gained(answered=[HS1, HS3], events=2)
    assert questions(there) == [HS1]  # the other one had nothing to add
    beside(here, both[1], "$first")
    beside(third, both[1], "$third")
    assert gets(there, space_id, (HS1, HS3)) == Gained(answered=[HS1, HS3], events=2)
    assert sorted(latest(there, space_id, 2)) == ["$first", "$third"]
    # Nobody is asked for what another one gave already, however much it is.
    hears(there, third, space_id)
    many = happens(here, space_id, 150)
    hears(third, here, space_id)
    beside(third, many[-1], "$fourth")
    before = len(questions(there))
    assert gets(there, space_id, (HS1, HS3)) == Gained(answered=[HS1, HS3], events=151)
    assert questions(there)[before:] == [HS1, HS1, HS3]
    assert gaps(there) == []


# -- not all of it ------------------------------------------------------------


@pytest.mark.parametrize("servers", [(HS1, HS3), (HS3, HS1)])
def test_of_too_many_only_the_latest_comes(servers: tuple[str, str]) -> None:
    """That does not keep another server from giving what it has."""
    here, there, space_id, _ = two_servers()
    third = a_third(here, there, space_id)
    many, few = happens(here, space_id, 210), happens(third, space_id, 3)
    assert gets(there, space_id, servers, most=100) == Gained(answered=[*servers], events=4)
    assert questions(there).count(HS1) == 1
    # That is Synapse's own way: it gets ten more, and the state of here and that of there are
    # merged.
    came = [event.event_id for event in (*few, *many[-11:])]
    assert latest(there, space_id, 14) == came
    assert gaps(there) == [many[-11].event_id]


def test_what_nobody_has_any_more_does_not_keep_back_what_follows_it() -> None:
    here, there, space_id, _ = two_servers()
    happened = happens(here, space_id, 150)
    here.api.room(space_id).timeline.remove(happened[20])
    there.api._hs.others.latest = [happened[-1].event_id]
    assert gets(there, space_id) == Gained(answered=[HS1], events=129)
    assert latest(there, space_id, 129) == [event.event_id for event in happened[21:]]
    assert gaps(there) == [happened[21].event_id]


@pytest.mark.parametrize("servers", [(HS1, HS3), (HS3, HS1)])
def test_what_one_server_has_no_more_comes_from_another(servers: tuple[str, str]) -> None:
    here, there, space_id, _ = two_servers()
    third = a_third(here, there, space_id)
    happened = happens(here, space_id, 30)
    hears(third, here, space_id)
    here.api.room(space_id).timeline.remove(happened[20])
    assert gets(there, space_id, servers) == Gained(answered=[*servers], events=30)
    assert latest(there, space_id, 30) == [event.event_id for event in happened]
    assert gaps(there) == []


@pytest.mark.parametrize(("limit", "value"), [("MAX_MEMORY", 100_000), ("ALL_ANSWERS_MS", -1)])
def test_there_are_limits_to_the_size_and_the_time_of_it(
    limit: str, value: int, monkeypatch: pytest.MonkeyPatch
) -> None:
    """In memory each value counts, not only how long the text is: that is 25 kB for 100 of
    these events."""
    here, there, space_id, _ = two_servers()
    happens(here, space_id, 210)
    monkeypatch.setattr(catch_up, limit, value)
    assert gets(there, space_id) == Gained(answered=[HS1], events=1)
    assert len(questions(there)) == 1


def test_an_event_that_is_refused_does_not_keep_back_the_others() -> None:
    here, there, space_id, _ = two_servers()
    before = last(here, space_id)
    happened = happens(here, space_id, 15)
    beside(here, before, "$beside")
    there.api._hs.federation_events.refused.add(happened[1].event_id)
    assert gets(there, space_id) == Gained(answered=[HS1], events=15)
    came = latest(there, space_id, 15)
    came.remove("$beside")
    assert came == [event.event_id for event in (happened[0], *happened[2:])]
    assert gaps(there) == [happened[2].event_id]


def test_if_many_are_refused_it_goes_on_with_the_latest(monkeypatch: pytest.MonkeyPatch) -> None:
    here, there, space_id, _ = two_servers()
    happened = happens(here, space_id, 40)
    tried: list[str] = []

    async def refuse(hs: Any, server: str, event: FakeEvent) -> bool:
        tried.append(event.event_id)
        return False

    monkeypatch.setattr(catch_up, "take_first", refuse)
    monkeypatch.setattr(catch_up, "MOST_REFUSED", 5)
    there.api._hs.federation_events.refused.add(happened[0].event_id)
    assert gets(there, space_id) == Gained(answered=[HS1], events=1)
    assert tried == [event.event_id for event in happened[1:6]]
    assert latest(there, space_id, 11) == [event.event_id for event in happened[-11:]]


def test_what_happened_before_anybody_of_this_server_was_there_is_not_missing() -> None:
    here, there, space_id, _ = two_servers()
    space = there.api.room(space_id)
    joined = next(n for n, event in enumerate(space.timeline) if event.state_key == RITA)
    del space.timeline[:joined]
    beside(here, here.api.room(space_id).timeline[0], "$from-before")
    assert gets(there, space_id) == Gained(answered=[HS1])


# -- answers ------------------------------------------------------------------


@pytest.mark.parametrize(
    ("named", "answered"),
    [
        ("$event", []),
        ([f"$event{n}" for n in range(MAX_LATEST + 1)], []),
        ([17, None], [HS1]),
        (["$nobody-has-it"], [HS1]),
    ],
)
def test_nothing_happens_for_an_answer_that_makes_no_sense(named: Any, answered: list[str]) -> None:
    here, there, space_id, _ = two_servers()
    happens(here, space_id, 1)
    there.api._hs.others.latest = named
    before = last(there, space_id).event_id
    assert gets(there, space_id) == Gained(answered=answered)
    assert last(there, space_id).event_id == before


def test_events_of_other_rooms_are_left_out() -> None:
    here, there, space_id, rooms = two_servers()
    [event] = happens(here, rooms["general"], 1)
    event.follows = [last(here, space_id).event_id]
    here.api.room(space_id).timeline.append(event)
    there.api._hs.others.latest = [event.event_id]
    assert gets(there, space_id).events == 0


def test_a_server_that_is_down_did_not_answer() -> None:
    here, there, space_id, _ = two_servers()
    a_third(here, there, space_id)
    del there.api._hs.others.up[HS1]
    assert gets(there, space_id, (HS1, HS3)) == Gained(answered=[HS3], silent=[HS1])


def test_one_that_stops_to_answer_does_not_keep_the_others_from_giving_what_they_have() -> None:
    here, there, space_id, _ = two_servers()
    third = a_third(here, there, space_id)
    happens(here, space_id, 1)
    happens(third, space_id, 2)
    others = there.api._hs.others
    others.silent.add("backfill")
    getting = CatchUp(there.api._hs, there.api.get_current_time_msec)
    waiting = started(getting.room(space_id, RITA, [HS1, HS3], 1000))
    others.silent.clear()
    there.api._hs.reactor.advance(ANSWER_S - 1)
    assert not waiting.called
    there.api._hs.reactor.advance(1)
    assert waiting.result == Gained(answered=[HS3], silent=[HS1], events=2)


def test_a_server_that_synapse_leaves_alone_is_only_asked_if_that_is_insisted_on() -> None:
    here, there, space_id, _ = two_servers()
    happens(here, space_id, 1)
    there.api._hs.others.left_alone.add(HS1)
    assert gets(there, space_id) == Gained(silent=[HS1])
    assert gets(there, space_id, insist=(HS1,)) == Gained(answered=[HS1], events=1)


def sent_back(code: int) -> HttpResponseException:
    return HttpResponseException(code, "", b"{}")


@pytest.mark.parametrize("question", ["make_join", "backfill"])
@pytest.mark.parametrize(
    ("failure", "may_later"),
    [
        (sent_back(401), True),
        (sent_back(403), False),
        (sent_back(404), False),
        (RequestSendFailed(sent_back(500), can_retry=True), False),  # and would again
        (RequestSendFailed(ValueError("no JSON"), can_retry=False), False),
        (RequestSendFailed(BodyExceededMaxSize("too long"), can_retry=False), False),
        (RequestSendFailed(sent_back(429), can_retry=True), True),
        (RequestSendFailed(sent_back(502), can_retry=True), True),
        (RequestSendFailed(ConnectionError("gone"), can_retry=False), True),
        (NotRetryingDestination(0, 600_000, HS1), True),
    ],
    ids=["401", "403", "404", "500", "no-json", "too-long", "429", "502", "down", "left-alone"],
)
def test_who_has_nothing_to_say_is_told_from_who_may_answer_later(
    question: str, failure: Exception, may_later: bool
) -> None:
    here, there, space_id, _ = two_servers()
    happens(here, space_id, 1)
    there.api._hs.others.failing[HS1, question, space_id] = failure
    assert gets(there, space_id) == Gained(silent=[HS1] if may_later else [])


# -- a room that is lost ------------------------------------------------------


def test_a_lost_room_comes_back_through_the_first_server_with_which_that_works() -> None:
    here, there, space_id, _ = two_servers()
    a_third(here, there, space_id)
    del there.api.rooms[space_id]
    calls = there.api.membership_calls
    for failing in (2, 1):
        calls.clear()
        there.api.membership_failures += [(lambda *_: True, ConnectionError())] * failing
        assert rejoins(there, space_id, HS1, HS3) is (True if failing == 1 else None)
        assert calls == [(RITA, RITA, space_id, "join")] * 2
    assert there.api.room(space_id).membership(RITA) == "join"


def test_only_a_server_that_has_a_lost_room_is_joined_through() -> None:
    _, there, space_id, _ = two_servers()
    there.api._hs.others.up[HS3] = start_server(HS3).api
    del there.api.rooms[space_id]
    there.api.membership_calls.clear()
    assert rejoins(there, space_id, HS3) is False
    # One that does not answer may have it, and one that has trouble with it does.
    for code in (429, 500):
        failure = RequestSendFailed(sent_back(code), can_retry=True)
        there.api._hs.others.failing[HS1, "make_join", space_id] = failure
        assert rejoins(there, space_id, HS1, HS3) is None
    assert there.api.membership_calls == []
    # It is asked although it did not answer before.
    there.api._hs.others.failing.clear()
    there.api._hs.others.left_alone.add(HS1)
    assert rejoins(there, space_id, HS1, HS3) is True
