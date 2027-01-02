# SPDX-License-Identifier: AGPL-3.0-only
"""A server that has only a part of a room, and another one that has all of it: for the tests of
paging back (``older_messages``, ``missed_messages``).

The database has the tables of Synapse 1.167.1. Synapse's own functions write down there what a
message names as before it, and what of that is missing, read the pages, and ask the others one
after the other for what is missing; its own ``get_messages`` answers the phone, and its own
``_load_filtered_recents`` puts together what a sync says of a room. The messages, and the other
servers, are stand-ins.
"""

from __future__ import annotations

import sqlite3
from collections.abc import Awaitable, Collection, Iterable, Iterator
from pathlib import Path
from types import MethodType, SimpleNamespace
from typing import Any
from unittest import mock

import pytest
import synapse.server  # before its handlers, which import one another in a circle
import synapse.storage.schema
from synapse.api.constants import Direction
from synapse.api.errors import RequestSendFailed
from synapse.api.filtering import Filter
from synapse.events.utils import FilteredEvent
from synapse.handlers.federation import FederationHandler
from synapse.handlers.pagination import PaginationHandler
from synapse.handlers.sync import SyncHandler
from synapse.logging.context import make_deferred_yieldable
from synapse.storage.database import DatabasePool, LoggingTransaction
from synapse.storage.databases.main.event_federation import EventFederationWorkerStore
from synapse.storage.databases.main.events import PersistEventsStore
from synapse.storage.databases.main.stream import StreamWorkerStore
from synapse.storage.engines.sqlite import Sqlite3Engine
from synapse.streams.config import PaginationConfig
from synapse.types import RoomStreamToken, StreamKeyType, StreamToken, create_requester
from synapse.util.async_helpers import Linearizer
from synapse.util.clock import Clock
from twisted.internet import defer, task

from usir_synapse.common.older_messages import OlderMessages

assert synapse.server
HERE, THERE = "hs2.usir.test", "hs1.usir.test"
ROOM, OTHER = "!channel:hs1.usir.test", "!other:hs1.usir.test"
SCHEMA = Path(synapse.storage.schema.__file__).parent / "main"
TABLES = (
    "full_schemas/72/full.sql.sqlite",
    "delta/73/01event_failed_pull_attempts.sql",
    "delta/82/05gaps.sql",
)
LAST = 2**63 - 1
MESSAGE, INVITATION, NAME = "m.room.message", "m.room.member", "m.room.name"
#: Whose phone asks.
BEN = create_requester(f"@ben:{HERE}")


class Message:
    def __init__(self, name: str, depth: int, before: Iterable[str], room_id: str) -> None:
        self.event_id, self.depth, self.room_id = name, depth, room_id
        self.before = tuple(before)
        self.type, self.sender = MESSAGE, f"@ann:{THERE}"
        self.outlier = False
        self.internal_metadata = SimpleNamespace(stream_ordering=0, is_outlier=lambda: self.outlier)

    def prev_event_ids(self) -> tuple[str, ...]:
        return self.before

    def is_state(self) -> bool:
        return False  # nobody is asked here who may see it

    def get(self, key: str, default: Any = None) -> Any:
        return {"type": self.type, "room_id": self.room_id, "content": {}}.get(key, default)


_running: list[Server] = []


@pytest.fixture(autouse=True)
def to_an_end() -> Iterator[None]:
    """What a test leaves waiting goes on when it is over, so that nothing breaks off."""
    yield
    while _running:
        _running.pop().stop()


class Server:
    """The parts of a server that paging back goes through, as ``hs``."""

    config = SimpleNamespace(
        experimental=SimpleNamespace(msc3773_enabled=False, msc3874_enabled=False)
    )

    def __init__(self, *, repaired: bool = True, batch: int = 100, turned: bool = False) -> None:
        _running.append(self)
        self.reactor = task.Clock()
        self.clock = Clock(self.reactor, server_name=HERE)  # type: ignore[arg-type]
        #: All messages, also those that only the other server has.
        self.all: dict[str, Message] = {}
        #: Those here, and those of them that Synapse leaves out of a page, since it has rejected
        #: them. (Here they keep what was before them all the same, and others are asked for it.)
        self.here: set[str] = set()
        self.rejected: set[str] = set()
        #: The other servers, in the order in which they are asked, each with those of the
        #: messages that it lacks itself.
        self.others: dict[str, set[str]] = {THERE: set()}
        #: How many they give at once, and those that cannot be reached.
        self.batch = batch
        self.away: set[str] = set()
        #: Which of them was asked for what, each time.
        self.asked: list[tuple[str, list[str]]] = []
        #: What takes time if a test says so: asking the other server for the state of the room
        #: before the first message, reading a page, and writing: the message that is about to be
        #: written, and what lets it go on.
        self.state: defer.Deferred[None] | None = None
        self.database: defer.Deferred[None] | None = None
        self.step_by_step = False
        self.writing: tuple[Message, defer.Deferred[None]] | None = None
        self.reads = 0
        self._new, self._old = 0, 0
        self._prepare_database()
        if turned:  # rows for which a query names no order come the other way round
            self.connection.execute("PRAGMA reverse_unordered_selects = ON")

        self.events = SimpleNamespace(
            backfill=self._backfill,
            _process_pulled_events=self._process_pulled_events,
            _run_push_actions_and_persist_event=self._run_push_actions_and_persist_event,
        )
        self.store = SimpleNamespace(
            clock=self.clock,
            database_engine=self._pool.engine,
            db_pool=self._pool,
            get_current_topological_token=self._depth_after,
            get_events=self._nothing,
            get_events_as_list=self._get_events_as_list,
            have_events_in_timeline=self._have_events_in_timeline,
            paginate_room_events_by_topological_ordering=self._paginate,
            paginate_room_events_by_stream_ordering=None,  # for a room that is not new
        )
        self.store._paginate_room_events_by_topological_ordering_txn = MethodType(
            StreamWorkerStore._paginate_room_events_by_topological_ordering_txn, self.store
        )
        for name in ("get_backfill_points_in_room", "get_successor_events"):
            theirs = getattr(EventFederationWorkerStore, name)
            setattr(self.store, name, MethodType(theirs, self.store))
        state = SimpleNamespace(
            get_current_hosts_in_room_ordered=self._hosts, get_state_ids_for_events=self._nothing
        )
        self.federation = SimpleNamespace(
            hs=self,
            server_name=HERE,
            clock=self.clock,
            store=self.store,
            is_mine_server_name=lambda name: name == HERE,
            maybe_backfill=self._maybe_backfill,
            _federation_event_handler=self.events,
            _storage_controllers=SimpleNamespace(main=self.store, state=state),
        )
        self._one_at_a_time = Linearizer(name="rounds", clock=self.clock)
        self.paging = SimpleNamespace(
            hs=self,
            store=self.store,
            auth=SimpleNamespace(is_server_admin=self._yes),
            _relations_handler=SimpleNamespace(get_bundled_aggregations=self._nothing),
        )
        self.paging.get_messages = MethodType(PaginationHandler.get_messages, self.paging)
        self.store.get_timeline_gaps = MethodType(StreamWorkerStore.get_timeline_gaps, self.store)
        self.syncing: Any = SimpleNamespace(
            clock=self.clock,
            server_name=HERE,
            store=self.store,
            _storage_controllers=None,
            _relations_handler=self.paging._relations_handler,
        )
        self.syncing._load_filtered_recents = MethodType(
            SyncHandler._load_filtered_recents, self.syncing
        )
        self.older_messages = OlderMessages(SimpleNamespace(api=SimpleNamespace(_hs=self)))  # type: ignore[arg-type]
        if repaired:
            self.older_messages.install()

    def _prepare_database(self) -> None:
        self.connection = sqlite3.connect(":memory:", isolation_level=None)
        for file in TABLES:
            self.connection.executescript((SCHEMA / file).read_text())
        pool = DatabasePool.__new__(DatabasePool)
        pool.engine = Sqlite3Engine({"args": {"database": ":memory:"}})
        pool._unsafe_to_upsert_tables = set()
        pool.runInteraction = self._run_interaction  # type: ignore[method-assign, assignment]
        self._pool = pool
        self._persisting: Any = SimpleNamespace(
            db_pool=pool,
            _instance_name="master",
            _msc4354_enabled=False,
            _store_event_state_mappings_txn=lambda _txn, _events: None,
        )
        self._persisting._update_backward_extremeties = MethodType(
            PersistEventsStore._update_backward_extremeties, self._persisting
        )

    async def _run_interaction(
        self, desc: str, func: Any, *args: Any, db_autocommit: bool = False, **kwargs: Any
    ) -> Any:
        return func(self._transaction(desc), *args, **kwargs)

    def _transaction(self, desc: str) -> LoggingTransaction:
        return LoggingTransaction(
            txn=self.connection.cursor(),
            name=desc,
            server_name=HERE,
            database_engine=self._pool.engine,
        )

    # -- as hs ---------------------------------------------------------------------

    def get_clock(self) -> Clock:
        return self.clock

    def get_datastores(self) -> Any:
        return SimpleNamespace(main=self.store)

    def get_federation_handler(self) -> Any:
        return self.federation

    def get_federation_event_handler(self) -> Any:
        return self.events

    def get_pagination_handler(self) -> Any:
        return self.paging

    def get_sync_handler(self) -> Any:
        return self.syncing

    def run_as_background_process(self, _name: str, func: Any, *args: Any, **kwargs: Any) -> None:
        defer.ensureDeferred(func(*args, **kwargs))

    async def _yes(self, _requester: Any) -> bool:
        return True

    async def _nothing(self, *_args: Any, **_kwargs: Any) -> dict[str, Any]:
        return {}

    async def _hosts(self, _room_id: str) -> list[str]:
        return [HERE, *self.others]

    async def _all(self, events: list[Message]) -> list[Message]:
        return events

    async def _visible(self, _to: Any, _user: str, events: Any, **_asked: Any) -> list[Any]:
        return [FilteredEvent(event=event, membership="join") for event in events]

    # -- as Synapse does it ----------------------------------------------------------

    async def _maybe_backfill(
        self, room_id: str, current_depth: int, limit: int, record_time: bool = True
    ) -> bool:
        async with self._one_at_a_time.queue(room_id):
            return await FederationHandler._maybe_backfill_inner(
                self.federation,  # type: ignore[arg-type]
                room_id,
                current_depth,
                limit,
                processing_start_time=None,
            )

    async def _backfill(
        self, dest: str, room_id: str, limit: int, extremities: Collection[str]
    ) -> None:
        self.asked.append((dest, [*extremities]))
        if dest in self.away:
            raise RequestSendFailed(OSError(), can_retry=False)
        if events := self._back_from(dest, extremities):
            await self.events._process_pulled_events(dest, events, backfilled=True)

    def _back_from(self, server: str, names: Iterable[str]) -> list[Message]:
        """What another server answers: these, and the latest of those before them."""
        found: list[Message] = []
        left = {name for name in names if name in self.all.keys() - self.others[server]}
        while left and len(found) < self.batch:
            latest = max((self.all[name] for name in left), key=lambda message: message.depth)
            found.append(latest)
            left.remove(latest.event_id)
            left |= {
                name for name in latest.before if name in self.all.keys() - self.others[server]
            }
        return found

    async def _process_pulled_events(
        self, origin: str, events: Collection[Message], backfilled: bool
    ) -> None:
        if self.state is not None:
            await make_deferred_yieldable(self.state)
        for event in sorted(events, key=lambda event: event.depth):
            # A server that lacks what was before an event cannot tell the state of the room there.
            if event.event_id not in self.here and not (
                {*event.before} - self.here & self.others[origin]
            ):
                await self.events._run_push_actions_and_persist_event(event, None, backfilled)

    async def _run_push_actions_and_persist_event(
        self, event: Message, _context: Any, backfilled: bool = False
    ) -> None:
        if self.step_by_step:
            assert self.writing is None
            self.writing = (event, defer.Deferred())
            await make_deferred_yieldable(self.writing[1])
        self._persist(event, backfilled)

    def _persist(self, event: Message, backfilled: bool) -> None:
        if backfilled:
            self._old -= 1
        else:
            self._new += 1
        event.internal_metadata.stream_ordering = self._old if backfilled else self._new
        txn = self._transaction("persist")
        # An invitation that came by itself: Synapse makes it one of the messages of the room.
        known = PersistEventsStore._update_outliers_txn(
            self._persisting,
            txn,
            [(event, SimpleNamespace(rejected=None, state_group=1))],  # type: ignore[list-item]
        )
        if known:
            txn.execute(
                "INSERT INTO events (event_id, room_id, type, depth, topological_ordering,"
                " stream_ordering, processed, outlier) VALUES (?, ?, ?, ?, ?, ?, TRUE, ?)",
                (
                    event.event_id,
                    event.room_id,
                    event.type,
                    event.depth,
                    event.depth,
                    event.internal_metadata.stream_ordering,
                    event.outlier,
                ),
            )
            PersistEventsStore._handle_mult_prev_events(self._persisting, txn, [event])  # type: ignore[list-item]
        if not event.outlier:
            self.here.add(event.event_id)

    async def _have_events_in_timeline(self, names: Iterable[str]) -> set[str]:
        return {*names} & self.here

    async def _get_events_as_list(
        self, names: Collection[str], get_prev_content: bool = False, redact_behaviour: Any = None
    ) -> list[Message]:
        for name in names:
            sql = "SELECT stream_ordering FROM events WHERE event_id = ?"
            ((place,),) = self.connection.execute(sql, (name,)).fetchall()
            self.all[name].internal_metadata.stream_ordering = place
        left_out = self.rejected if redact_behaviour is None else set()
        return [self.all[name] for name in names if name not in left_out]

    async def _depth_after(self, room_id: str, stream: int) -> int:
        sql = (
            "SELECT coalesce(min(depth), 0) FROM events WHERE room_id = ? AND stream_ordering >="
            " min(?, (SELECT max(stream_ordering) FROM events WHERE room_id = ?))"
        )
        ((depth,),) = self.connection.execute(sql, (room_id, stream, room_id)).fetchall()
        return int(depth)

    async def _paginate(self, **asked: Any) -> tuple[list[Any], RoomStreamToken, bool]:
        self.reads += 1
        page = await StreamWorkerStore.paginate_room_events_by_topological_ordering(
            self.store,  # type: ignore[arg-type]
            **asked,
        )
        if self.database is not None:
            await make_deferred_yieldable(self.database)
        return page

    # -- what a test does ------------------------------------------------------------

    def stop(self) -> None:
        self.step_by_step = False
        for what in ("state", "database"):
            self.goes_on(what)
        if self.writing:
            self.write()
        self.connection.close()

    def say(
        self,
        name: str,
        *before: str,
        here: bool = True,
        room_id: str = ROOM,
        kind: str = MESSAGE,
    ) -> str:
        """A new message after ``before``; not ``here`` if only the other server gets it."""
        depth = 1 + max((self.all[one].depth for one in before), default=0)
        self.all[name] = Message(name, depth, before, room_id)
        self.all[name].type = kind
        if here:
            self.get(name)
        return name

    def talk(self, name: str, last: int, *before: str, first: int = 1, here: bool = True) -> str:
        """Messages with these numbers, one after the other; the name of the last one."""
        for n in range(first, last + 1):
            before = (self.say(f"{name}{n}", *before, here=here),)
        return before[0]

    def get(self, *names: str) -> None:
        """These are sent to this server now."""
        for name in names:
            assert name not in self.here
            self._persist(self.all[name], backfilled=False)

    def invite(self, name: str, *before: str) -> str:
        """An invitation of one of this server's own people, which it is asked to sign: it has it
        then, without what was before."""
        self.say(name, *before, here=False, kind=INVITATION)
        self._persist_alone(name, backfilled=False)
        return name

    def hear_of(self, *names: str) -> None:
        """These changed the state of the room: this server gets them by themselves, with the
        state that a message comes with after a gap."""
        for name in names:
            self._persist_alone(name, backfilled=True)

    def _persist_alone(self, name: str, *, backfilled: bool) -> None:
        self.all[name].outlier = True
        self._persist(self.all[name], backfilled)
        self.all[name].outlier = False

    def now(self) -> int:
        """The place in the stream at which a sync would end now."""
        return self._new

    def write(self, messages: int = 1) -> None:
        """Lets the next messages be written (``step_by_step``)."""
        for _ in range(messages):
            assert self.writing is not None
            (_, written), self.writing = self.writing, None
            written.callback(None)
            self.reactor.advance(0)

    def goes_on(self, what: str) -> None:
        """What took its time is there: the ``state`` or the ``database``."""
        waiting = getattr(self, what)
        setattr(self, what, None)
        if waiting is not None:
            waiting.callback(None)

    def go(self, awaitable: Awaitable[Any]) -> defer.Deferred[Any]:
        return defer.ensureDeferred(awaitable)  # type: ignore[arg-type]

    def ask(
        self,
        start: RoomStreamToken,
        limit: int,
        *,
        to: int | RoomStreamToken | None = None,
        room_id: str = ROOM,
        direction: Direction = Direction.BACKWARDS,
        kind: str | None = None,
    ) -> defer.Deferred[Any]:
        """A phone asks for a page that begins at ``start``."""

        def token(key: RoomStreamToken) -> StreamToken:
            return StreamToken.START.copy_and_replace(StreamKeyType.ROOM, key)

        if isinstance(to, int):
            to = RoomStreamToken(stream=to)
        end = None if to is None else token(to)
        asked = PaginationConfig(token(start), end, direction, limit)
        only = None if kind is None else Filter(self, {"types": [kind]})  # type: ignore[arg-type]
        return self.go(self.paging.get_messages(BEN, room_id, asked, True, only, True))

    def answer(self, *args: Any, **asked: Any) -> Any:
        """What a phone gets that asks for this, if nothing else takes time."""
        answer = self.ask(*args, **asked)
        for _ in range(10):  # what goes on in the background lets it wait for a moment
            self.reactor.advance(0)
        return done(answer)

    def sync(
        self, limit: int, *, joined: bool = True, since: int | None = None
    ) -> tuple[list[str], bool]:
        """What a sync says now of the room: the messages, the latest first, and whether there are
        more before them. The user has just ``joined``, or else the phone is new. Or the last sync
        ended at the place ``since`` in the stream, and the user has left and come back after that,
        or else stayed in the room."""

        def token(stream: int) -> StreamToken:
            key = RoomStreamToken(stream=stream)
            return StreamToken.START.copy_and_replace(StreamKeyType.ROOM, key)

        recent, before = None, (now := token(self.now()))
        if since is not None:
            came = {
                event.internal_metadata.stream_ordering: event
                for event in (self.all[name] for name in self.here - self.rejected)
            }
            latest = sorted(place for place in came if place > since)[-limit - 1 :]
            recent = [came[place] for place in latest]
            before = token(latest[0] - 1 if latest else since)
        wants = SimpleNamespace(
            timeline_limit=lambda: limit,
            blocks_all_room_timeline=lambda: False,
            filter_room_timeline=self._all,
        )
        with mock.patch(
            "synapse.handlers.sync.filter_and_transform_events_for_client", self._visible
        ):
            batch = done(
                self.go(
                    self.syncing._load_filtered_recents(
                        ROOM,
                        SimpleNamespace(now_token=now),
                        SimpleNamespace(filter_collection=wants, user=BEN.user),
                        upto_token=before,
                        since_token=None if joined or since is None else token(since),
                        potential_recents=recent,
                        newly_joined_room=joined,
                    )
                )
            )
        return [filtered.event.event_id for filtered in reversed(batch.events)], batch.limited

    def pages(
        self, limit: int, *, start: int | None = None, most: int = 1000, **asked: Any
    ) -> list[Any]:
        """All pages, one after the other, as a phone asks for them that has got a sync which
        began at ``to`` and leaves out what was before ``start``."""
        key = RoomStreamToken(stream=self.now() if start is None else start)
        pages: list[list[str]] = []
        while len(pages) < most:
            answer = self.answer(key, limit, **asked)
            pages.append(names(answer))
            assert len(pages[-1]) <= limit
            if answer.end_token is None or answer.end_token.room_key == key:
                return pages
            key = answer.end_token.room_key
        return pages

    def everything(self, limit: int, **asked: Any) -> list[str]:
        return [name for page in self.pages(limit, **asked) for name in page]


def done(answer: defer.Deferred[Any]) -> Any:
    assert answer.called
    if isinstance(answer.result, Exception) or hasattr(answer.result, "raiseException"):
        answer.result.raiseException()
    return answer.result


def names(answer: Any) -> list[str]:
    return [filtered.event.event_id for filtered in answer.messages_chunk]


def down(name: str, start: int, end: int = 1) -> list[str]:
    """The names of ``talk``, the latest first."""
    return [f"{name}{n}" for n in range(start, end - 1, -1)]
