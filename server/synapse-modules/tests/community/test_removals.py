# SPDX-License-Identifier: AGPL-3.0-only
"""What a server that has nobody in a room any more is told about the removal of its member,
and what not. Between two servers: tests/e2e/wp2/test_missed_removals.py."""

from __future__ import annotations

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

HS1, HS2, HS3 = "hs1.usir.test", "hs2.usir.test", "hs3.usir.test"
OWNER, SERVICE = f"@owner:{HS1}", f"@usir-service:{HS1}"
RITA, TOM = f"@rita:{HS2}", f"@tom:{HS3}"
ROOM, OTHER = "!room", "!other"
MEMBER, MESSAGE = "m.room.member", "m.room.message"
#: What Synapse gives with one answer at most.
MOST = 20


class Server:
    """The parts of Synapse that answer other servers about a room. Each room is a line of
    events; who is in it is said by ``there``."""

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

    async def is_host_joined(self, room_id: str, host: str) -> bool:
        return (room_id, host) in self.there

    async def is_partial_state_room(self, room_id: str) -> bool:
        return room_id in self.partial

    async def get_event(self, event_id: str, **_options: Any) -> FakeEvent | None:
        return self.events.get(event_id)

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
        line = self.lines[room_id]
        end = min(line.index(self.events[event_id]) for event_id in latest)
        return line[max(0, end - min(limit, MOST)) : end]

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
    ) -> str:
        line, number = self.lines[room_id], len(self.events) + 1
        event = FakeEvent(
            f"$e{number}", room_id, event_type, sender, content or {}, self.now.now_ms, 1, state_key
        )
        previous = [line[-1].event_id] if line else []
        event.prev_event_ids = lambda: previous  # type: ignore[attr-defined]
        event.internal_metadata.stream_ordering = number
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


def test_a_server_that_was_down_is_sent_the_removal_and_not_what_happened_since() -> None:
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

    nothing: tuple[list[list[str]], list[str]] = ([[], [], []], [])
    assert open_to(HS2) == nothing
    synapse.ask(HS2, ROOM, told.removal)
    # The state at an event consists of older ones, wherever in the room they lie.
    assert open_to(HS2) == ([near, near, near], [told.settings, told.joined, *near])
    assert open_to(HS3) == nothing
    synapse.now.now_ms += removals.GRANT_MS
    assert open_to(HS2) == nothing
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
