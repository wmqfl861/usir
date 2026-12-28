# SPDX-License-Identifier: AGPL-3.0-only
"""Paging back while older messages are being written (``common/older_messages.py``, issue
#1423). Synapse's own ``get_messages`` runs here, over a room of which this server has the
latest messages and another one all. A test has the messages written one by one."""

from __future__ import annotations

import inspect
from collections.abc import Awaitable, Collection
from types import SimpleNamespace
from typing import Any

import pytest
import synapse.server  # before its handlers, which import one another in a circle
from synapse.api.constants import Direction
from synapse.handlers.federation import FederationHandler
from synapse.handlers.federation_event import FederationEventHandler
from synapse.handlers.pagination import PaginationHandler
from synapse.logging.context import make_deferred_yieldable
from synapse.storage.databases.main.stream import StreamWorkerStore
from synapse.streams.config import PaginationConfig
from synapse.types import RoomStreamToken, StreamKeyType, StreamToken, create_requester
from synapse.util.async_helpers import Linearizer
from synapse.util.clock import Clock
from twisted.internet import defer, task

from usir_synapse.common.older_messages import PATIENCE_S, OlderMessages

ROOM, OTHER = "!channel:hs1.usir.test", "!other:hs1.usir.test"
#: What this server has at first, and what it gets when somebody scrolls back.
HERE, OLDER = range(21, 31), range(1, 21)


def message(depth: int, room_id: str = ROOM) -> Any:
    return SimpleNamespace(event_id=f"${depth}", depth=depth, room_id=room_id)


class Server:
    """The parts of a server that the paging goes through, as ``hs``."""

    def __init__(self, *, repaired: bool = True) -> None:
        self.reactor = task.Clock()
        self.clock = Clock(self.reactor, server_name="hs2.usir.test")  # type: ignore[arg-type]
        self.here = {ROOM: set(HERE), OTHER: set(HERE)}
        self.elsewhere = {ROOM: set(OLDER), OTHER: set()}
        #: The message that is about to be written, and what lets it go on.
        self.writing: tuple[int, defer.Deferred[None]] | None = None
        #: What takes time if a test says so: asking the other server for the state of the room
        #: before the first message, and reading a page.
        self.state: defer.Deferred[None] | None = None
        self.database: defer.Deferred[None] | None = None
        self.reads = 0
        self.federation = SimpleNamespace(maybe_backfill=self._maybe_backfill)
        self.events = SimpleNamespace(
            _process_pulled_events=self._process_pulled_events,
            _run_push_actions_and_persist_event=self._run_push_actions_and_persist_event,
        )
        self.store = SimpleNamespace(paginate_room_events_by_topological_ordering=self._paginate)
        self._one_at_a_time = Linearizer(name="rounds", clock=self.clock)
        self.paging = SimpleNamespace(
            hs=self,
            store=self.store,
            auth=SimpleNamespace(is_server_admin=self._yes),
            _relations_handler=SimpleNamespace(get_bundled_aggregations=self._nothing),
        )
        self.older_messages = OlderMessages(SimpleNamespace(api=SimpleNamespace(_hs=self)))  # type: ignore[arg-type]
        if repaired:
            self.older_messages.install()

    def get_clock(self) -> Clock:
        return self.clock

    def get_datastores(self) -> Any:
        return SimpleNamespace(main=self.store)

    def get_federation_handler(self) -> Any:
        return self.federation

    def get_federation_event_handler(self) -> Any:
        return self.events

    def run_as_background_process(self, _name: str, func: Any, *args: Any, **kwargs: Any) -> None:
        defer.ensureDeferred(func(*args, **kwargs))

    async def _yes(self, _requester: Any) -> bool:
        return True

    async def _nothing(self, _events: Any, _user_id: str) -> dict[str, Any]:
        return {}

    # -- as Synapse does it ------------------------------------------------------

    async def _maybe_backfill(
        self, room_id: str, current_depth: int, limit: int, record_time: bool = True
    ) -> bool:
        async with self._one_at_a_time.queue(room_id):
            missing = self.elsewhere[room_id] - self.here[room_id]
            if not missing or current_depth - 2 * limit > max(missing):
                return False
            events = [message(depth, room_id) for depth in missing]
            await self.events._process_pulled_events("hs1.usir.test", events, backfilled=True)
            return True

    async def _process_pulled_events(
        self, _origin: str, events: Collection[Any], backfilled: bool
    ) -> None:
        if self.state is not None:
            await make_deferred_yieldable(self.state)
        for event in sorted(events, key=lambda event: event.depth):
            await self.events._run_push_actions_and_persist_event(event, None, backfilled)

    async def _run_push_actions_and_persist_event(
        self, event: Any, _context: Any, backfilled: bool = False
    ) -> None:
        assert self.writing is None
        self.writing = (event.depth, defer.Deferred())
        await make_deferred_yieldable(self.writing[1])
        self.here[event.room_id].add(event.depth)

    async def _paginate(
        self,
        *,
        room_id: str,
        from_key: RoomStreamToken,
        to_key: RoomStreamToken | None = None,
        direction: Direction = Direction.BACKWARDS,
        limit: int = 0,
        event_filter: Any = None,
    ) -> tuple[list[Any], RoomStreamToken, bool]:
        assert from_key.topological is not None
        self.reads += 1
        found = sorted((d for d in self.here[room_id] if d <= from_key.topological), reverse=True)
        if self.database is not None:
            await make_deferred_yieldable(self.database)
        page = found[:limit]
        end = RoomStreamToken(topological=page[-1] - 1, stream=0) if page else from_key
        return [message(depth, room_id) for depth in page], end, len(found) > limit

    # -- what a test does --------------------------------------------------------

    def write(self, messages: int = 1) -> None:
        """Lets the next messages of a round be written."""
        for _ in range(messages):
            assert self.writing is not None
            (_, written), self.writing = self.writing, None
            written.callback(None)
            self.reactor.advance(0)

    def go(self, awaitable: Awaitable[Any]) -> defer.Deferred[Any]:
        return defer.ensureDeferred(awaitable)  # type: ignore[arg-type]

    def page(self, start: int, limit: int, room_id: str = ROOM) -> defer.Deferred[Any]:
        """A phone asks for the page that ends with the message ``start``."""
        token = StreamToken.START.copy_and_replace(
            StreamKeyType.ROOM, RoomStreamToken(topological=start, stream=0)
        )
        asked = PaginationConfig(token, None, Direction.BACKWARDS, limit)
        who = create_requester("@ben:hs2.usir.test")
        return self.go(
            PaginationHandler.get_messages(
                self.paging,  # type: ignore[arg-type]
                who,
                room_id,
                asked,
                use_admin_priviledge=True,
            )
        )


def depths(answer: defer.Deferred[Any]) -> list[int] | None:
    """The messages of a page that has come; None as long as it has not."""
    if not answer.called:
        return None
    result = answer.result
    return [filtered.event.depth for filtered in result.messages_chunk]


def down(start: int, end: int) -> list[int]:
    return list(range(start, end - 1, -1))


def test_two_that_ask_at_once_both_get_everything() -> None:
    server = Server()
    server.state = defer.Deferred()
    first, second = server.page(30, 100), server.page(30, 100)
    server.state.callback(None)
    server.write(len(OLDER))
    assert depths(first) == depths(second) == down(30, 1)


def test_without_the_repair_the_second_goes_without() -> None:
    """If this fails after an upgrade, Synapse does it by itself: take the repair out."""
    server = Server(repaired=False)
    first, second = server.page(30, 100), server.page(30, 100)
    server.write(len(OLDER))
    assert depths(first) == down(30, 1)
    assert depths(second) == down(30, 21)
    # And who asks in the middle for a page that is full gets what is there: Synapse does not
    # see the gap between the page before and this one.
    server = Server(repaired=False)
    server.page(30, 100)
    server.write(7)
    assert depths(server.page(20, 5)) == down(7, 3)


@pytest.mark.parametrize("written", range(len(OLDER)))
@pytest.mark.parametrize(("start", "limit"), [(20, 5), (22, 5), (30, 100)])
def test_a_page_never_has_half_of_a_round(written: int, start: int, limit: int) -> None:
    server = Server()
    first = server.page(30, 100)
    server.write(written)
    second = server.page(start, limit)
    if (start, written) != (20, 0):
        assert depths(second) is None  # it waits
    server.write(len(OLDER) - written)
    assert depths(first) == down(30, 1)
    assert depths(second) == down(start, max(1, start - limit + 1))


def test_an_empty_page_is_not_the_beginning_of_the_room() -> None:
    """The phone has everything that was here; its next page has nothing at first."""
    server = Server()
    server.state = defer.Deferred()
    server.page(30, 100)
    second = server.page(20, 5)
    server.state.callback(None)
    server.write(len(OLDER))
    assert depths(second) == down(20, 16)
    assert second.result.end_token is not None


def test_a_page_that_was_being_read_when_a_round_began_is_read_again() -> None:
    server = Server()
    server.database = defer.Deferred()
    reading = server.go(
        server.store.paginate_room_events_by_topological_ordering(
            room_id=ROOM, from_key=RoomStreamToken(topological=30, stream=0), limit=100
        )
    )
    server.go(server.federation.maybe_backfill(ROOM, 30, 100))
    server.write()
    database, server.database = server.database, None
    database.callback(None)
    assert not reading.called
    server.write(len(OLDER) - 1)
    page, _, _ = reading.result
    assert [event.depth for event in page] == down(30, 1)
    assert server.reads == 2


def test_nobody_waits_before_the_first_message_is_written() -> None:
    """The other server may take long to say what the state of the room was there."""
    server = Server()
    server.state = defer.Deferred()
    first = server.page(30, 100)
    assert depths(server.page(30, 5)) == down(30, 26)
    server.state.callback(None)
    assert depths(server.page(30, 5)) is None
    server.write(len(OLDER))
    assert depths(first) == down(30, 1)


def test_pages_of_other_rooms_do_not_wait() -> None:
    server = Server()
    server.page(30, 100)
    server.write(3)
    assert depths(server.page(30, 5)) is None
    assert depths(server.page(30, 5, OTHER)) == down(30, 26)


def test_a_round_that_takes_too_long_holds_nobody_up_forever() -> None:
    server = Server()
    server.page(30, 100)
    server.write(3)
    second = server.page(30, 5)
    server.reactor.advance(PATIENCE_S - 0.1)
    assert depths(second) is None
    server.reactor.advance(0.2)
    assert depths(second) == down(30, 26)


def test_a_round_that_breaks_off_lets_the_others_go_on() -> None:
    server = Server()
    first = server.page(30, 100)
    server.write(3)
    second = server.page(30, 5)
    assert server.writing is not None
    (_, broken), server.writing = server.writing, None
    broken.errback(RuntimeError("the database went away"))
    assert first.result.check(RuntimeError)
    first.addErrback(lambda _: None)
    assert depths(second) == down(30, 26)
    assert server.older_messages._rooms == {}


def test_one_message_that_comes_by_itself_counts_as_well() -> None:
    """Synapse tries again in the background to write those that it could not write before."""
    server = Server()
    server.elsewhere[ROOM] = set()
    waiting = server.go(server.federation.maybe_backfill(ROOM, 30, 100))
    assert waiting.result is False  # there is nothing to get
    server.go(server.events._run_push_actions_and_persist_event(message(20), None, True))
    page = server.page(30, 100)
    assert depths(page) is None
    server.write()
    assert depths(page) == down(30, 20)


def test_new_messages_hold_nobody_up() -> None:
    server = Server()
    new = [message(31), message(32)]
    server.go(server.events._process_pulled_events("hs1.usir.test", new, backfilled=False))
    server.write()
    assert depths(server.page(31, 5)) == down(31, 27)
    server.write()
    server.go(server.events._run_push_actions_and_persist_event(message(33), None))
    assert depths(server.page(32, 5)) == down(32, 28)
    server.go(server.events._process_pulled_events("hs1.usir.test", [], backfilled=True))
    assert server.older_messages._rooms == {}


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

    take_all = FederationEventHandler._process_pulled_events
    write = FederationEventHandler._run_push_actions_and_persist_event
    assert parameters(take_all) == ["origin", "events", "backfilled"]
    assert parameters(write) == ["event", "context", "backfilled"]
    assert parameters(FederationHandler.maybe_backfill)[0] == "room_id"
    read = inspect.signature(StreamWorkerStore.paginate_room_events_by_topological_ordering)
    assert read.parameters["room_id"].kind is inspect.Parameter.KEYWORD_ONLY
    for method in ("get_clock", "get_datastores"):
        assert hasattr(synapse.server.HomeServer, method), method
    # Where a round begins, and where each of its messages is written.
    assert "self._process_pulled_events(" in inspect.getsource(FederationEventHandler.backfill)
    wrote = "self._run_push_actions_and_persist_event(event, context, backfilled)"
    assert wrote in inspect.getsource(FederationEventHandler._process_received_pdu)
