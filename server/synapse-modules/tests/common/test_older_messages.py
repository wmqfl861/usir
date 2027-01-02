# SPDX-License-Identifier: AGPL-3.0-only
"""Paging back while older messages are being written (``common/older_messages.py``, issue
#1423). ``history`` says what of this is Synapse's own; a test has the messages written one by
one."""

from __future__ import annotations

import inspect
import random
from types import SimpleNamespace
from typing import Any

import pytest
import synapse.server  # before its handlers, which import one another in a circle
from synapse.handlers.federation import FederationHandler
from synapse.handlers.federation_event import FederationEventHandler
from synapse.handlers.pagination import PaginationHandler
from synapse.handlers.sync import SyncHandler
from synapse.storage.databases.main.stream import StreamWorkerStore
from synapse.types import RoomStreamToken
from twisted.internet import defer

from tests.common.history import LAST, OTHER, ROOM, THERE, Server, done, down, names, to_an_end
from tests.common.test_missed_messages import a_room, before
from usir_synapse.common.older_messages import AGAIN_S, PATIENCE_S, SERVERS, OlderMessages

__all__ = ["to_an_end"]

#: How many messages this server lacks of the room.
OLDER = 20


def a_server(*, repaired: bool = True) -> Server:
    """It has the ten latest messages of a room, and another server the twenty before them."""
    server = Server(repaired=repaired)
    server.talk("m", 20, here=False)
    server.talk("m", 30, "m20", first=21)
    server.step_by_step = True
    return server


def page(server: Server, start: int, limit: int) -> defer.Deferred[Any]:
    """A phone asks for the page that ends with the message ``start``."""
    return server.ask(RoomStreamToken(topological=start, stream=LAST), limit)


def got(answer: defer.Deferred[Any]) -> list[str] | None:
    """The messages of a page that has come; None as long as it has not."""
    return names(done(answer)) if answer.called else None


def test_two_that_ask_at_once_both_get_everything() -> None:
    server = a_server()
    server.state = defer.Deferred()
    first, second = page(server, 30, 100), page(server, 30, 100)
    server.goes_on("state")
    server.write(OLDER)
    assert got(first) == got(second) == down("m", 30)


def test_without_the_repair_the_second_goes_without() -> None:
    """If this fails after an upgrade, Synapse does it by itself: take the repair out."""
    server = a_server(repaired=False)
    first, second = page(server, 30, 100), page(server, 30, 100)
    server.write(OLDER)
    assert got(first) == down("m", 30)
    assert got(second) == down("m", 30, 21)
    # And who asks in the middle for a page that is full gets what is there: Synapse does not
    # see the gap between the page before and this one.
    server = a_server(repaired=False)
    page(server, 30, 100)
    server.write(7)
    assert got(page(server, 20, 5)) == down("m", 7, 3)


@pytest.mark.parametrize("written", range(OLDER))
@pytest.mark.parametrize(("start", "limit"), [(20, 5), (22, 5), (30, 100)])
def test_a_page_never_has_half_of_a_round(written: int, start: int, limit: int) -> None:
    server = a_server()
    first = page(server, 30, 100)
    server.write(written)
    second = page(server, start, limit)
    if (start, written) != (20, 0):
        assert got(second) is None  # it waits
    server.write(OLDER - written)
    assert got(first) == down("m", 30)
    assert got(second) == down("m", start, max(1, start - limit + 1))


def test_an_empty_page_is_not_the_beginning_of_the_room() -> None:
    """The phone has everything that was here; its next page has nothing at first."""
    server = a_server()
    first = done(page(server, 30, 10))
    assert names(first) == down("m", 30, 21)
    second = server.ask(first.end_token.room_key, 5)
    server.write(OLDER)
    assert got(second) == down("m", 20, 16)
    assert done(second).end_token is not None


def test_a_page_that_was_being_read_when_a_round_began_is_read_again() -> None:
    server = a_server()
    server.database = defer.Deferred()
    reading = server.go(
        server.store.paginate_room_events_by_topological_ordering(
            room_id=ROOM, from_key=RoomStreamToken(topological=30, stream=LAST), limit=100
        )
    )
    server.go(server.federation.maybe_backfill(ROOM, 30, 100))
    server.write()
    server.goes_on("database")
    assert not reading.called
    server.write(OLDER - 1)
    events, _, _ = done(reading)
    assert [event.event_id for event in events] == down("m", 30)
    assert server.reads == 2


def test_nobody_waits_before_the_first_message_is_written() -> None:
    """The other server may take long to say what the state of the room was there."""
    server = a_server()
    server.state = defer.Deferred()
    first = page(server, 30, 100)
    assert got(page(server, 30, 5)) == down("m", 30, 26)
    server.goes_on("state")
    assert got(page(server, 30, 5)) is None
    server.write(OLDER)
    assert got(first) == down("m", 30)


def test_pages_of_other_rooms_do_not_wait() -> None:
    server = Server()
    server.say("other", room_id=OTHER)
    server.talk("m", 20, here=False)
    server.talk("m", 30, "m20", first=21)
    server.step_by_step = True
    page(server, 30, 100)
    server.write(3)
    assert got(page(server, 30, 5)) is None
    other = server.ask(RoomStreamToken(stream=server.now()), 5, room_id=OTHER)
    assert got(other) == ["other"]


def test_a_round_that_takes_too_long_holds_nobody_up_forever() -> None:
    server = a_server()
    page(server, 30, 100)
    server.write(3)
    second = page(server, 30, 5)
    server.reactor.advance(PATIENCE_S - 0.1)
    assert got(second) is None
    server.reactor.advance(0.2)
    assert got(second) == down("m", 30, 26)


def test_a_round_that_breaks_off_lets_the_others_go_on() -> None:
    server = a_server()
    server.others = {THERE: set(), "hs3.usir.test": set()}
    first = page(server, 30, 100)
    server.write(3)
    second = page(server, 30, 5)
    assert server.writing is not None
    (_, broken), server.writing = server.writing, None
    broken.errback(RuntimeError("the database went away"))
    assert got(second) == down("m", 30, 26)
    server.write(OLDER - 3)  # Synapse goes on with the next server
    assert got(first) == down("m", 30)
    assert server.older_messages._rooms == {}


def test_one_message_that_comes_by_itself_counts_as_well() -> None:
    """Synapse tries again in the background to write those that it could not write before."""
    server = a_server()
    server.away = {THERE}
    waiting = server.go(server.federation.maybe_backfill(ROOM, 30, 100))
    assert done(waiting) is False
    late = server.all["m20"]
    server.go(server.events._run_push_actions_and_persist_event(late, None, True))
    second = page(server, 30, 100)
    assert got(second) is None
    server.write()
    assert got(second) == down("m", 30, 20)


def test_new_messages_hold_nobody_up() -> None:
    server = a_server()
    server.talk("m", 33, "m30", first=31, here=False)
    new = [server.all["m31"], server.all["m32"]]
    server.go(server.events._process_pulled_events("hs1.usir.test", new, backfilled=False))
    assert server.older_messages._rooms == {}
    server.write()
    assert got(page(server, 31, 5)) == down("m", 31, 27)
    server.write()
    server.go(server.events._run_push_actions_and_persist_event(server.all["m33"], None))
    assert got(page(server, 32, 5)) == down("m", 32, 28)
    server.go(server.events._process_pulled_events("hs1.usir.test", [], backfilled=True))
    assert server.older_messages._rooms == {}


#: One that was cut off for a while: it has the messages from ``m16`` on, and by itself the one
#: before them, so that it cannot tell the state of the room there.
CUT_OFF = {f"m{n}" for n in range(1, 15)}
#: One where somebody came in later.
NEWER = {f"m{n}" for n in range(1, 31)}


@pytest.mark.parametrize("limit", [1, 7, 100])
@pytest.mark.parametrize("lacks", [CUT_OFF, NEWER])
def test_what_one_server_lacks_comes_from_the_next(lacks: set[str], limit: int) -> None:
    server = Server()
    server.talk("m", 30, server.talk("m", 20, here=False), first=21)
    server.others = {"hs3.usir.test": lacks, THERE: set()}
    assert server.everything(limit) == down("m", 30)


def test_without_the_repair_the_next_one_is_not_asked() -> None:
    """If this fails after an upgrade, Synapse does it by itself: take ``_ask_one`` out."""
    for lacks, last in ((CUT_OFF, 16), (NEWER, 21)):
        server = Server(repaired=False)
        server.talk("m", 30, server.talk("m", 20, here=False), first=21)
        server.others = {"hs3.usir.test": lacks, THERE: set()}
        assert server.everything(7) == down("m", 30, last)
        assert {asked for asked, _ in server.asked} == {"hs3.usir.test"}


def beginning(others: int) -> tuple[Server, list[str]]:
    """Nobody has more than the ten latest messages, and there are so many other servers; these."""
    server = Server()
    server.talk("m", 30, server.talk("m", 20, here=False), first=21)
    server.others = {f"s{n}.usir.test": NEWER for n in range(others)}
    return server, [*server.others]


def test_what_nobody_has_is_not_looked_for_everywhere() -> None:
    """Everybody who opens the room asks for it, wherever its messages are deleted after a
    while."""
    server, others = beginning(SERVERS + 3)
    for _ in range(3):
        assert server.everything(100) == down("m", 30, 21)
    assert [asked for asked, _ in server.asked] == others[:SERVERS]
    server.reactor.advance(AGAIN_S - 1)
    assert server.everything(100) == down("m", 30, 21)
    assert len(server.asked) == SERVERS
    server.reactor.advance(1)
    assert server.everything(100) == down("m", 30, 21)
    assert [asked for asked, _ in server.asked] == others[:SERVERS] * 2


def test_if_there_are_few_each_is_asked_once() -> None:
    server, others = beginning(SERVERS - 1)
    for _ in range(3):
        assert server.everything(100) == down("m", 30, 21)
    assert [asked for asked, _ in server.asked] == others


def test_who_could_not_be_reached_is_asked_again() -> None:
    server, others = beginning(1)
    server.others[THERE] = set()
    server.away = {THERE}
    for _ in range(2):  # the second page is empty each time
        assert server.everything(100) == down("m", 30, 21)
    assert [asked for asked, _ in server.asked] == [*others, *[THERE] * 4]
    server.away = set()
    assert server.everything(100) == down("m", 30)


def test_who_lacks_the_beginning_is_asked_for_what_is_missing_later() -> None:
    server, _ = beginning(SERVERS)
    assert server.everything(100) == down("m", 30, 21)
    server.get(server.talk("late", 5, "m30", here=False))
    assert server.everything(100) == down("late", 5) + down("m", 30, 21)


def test_what_is_known_of_the_others_does_not_pile_up() -> None:
    server, _ = beginning(2)
    server.everything(100)
    assert list(server.older_messages._lacking) == ["m20"]
    server.reactor.advance(AGAIN_S)
    server.older_messages._who_lacks("x")
    assert list(server.older_messages._lacking) == ["x"]


@pytest.mark.parametrize("seed", range(30))
def test_all_get_everything_whoever_asks_and_when(seed: int) -> None:
    """Several phones page back at once, while the messages are written one by one, and other
    things take their time."""
    two, everything = a_room(seed)
    server, chance = two.server, two.chance
    server.step_by_step = True
    phones = [Phone(server, everything, *chance.choice(two.syncs), chance) for _ in range(3)]
    for _ in range(100_000):
        if not any(phone.asks for phone in phones):
            break
        ready: list[Any] = [phone.go_on for phone in phones if phone.asks]
        if server.writing:
            ready += [server.write] * 3
        if chance.random() < 0.1:
            server.database = server.database or defer.Deferred()
            server.state = server.state or defer.Deferred()
        if chance.random() < 0.3:
            ready += [lambda: server.goes_on("database"), lambda: server.goes_on("state")]
        chance.choice(ready)()
        server.reactor.advance(0)
    for phone in phones:
        assert sorted(phone.got) == sorted(phone.wants)


class Phone:
    def __init__(
        self, server: Server, everything: set[str], to: int, had: set[str], chance: random.Random
    ) -> None:
        self.server, self.to = server, to
        self.wants = everything - before(server, had)
        self.got: list[str] = []
        self.limit = chance.choice([1, 2, 5, 20, 100] if len(everything) < 100 else [20, 100])
        self.start = RoomStreamToken(stream=server.now())
        self.answer: defer.Deferred[Any] | None = None
        self.asks = True

    def go_on(self) -> None:
        if self.answer is None:
            self.answer = self.server.ask(self.start, self.limit, to=self.to)
        elif self.answer.called:
            answer, self.answer = done(self.answer), None
            self.got += names(answer)
            if answer.end_token is None or answer.end_token.room_key == self.start:
                self.asks = False
            else:
                self.start = answer.end_token.room_key


def test_a_sync_token_in_backfilled_history_becomes_a_place_in_the_room() -> None:
    """A sync hands the phone a place in the stream (``prev_batch``). Where it is below zero, the
    history there was got from other servers, whose place in the stream is not its place in the
    room, so going back from it by the stream skips messages (issue #1423, found by the nightly
    check). The repair turns such a token into the room's order (topological) at the same
    boundary, so a phone that still holds the old place reads right. A place at or above zero, one
    already by depth, or one with no event just above it, is left as it is."""
    server = Server()
    server.talk("m", 20, here=False)  # m1..m20 only on the other server
    server.talk("m", 30, "m20", first=21)  # m21..m30 here, live (stream above zero)
    assert server.everything(100) == down("m", 30)  # paging back gets m1..m20 (below zero)
    ((stream, depth),) = server.connection.execute(
        "SELECT stream_ordering, topological_ordering FROM events WHERE event_id = 'm15'"
    ).fetchall()
    assert stream < 0  # m15 was got from the other server
    anchor = server.older_messages._anchor

    def anchored(key: RoomStreamToken) -> RoomStreamToken:
        return done(server.go(anchor({"from_key": key, "room_id": ROOM})))["from_key"]

    # A sync whose earliest kept event is m15 hands the token one below m15's stream.
    assert anchored(RoomStreamToken(stream=stream - 1)) == RoomStreamToken(
        topological=depth, stream=stream - 1
    )
    # Left as it is: above zero, already by depth, and below zero with no event just above.
    for same in (
        RoomStreamToken(stream=5),
        RoomStreamToken(topological=depth, stream=stream - 1),
        RoomStreamToken(stream=-99999),
    ):
        assert anchored(same) == same


def test_install_is_a_safe_no_op_without_a_real_homeserver() -> None:
    OlderMessages(SimpleNamespace(api=SimpleNamespace())).install()  # type: ignore[arg-type]
    # Test doubles of other packages: without the handlers, and with one that lacks the methods.
    handlers = {"get_federation_event_handler": object, "get_federation_handler": object}
    for hs in (SimpleNamespace(), SimpleNamespace(**handlers)):
        OlderMessages(SimpleNamespace(api=SimpleNamespace(_hs=hs))).install()  # type: ignore[arg-type]


def test_synapse_still_has_what_the_repair_reaches_into() -> None:
    """If this fails after an upgrade, look at whether common/older_messages.py still fits."""

    def parameters(method: Any) -> list[str]:
        return list(inspect.signature(method).parameters)[1:]

    ask = FederationEventHandler.backfill
    take_all = FederationEventHandler._process_pulled_events
    write = FederationEventHandler._run_push_actions_and_persist_event
    assert parameters(ask) == ["dest", "room_id", "limit", "extremities"]
    assert parameters(take_all) == ["origin", "events", "backfilled"]
    assert parameters(write) == ["event", "context", "backfilled"]
    assert parameters(FederationHandler.maybe_backfill)[:2] == ["room_id", "current_depth"]
    read = inspect.signature(StreamWorkerStore.paginate_room_events_by_topological_ordering)
    assert all(
        parameter.kind is inspect.Parameter.KEYWORD_ONLY
        for name, parameter in read.parameters.items()
        if name != "self"
    )
    for method in ("get_clock", "get_datastores", "get_pagination_handler", "get_sync_handler"):
        assert hasattr(synapse.server.HomeServer, method), method
    # Where a round begins, and where each of its messages is written.
    assert "self._process_pulled_events(" in inspect.getsource(FederationEventHandler.backfill)
    wrote = "self._run_push_actions_and_persist_event(event, context, backfilled)"
    assert wrote in inspect.getsource(FederationEventHandler._process_received_pdu)
    # What asks for a page: it reads, asks others, and reads again.
    answer = inspect.getsource(PaginationHandler.get_messages)
    assert answer.count("self.store.paginate_room_events_by_topological_ordering(") == 2
    assert "did_backfill = await self.hs.get_federation_handler().maybe_backfill(" in answer
    # What a sync says of a room, and to whom the room is new.
    assert parameters(SyncHandler._load_filtered_recents) == [
        "room_id",
        "sync_result_builder",
        "sync_config",
        "upto_token",
        "since_token",
        "potential_recents",
        "newly_joined_room",
    ]
