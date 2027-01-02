# SPDX-License-Identifier: AGPL-3.0-only
"""What a server that has nobody in a room any more is told about the removal of its member,
and what not. Between two servers: tests/e2e/wp2/test_missed_removals.py."""

from __future__ import annotations

from collections.abc import Iterable
from inspect import signature
from types import SimpleNamespace
from typing import Any
from unittest.mock import AsyncMock, Mock

import pytest
from synapse import visibility
from synapse.api.errors import AuthError
from synapse.federation.sender import per_destination_queue
from twisted.internet import defer
from wp2_fakes import FakeEvent

from usir_synapse.common.testing import FakeClock, resolve, started
from usir_synapse.community import removals
from usir_synapse.community.remote import server_of

HS1, HS2, HS3 = "hs1.usir.test", "hs2.usir.test", "hs3.usir.test"
OWNER, SERVICE, ANN = f"@owner:{HS1}", f"@usir-service:{HS1}", f"@ann:{HS1}"
RITA, TOM = f"@rita:{HS2}", f"@tom:{HS3}"
ROOM, OTHER = "!room", "!other"
MEMBER, MESSAGE = "m.room.member", "m.room.message"
#: What Synapse gives with one answer at most.
MOST = 20


class Server:
    """The parts of Synapse that answer other servers about a room. Each room is a line of
    events, in the order in which they were stored; who is in it is said by ``there``."""

    def __init__(self) -> None:
        self.hostname = HS1
        self.now = FakeClock()
        self.events: dict[str, FakeEvent] = {}
        self.lines: dict[str, list[FakeEvent]] = {ROOM: [], OTHER: []}
        self.there: set[tuple[str, str]] = {(ROOM, HS1), (OTHER, HS1)}
        self.partial: set[str] = set()
        self.communities = {ROOM, OTHER}
        #: What an answer waits for, if anything, and what it asks for on the way.
        self.slow: defer.Deferred[None] | None = None
        self.asides: list[tuple[str, str]] = []
        self.guard = SimpleNamespace(assert_host_in_room=self.assert_host_in_room)
        self.handler = SimpleNamespace(
            on_get_missing_events=self.before, get_persisted_pdu=self.one
        )
        self.server = SimpleNamespace(
            on_state_ids_request=self.about,
            on_room_state_request=self.about,
            on_event_auth=self.about,
        )

        async def of_community(room_id: str) -> bool:
            return room_id in self.communities

        removals.install(SimpleNamespace(_hs=self), of_community)

    def get_clock(self) -> Any:
        return SimpleNamespace(time_msec=lambda: self.now.now_ms)

    def get_datastores(self) -> Any:
        return SimpleNamespace(main=self)

    def get_event_auth_handler(self) -> Any:
        return self.guard

    def get_federation_handler(self) -> Any:
        return self.handler

    def get_federation_server(self) -> Any:
        return self.server

    def get_state_handler(self) -> Any:
        return SimpleNamespace(get_hosts_in_room_at_events=self.hosts_at)

    async def hosts_at(self, room_id: str, event_ids: list[str]) -> frozenset[str]:
        """Whose users are in there right after this event."""
        [event_id] = event_ids
        members: dict[str | None, Any] = {}
        for event in self.lines[room_id]:
            if event.type == MEMBER:
                members[event.state_key] = event.content["membership"]
            if event.event_id == event_id:
                break
        return frozenset(server_of(str(u)) for u, now in members.items() if now == "join")

    async def is_host_joined(self, room_id: str, host: str) -> bool:
        return (room_id, host) in self.there

    async def is_partial_state_room(self, room_id: str) -> bool:
        return room_id in self.partial

    async def get_event(self, event_id: str, **_options: Any) -> FakeEvent | None:
        return self.events.get(event_id)

    async def get_events(self, event_ids: Iterable[str]) -> dict[str, FakeEvent]:
        return {
            event_id: self.events[event_id] for event_id in event_ids if event_id in self.events
        }

    async def get_successor_events(self, event_id: str) -> list[str]:
        return [e.event_id for e in self.events.values() if event_id in e.follows]

    async def get_membership_event_ids_for_user(self, user_id: str, room_id: str) -> set[str]:
        line = self.lines[room_id]
        return {e.event_id for e in line if e.type == MEMBER and e.state_key == user_id}

    # -- Synapse's own answers: only to servers with somebody in the room ----------------

    async def assert_host_in_room(self, room_id: str, host: str, partial: bool = False) -> None:
        if (room_id, host) not in self.there:
            raise AuthError(403, "Host not in room.")

    async def before(
        self, origin: str, room_id: str, earliest: list[str], latest: list[str], limit: int
    ) -> list[FakeEvent]:
        await self.guard.assert_host_in_room(room_id, origin)
        for room, host in self.asides:
            assert refused(self.guard.assert_host_in_room(room, host))
        if self.slow is not None:
            await self.slow
        found: set[str] = set()
        ahead = [before for event_id in latest for before in self.events[event_id].follows]
        while ahead and len(found) < min(limit, MOST):
            found.add(ahead[0])
            ahead += self.events[ahead.pop(0)].follows
        return [event for event in self.lines[room_id] if event.event_id in found]

    async def one(self, origin: str, event_id: str) -> FakeEvent:
        event = self.events[event_id]
        await self.guard.assert_host_in_room(event.room_id, origin)
        return event

    async def about(self, origin: str, room_id: str, event_id: str) -> str:
        await self.guard.assert_host_in_room(room_id, origin)
        return f"about {event_id}"

    # -- for the tests -------------------------------------------------------------------

    def add(
        self,
        event_type: str,
        sender: str,
        content: dict[str, Any] | None = None,
        state_key: str | None = None,
        *,
        room_id: str = ROOM,
        replaces: str | None = None,
        after: str | None = None,
    ) -> str:
        """``after``: what it follows, if not the last event."""
        line, number = self.lines[room_id], len(self.events) + 1
        event = FakeEvent(
            f"$e{number}", room_id, event_type, sender, content or {}, self.now.now_ms, 1, state_key
        )
        event.follows = [after or line[-1].event_id] if line else []
        event.internal_metadata.stream_ordering = number
        event.internal_metadata.received_ts = self.now.now_ms
        if replaces is not None:
            event.unsigned["replaces_state"] = replaces
        line.append(event)
        self.events[event.event_id] = event
        return event.event_id

    def member(
        self, sender: str, user_id: str, membership: str, replaces: str | None = None, **where: Any
    ) -> str:
        content = {"membership": membership}
        return self.add(MEMBER, sender, content, user_id, replaces=replaces, **where)

    def messages(self, count: int, **where: Any) -> list[str]:
        return [self.add(MESSAGE, OWNER, **where) for _ in range(count)]

    def ask(self, origin: str, room_id: str, *latest: str) -> list[str]:
        """The events that the server is told of when it asks what came before ``latest``."""
        answer = resolve(self.handler.on_get_missing_events(origin, room_id, [], [*latest], MOST))
        return [event.event_id for event in answer]


def refused(answer: Any) -> bool:
    try:
        resolve(answer)
    except AuthError as e:
        return e.code == 403
    return False


class Told:
    """A member was in a channel while a lot was said, was removed, and more was said."""

    def __init__(self) -> None:
        self.synapse = Server()
        self.settings = self.synapse.add("m.room.name", SERVICE, {"name": "闲聊"}, "")
        self.joined = self.synapse.member(RITA, RITA, "join")
        self.synapse.now.now_ms += removals.GRANT_MS
        self.said = self.synapse.messages(30)
        self.removal = self.synapse.member(SERVICE, RITA, "leave", self.joined)
        self.later = self.synapse.messages(2)
        self.topic = self.synapse.add("m.room.name", SERVICE, {"name": "新的"}, "")


def sent_when_it_comes_back(told: Told, server: str, *meant_for_it: str) -> list[list[str]]:
    """What Synapse sends, in each transaction, to a server that was out of reach for more than
    an hour; ``meant_for_it``: the last event of each room that it should have got."""
    synapse = told.synapse

    def newer(_: str, position: int) -> list[str]:
        order = [(synapse.events[e].internal_metadata.stream_ordering, e) for e in meant_for_it]
        return [event_id for number, event_id in order if number > position]

    async def events(event_ids: Any) -> dict[str, FakeEvent]:
        return {event_id: synapse.events[event_id] for event_id in event_ids}

    store = AsyncMock(
        is_host_joined=synapse.is_host_joined,
        is_partial_state_room=synapse.is_partial_state_room,
        get_events=events,
    )
    store.are_users_erased.return_value = {}
    store.get_catch_up_room_event_ids.side_effect = newer
    store.get_events_as_list.side_effect = lambda ids: [synapse.events[e] for e in ids]
    store.get_prev_events_for_room.side_effect = lambda room_id: [
        synapse.lines[room_id][-1].event_id
    ]
    # No room says who may see its history: whoever is in the room, "shared".
    states = SimpleNamespace(get_state_ids_for_events=AsyncMock(return_value={}))
    queue = SimpleNamespace(
        server_name=HS1,
        _destination=server,
        _store=store,
        _storage_controllers=SimpleNamespace(main=store, state=states),
        _transaction_manager=SimpleNamespace(send_new_transaction=AsyncMock()),
        _sticky_event_backlog_tracker=Mock(),
        _last_successful_stream_ordering=0,
        _catchup_last_skipped=0,
        _catching_up=True,
        _transmission_loop_enabled=True,
    )
    loop = per_destination_queue.PerDestinationQueue._catch_up_transmission_loop
    resolve(loop(queue))  # type: ignore[arg-type]
    assert not queue._catching_up
    calls = queue._transaction_manager.send_new_transaction.await_args_list
    assert {call.args[0] for call in calls} == {server}
    return [[event.event_id for event in call.args[1]] for call in calls]


def test_a_server_that_was_down_is_sent_the_removal() -> None:
    told = Told()
    synapse = told.synapse
    assert sent_when_it_comes_back(told, HS2, told.removal) == [[told.removal]]
    # With somebody in the room it is sent the newest event, and asks for the rest.
    synapse.there.add((ROOM, HS3))
    assert sent_when_it_comes_back(told, HS3, told.said[-1]) == [[told.topic]]
    # Each room on its own.
    [elsewhere, newest] = synapse.messages(2, room_id=OTHER)
    synapse.there.add((OTHER, HS2))
    assert sent_when_it_comes_back(told, HS2, told.removal, elsewhere) == [
        [told.removal],
        [newest],
    ]


def test_synapse_can_name_the_arguments_or_only_count_them() -> None:
    """It asks what to send in two places, and does both."""
    Told()
    ours = signature(per_destination_queue.filter_events_for_server).parameters
    theirs = signature(visibility.filter_events_for_server).parameters
    given = [name for name, p in theirs.items() if p.kind is p.POSITIONAL_OR_KEYWORD]
    assert ours != theirs
    assert [*ours][: len(given)] == given


def test_the_server_gets_the_last_events_before_the_removal() -> None:
    told = Told()
    assert told.synapse.ask(HS2, ROOM, told.removal) == told.said[-MOST:]


def test_afterwards_it_may_ask_about_these_events_and_the_state_at_them() -> None:
    told = Told()
    synapse, near = told.synapse, told.said[-MOST - 1 :]
    known = [told.settings, told.joined, *told.said, told.removal, *told.later, told.topic]
    questions = [
        synapse.server.on_state_ids_request,
        synapse.server.on_room_state_request,
        synapse.server.on_event_auth,
    ]

    def open_to(origin: str) -> tuple[list[list[str]], list[str]]:
        about = [[e for e in known if not refused(ask(origin, ROOM, e))] for ask in questions]
        single = [e for e in known if not refused(synapse.handler.get_persisted_pdu(origin, e))]
        return about, single

    def allowed_the_removal() -> tuple[list[list[str]], list[str]]:
        return [[], [], [told.removal]], []

    assert open_to(HS2) == allowed_the_removal()
    synapse.ask(HS2, ROOM, told.removal)
    # The state at an event consists of older ones, wherever in the room they lie.
    older = [told.settings, told.joined, *near]
    assert open_to(HS2) == ([near, near, [*near, told.removal]], older)
    assert open_to(HS3) == ([[], [], []], [])
    synapse.now.now_ms += removals.GRANT_MS
    assert open_to(HS2) == allowed_the_removal()
    assert synapse.ask(HS2, ROOM, told.removal) == told.said[-MOST:]


def test_what_it_was_told_of_one_room_opens_no_other() -> None:
    told = Told()
    synapse = told.synapse
    [elsewhere] = synapse.messages(1, room_id=OTHER)
    synapse.ask(HS2, ROOM, told.removal)
    assert refused(synapse.server.on_state_ids_request(HS2, OTHER, told.said[-1]))
    assert refused(synapse.handler.get_persisted_pdu(HS2, elsewhere))
    assert refused(synapse.handler.on_get_missing_events(HS2, OTHER, [], [elsewhere], MOST))


def test_nobody_else_gets_in_while_the_answer_is_made() -> None:
    """Synapse answers many requests at a time."""
    told = Told()
    synapse, gate = told.synapse, defer.Deferred[None]()
    [elsewhere] = synapse.messages(1, room_id=OTHER)
    synapse.slow, synapse.asides = gate, [(OTHER, HS2), (ROOM, HS3)]
    ask = synapse.handler.on_get_missing_events
    answer = started(ask(HS2, ROOM, [], [told.removal], MOST))
    assert not answer.called
    assert refused(ask(HS3, ROOM, [], [told.removal], MOST))
    assert refused(ask(HS2, OTHER, [], [elsewhere], MOST))
    assert refused(ask(HS2, ROOM, [], [told.later[0]], MOST))
    assert refused(synapse.handler.get_persisted_pdu(HS2, told.said[-1]))
    gate.callback(None)
    assert [event.event_id for event in resolve(answer)] == told.said[-MOST:]


def test_a_server_that_has_somebody_in_the_room_is_answered_as_ever() -> None:
    told = Told()
    synapse = told.synapse
    synapse.there.add((ROOM, HS2))
    assert synapse.ask(HS2, ROOM, told.topic) == [*told.said[-17:], told.removal, *told.later]
    assert synapse.ask(HS2, ROOM, told.removal) == told.said[-MOST:]
    synapse.there.remove((ROOM, HS2))
    # That opened nothing for later.
    assert refused(synapse.server.on_state_ids_request(HS2, ROOM, told.said[-1]))


def about_a_message(told: Told) -> list[str]:
    return [told.later[0]]


def about_two_events(told: Told) -> list[str]:
    return [told.removal, told.later[0]]


def about_nothing(told: Told) -> list[str]:
    return []


def about_an_unknown_event(told: Told) -> list[str]:
    return ["$unknown"]


def about_an_event_of_another_room(told: Told) -> list[str]:
    joined = told.synapse.member(RITA, RITA, "join", room_id=OTHER)
    return [told.synapse.member(SERVICE, RITA, "leave", joined, room_id=OTHER)]


def about_the_join(told: Told) -> list[str]:
    return [told.joined]


def about_somebody_of_another_server(told: Told) -> list[str]:
    joined = told.synapse.member(TOM, TOM, "join")
    return [told.synapse.member(SERVICE, TOM, "leave", joined)]


def about_somebody_who_left_by_themselves(told: Told) -> list[str]:
    joined = told.synapse.member(RITA, RITA, "join", told.removal)
    return [told.synapse.member(RITA, RITA, "leave", joined)]


def about_an_invitation_that_was_withdrawn(told: Told) -> list[str]:
    """Nobody of that server was in the room at that time."""
    invited = told.synapse.member(SERVICE, RITA, "invite", told.removal)
    return [told.synapse.member(SERVICE, RITA, "leave", invited)]


def about_an_application_that_was_refused(told: Told) -> list[str]:
    knocked = told.synapse.member(RITA, RITA, "knock", told.removal)
    return [told.synapse.member(OWNER, RITA, "leave", knocked)]


def about_an_event_that_took_nobody_out(told: Told) -> list[str]:
    joined = told.synapse.member(RITA, RITA, "join", told.removal)
    return [told.synapse.member(SERVICE, RITA, "invite", joined)]


def about_something_else_that_says_so(told: Told) -> list[str]:
    content = {"membership": "leave"}
    return [told.synapse.add("org.example", TOM, content, RITA, replaces=told.joined)]


def about_somebody_who_was_never_there(told: Told) -> list[str]:
    return [told.synapse.member(OWNER, f"@sam:{HS2}", "ban")]


@pytest.mark.parametrize(
    "question",
    [
        about_a_message,
        about_two_events,
        about_nothing,
        about_an_unknown_event,
        about_an_event_of_another_room,
        about_the_join,
        about_somebody_of_another_server,
        about_somebody_who_left_by_themselves,
        about_an_invitation_that_was_withdrawn,
        about_an_application_that_was_refused,
        about_an_event_that_took_nobody_out,
        about_something_else_that_says_so,
        about_somebody_who_was_never_there,
    ],
)
def test_no_other_question_is_answered(question: Any) -> None:
    told = Told()
    latest = question(told)
    assert refused(told.synapse.handler.on_get_missing_events(HS2, ROOM, [], latest, MOST))
    assert refused(told.synapse.server.on_state_ids_request(HS2, ROOM, told.said[-1]))


def test_only_rooms_of_communities_and_only_once_the_server_knows_them() -> None:
    told = Told()
    ask = told.synapse.handler.on_get_missing_events
    told.synapse.partial.add(ROOM)
    assert refused(ask(HS2, ROOM, [], [told.removal], MOST))
    told.synapse.partial.clear()
    told.synapse.communities.clear()
    assert refused(ask(HS2, ROOM, [], [told.removal], MOST))


class TakenOutAtOnce:
    """Rita comes into a room as the first one of her server. An admin who has not seen that
    bans her."""

    def __init__(self) -> None:
        self.synapse = Server()
        self.name = self.synapse.add("m.room.name", SERVICE, {"name": "闲聊"}, "")
        self.owner = self.synapse.member(OWNER, OWNER, "join")
        self.said = self.synapse.messages(2)
        # Both were written before her join was here, but it does not follow them.
        self.new_name = self.synapse.add("m.room.name", SERVICE, {"name": "新的"}, "")
        self.unread = self.synapse.messages(1)
        self.joined = self.synapse.member(RITA, RITA, "join", after=self.said[-1])
        self.removal = self.synapse.member(OWNER, RITA, "ban", after=self.unread[0])
        self.topic = self.synapse.add("m.room.topic", OWNER, {"topic": "新的"}, "")

    def single(self, origin: str) -> list[str]:
        """The events that the server gets when it asks for each of them."""
        ask, every = self.synapse.handler.get_persisted_pdu, self.synapse.events
        return [event_id for event_id in every if not refused(ask(origin, event_id))]


@pytest.mark.parametrize("question", ["on_state_ids_request", "on_room_state_request"])
@pytest.mark.parametrize("still_there", [True, False])
def test_whoever_just_came_in_may_know_the_room_as_it_was_before(
    question: str, still_there: bool
) -> None:
    taken = TakenOutAtOnce()
    synapse, ask = taken.synapse, getattr(taken.synapse.server, question)
    if still_there:
        synapse.there.add((ROOM, HS2))
    assert resolve(ask(HS2, ROOM, taken.said[1])) == f"about {taken.said[1]}"
    synapse.there.discard((ROOM, HS2))
    # Of the messages only the one right before the join, and nothing that it does not follow.
    assert taken.single(HS2) == [taken.name, taken.owner, taken.said[1], taken.joined]
    assert taken.single(HS3) == []


def test_that_is_over_ten_minutes_after_the_join() -> None:
    taken = TakenOutAtOnce()
    now, ask = taken.synapse.now, taken.synapse.server.on_state_ids_request
    now.now_ms += removals.GRANT_MS - 1
    assert not refused(ask(HS2, ROOM, taken.said[1]))
    assert taken.owner in taken.single(HS2)
    now.now_ms += 1
    assert refused(ask(HS2, ROOM, taken.said[1]))
    assert taken.single(HS2) == []


def test_what_was_fetched_from_the_past_of_the_room_is_not_part_of_it() -> None:
    """Synapse gives it a place below zero."""
    taken = TakenOutAtOnce()
    taken.synapse.events[taken.name].internal_metadata.stream_ordering = -1
    resolve(taken.synapse.server.on_state_ids_request(HS2, ROOM, taken.said[1]))
    assert taken.single(HS2) == [taken.owner, taken.said[1], taken.joined]


def another_server(taken: TakenOutAtOnce) -> tuple[str, str, str]:
    return HS3, ROOM, taken.said[1]


def another_room(taken: TakenOutAtOnce) -> tuple[str, str, str]:
    return HS2, OTHER, taken.said[1]


def an_event_that_the_join_does_not_follow(taken: TakenOutAtOnce) -> tuple[str, str, str]:
    return HS2, ROOM, taken.said[0]


def what_an_application_follows(taken: TakenOutAtOnce) -> tuple[str, str, str]:
    before = taken.synapse.member(OWNER, RITA, "leave", taken.removal)
    taken.synapse.member(RITA, RITA, "knock", before)
    return HS2, ROOM, before


def what_something_else_follows(taken: TakenOutAtOnce) -> tuple[str, str, str]:
    taken.synapse.add("org.example", RITA, {"membership": "join"}, RITA)
    return HS2, ROOM, taken.topic


def a_room_of_no_community(taken: TakenOutAtOnce) -> tuple[str, str, str]:
    taken.synapse.communities.clear()
    return HS2, ROOM, taken.said[1]


def a_room_that_is_not_all_here_yet(taken: TakenOutAtOnce) -> tuple[str, str, str]:
    taken.synapse.partial.add(ROOM)
    return HS2, ROOM, taken.said[1]


@pytest.mark.parametrize(
    "other",
    [
        another_server,
        another_room,
        an_event_that_the_join_does_not_follow,
        what_an_application_follows,
        what_something_else_follows,
        a_room_of_no_community,
        a_room_that_is_not_all_here_yet,
    ],
)
def test_nothing_else_is_told_of_the_state(other: Any) -> None:
    taken = TakenOutAtOnce()
    origin, room_id, event_id = other(taken)
    assert refused(taken.synapse.server.on_state_ids_request(origin, room_id, event_id))
    assert refused(taken.synapse.server.on_room_state_request(origin, room_id, event_id))
    assert taken.single(origin) == []


def test_a_removal_that_did_not_see_them_come_in_is_one_all_the_same() -> None:
    taken = TakenOutAtOnce()
    synapse, allowed_it = taken.synapse, taken.synapse.server.on_event_auth
    assert not refused(allowed_it(HS2, ROOM, taken.removal))
    before = [taken.name, taken.owner, *taken.said, taken.new_name, *taken.unread]
    assert synapse.ask(HS2, ROOM, taken.removal) == before
    assert taken.single(HS2) == [*before, taken.joined]
    assert refused(allowed_it(HS3, ROOM, taken.removal))
    assert refused(synapse.handler.on_get_missing_events(HS3, ROOM, [], [taken.removal], MOST))
    synapse.now.now_ms += removals.GRANT_MS
    assert refused(allowed_it(HS2, ROOM, taken.removal))
    assert refused(synapse.handler.on_get_missing_events(HS2, ROOM, [], [taken.removal], MOST))


def test_it_may_have_replaced_an_invitation() -> None:
    synapse = Server()
    invited = synapse.member(SERVICE, RITA, "invite")
    synapse.member(RITA, RITA, "join", invited, after=invited)
    removal = synapse.member(OWNER, RITA, "ban", invited, after=invited)
    assert synapse.ask(HS2, ROOM, removal) == [invited]


def test_a_ban_after_the_removal_is_not_what_took_them_out() -> None:
    taken = TakenOutAtOnce()
    banned = taken.synapse.member(OWNER, RITA, "ban", taken.removal)
    ask = taken.synapse.handler.on_get_missing_events
    assert refused(ask(HS2, ROOM, [], [banned], MOST))
    assert not refused(ask(HS2, ROOM, [], [taken.removal], MOST))


def test_an_invitation_withdrawn_before_they_came_in_is_something_else() -> None:
    synapse = Server()
    invited = synapse.member(SERVICE, RITA, "invite")
    withdrawn = synapse.member(SERVICE, RITA, "leave", invited)
    joined = synapse.member(RITA, RITA, "join", withdrawn)
    removal = synapse.member(OWNER, RITA, "ban", withdrawn, after=withdrawn)
    ask = synapse.handler.on_get_missing_events
    assert refused(ask(HS2, ROOM, [], [withdrawn], MOST))
    assert synapse.ask(HS2, ROOM, removal) == [invited, withdrawn]
    assert joined not in synapse.ask(HS2, ROOM, removal)


def test_who_left_since_needs_no_answer() -> None:
    taken = TakenOutAtOnce()
    synapse, ask = taken.synapse, taken.synapse.handler.on_get_missing_events
    left = synapse.member(RITA, RITA, "leave", taken.joined, after=taken.joined)
    assert refused(ask(HS2, ROOM, [], [taken.removal], MOST))
    # It does not matter which of the two was here first.
    removal = synapse.member(OWNER, RITA, "ban", after=taken.unread[0])
    assert left in synapse.events and refused(ask(HS2, ROOM, [], [removal], MOST))


def test_a_join_that_came_too_late_tells_no_more_than_its_answer_did() -> None:
    """Synapse answers it, with the room as it was before the join, but nobody came in."""
    taken = TakenOutAtOnce()
    synapse = taken.synapse
    synapse.events[taken.joined].internal_metadata.soft_failed = True
    assert refused(synapse.handler.on_get_missing_events(HS2, ROOM, [], [taken.removal], MOST))
    assert refused(synapse.server.on_event_auth(HS2, ROOM, taken.removal))
    assert not refused(synapse.server.on_state_ids_request(HS2, ROOM, taken.said[1]))
    assert taken.single(HS2) == [taken.name, taken.owner, taken.said[1], taken.joined]


def test_if_the_removal_follows_nothing_else_the_server_hears_of_that() -> None:
    synapse = Server()
    name = synapse.add("m.room.name", SERVICE, {"name": "闲聊"}, "")
    first, second = synapse.messages(2)
    beside = synapse.add("m.room.name", SERVICE, {"name": "新的"}, "", after=first)
    removal = synapse.member(OWNER, RITA, "ban", after=second)
    joined = synapse.member(RITA, RITA, "join", after=second)
    synapse.events[joined].internal_metadata.soft_failed = True
    assert synapse.ask(HS2, ROOM, removal) == [second]
    assert not refused(synapse.server.on_event_auth(HS2, ROOM, removal))
    assert not refused(synapse.server.on_state_ids_request(HS2, ROOM, first))
    single = synapse.handler.get_persisted_pdu
    given = [event_id for event_id in synapse.events if not refused(single(HS2, event_id))]
    assert given == [name, first, second]
    assert beside not in given


def test_it_does_not_matter_which_of_the_two_was_stored_first() -> None:
    synapse = Server()
    said = synapse.messages(3)
    removal = synapse.member(OWNER, RITA, "ban", after=said[2])
    synapse.member(RITA, RITA, "join", after=said[0])
    assert synapse.ask(HS2, ROOM, removal) == said


def test_a_join_that_follows_what_nobody_has_opens_nothing() -> None:
    synapse = Server()
    name = synapse.add("m.room.name", SERVICE, {"name": "闲聊"}, "")
    synapse.member(RITA, RITA, "join", after="$unknown")
    # It is for Synapse to say that it does not have it.
    assert not refused(synapse.server.on_state_ids_request(HS2, ROOM, "$unknown"))
    assert refused(synapse.handler.get_persisted_pdu(HS2, name))


def test_what_came_with_the_state_of_the_room_says_nothing_about_when_they_came_in() -> None:
    """Synapse keeps what the other server wrote with it."""
    taken = TakenOutAtOnce()
    taken.synapse.events[taken.joined].internal_metadata.outlier = True
    assert refused(taken.synapse.server.on_event_auth(HS2, ROOM, taken.removal))
    assert refused(taken.synapse.server.on_state_ids_request(HS2, ROOM, taken.said[1]))


def test_a_new_name_that_came_too_late_changes_nothing() -> None:
    """On their own server they are still in there."""
    taken = TakenOutAtOnce()
    renamed = taken.synapse.member(RITA, RITA, "join", taken.joined, after=taken.joined)
    taken.synapse.events[renamed].internal_metadata.soft_failed = True
    assert taken.synapse.ask(HS2, ROOM, taken.removal) != []


def test_what_one_may_ask_for_lasts_as_long_as_its_reason() -> None:
    taken = TakenOutAtOnce()
    synapse, half = taken.synapse, removals.GRANT_MS // 2
    state = synapse.server.on_state_ids_request
    resolve(state(HS2, ROOM, taken.said[1]))
    synapse.now.now_ms += half
    synapse.ask(HS2, ROOM, taken.removal)
    assert not refused(state(HS2, ROOM, taken.joined))
    assert not refused(state(HS2, ROOM, taken.unread[0]))
    synapse.now.now_ms += half
    assert refused(state(HS2, ROOM, taken.joined))
    assert not refused(state(HS2, ROOM, taken.unread[0]))


def test_what_is_over_is_forgotten() -> None:
    now = FakeClock(0)
    grants = removals._Grants(lambda: now.now_ms)

    def add(number: int, room_id: str) -> None:
        cause = SimpleNamespace(event_id=f"$e{number}", room_id=room_id)
        grants.add(HS2, cause, removals._Grant(now.now_ms + 10, frozenset(), 1))

    for number in range(5):
        add(number, f"!room{number % 3}")
        now.now_ms += 1
    assert len(grants) == 3  # the last of room 2 was added at 2, those of 0 and 1 at 3 and 4
    now.now_ms = 13
    add(5, "!room3")
    add(6, "!room1")
    assert {key[1]: [*held] for key, held in grants._held.items()} == {
        "!room1": ["$e4", "$e6"],
        "!room3": ["$e5"],
    }


class AllHaveLeft:
    """Two of this server were in a room with Rita and Tom, and have left one after the other.
    Synapse does not know any more who else is in there."""

    def __init__(self) -> None:
        self.synapse = Server()
        for user in (RITA, TOM, OWNER, ANN):
            self.synapse.member(user, user, "join")
        self.toms = self.synapse.member(TOM, TOM, "leave")
        self.said = self.synapse.messages(30)
        self.anns = self.synapse.member(ANN, ANN, "leave")
        self.leave = self.synapse.member(OWNER, OWNER, "leave")
        self.synapse.there.remove((ROOM, HS1))


@pytest.mark.parametrize("of_a_community", [True, False])
def test_who_is_in_a_room_hears_that_the_last_ones_of_this_server_left(
    of_a_community: bool,
) -> None:
    left = AllHaveLeft()
    synapse, near = left.synapse, left.said[1 - MOST :]
    if not of_a_community:
        synapse.communities.clear()
    assert refused(synapse.server.on_state_ids_request(HS2, ROOM, near[0]))
    assert synapse.ask(HS2, ROOM, left.leave) == [*near, left.anns]
    for about in (near[0], left.anns):
        assert resolve(synapse.server.on_state_ids_request(HS2, ROOM, about)) == f"about {about}"
    assert refused(synapse.server.on_state_ids_request(HS2, ROOM, left.said[0]))
    assert resolve(synapse.server.on_event_auth(HS2, ROOM, left.leave)) == f"about {left.leave}"


def who_was_gone_by_then(left: AllHaveLeft) -> tuple[str, str]:
    return HS3, left.leave


def who_wants_to_know_something_else(left: AllHaveLeft) -> tuple[str, str]:
    return HS2, left.said[-1]


def who_asks_about_the_leave_of_somebody_else(left: AllHaveLeft) -> tuple[str, str]:
    return HS2, left.toms


def who_asks_while_others_of_this_server_are_in_there(left: AllHaveLeft) -> tuple[str, str]:
    left.synapse.there.add((ROOM, HS1))
    return HS2, left.anns


def who_asks_before_this_server_knows_the_room(left: AllHaveLeft) -> tuple[str, str]:
    left.synapse.partial.add(ROOM)
    return HS2, left.leave


@pytest.mark.parametrize(
    "question",
    [
        who_was_gone_by_then,
        who_wants_to_know_something_else,
        who_asks_about_the_leave_of_somebody_else,
        who_asks_while_others_of_this_server_are_in_there,
        who_asks_before_this_server_knows_the_room,
    ],
)
def test_nobody_else_hears_what_came_before_it(question: Any) -> None:
    left = AllHaveLeft()
    origin, latest = question(left)
    assert refused(left.synapse.handler.on_get_missing_events(origin, ROOM, [], [latest], MOST))
    assert refused(left.synapse.server.on_event_auth(origin, ROOM, latest))
