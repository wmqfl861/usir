# SPDX-License-Identifier: AGPL-3.0-only
"""Keeps a page of a room's history from lacking messages. The phone goes on from the oldest one
on the page, so it would never hear of them.

When somebody scrolls back past what this server has of a room, Synapse gets the hundred
messages before that from another server and writes them one by one, the oldest first. A page
read in between has the first few of them and then, as if nothing were missing, what was here
before (issue #1423). Two people who open a channel at the same time are enough, or one phone
that asks for the same page twice. So a page is read when no such round is half written, and
read again when one began to write meanwhile (``_steady``). The first page of a sync is read in
the same way. That a round is under way holds nobody up before its first message is written,
which can take long, since the other server is asked for the state of the room there.

Synapse asks another server before it answers only if it finds too few messages for the page.
``missed_messages`` reads the pages that a phone asks for, and tells where something is missing.
Here others are asked for that, and the page is read again (``_whole``).

Not part of the module API: it uses Synapse's internals, pinned together with Synapse 1.167.1
(requirements-dev.txt). ``tests/common/test_older_messages.py`` runs Synapse's own paging
through it, and fails if an upgrade takes away what is needed here.
"""

from __future__ import annotations

import logging
from collections import Counter
from collections.abc import Awaitable, Callable, Collection, Iterator
from contextlib import contextmanager
from contextvars import ContextVar
from dataclasses import dataclass
from typing import TYPE_CHECKING, Any

from synapse.api.constants import Direction
from synapse.types import RoomStreamToken
from synapse.util.async_helpers import DeferredEvent

from usir_synapse.common.missed_messages import MissedMessages, cut

if TYPE_CHECKING:
    from usir_synapse.common.context import ModuleContext
    from usir_synapse.common.missed_messages import Page

logger = logging.getLogger(__name__)

#: How long a page waits at most. A round is written in a second or two, unless the other
#: server has to be asked once more in the middle of it and does not answer.
PATIENCE_S = 10.0
#: How often others are asked for one page at most, before it goes on without what is missing.
ROUNDS = 5


class _Room:
    """A room that older messages are being got for."""

    def __init__(self, clock: Any) -> None:
        #: Rounds under way, and messages being written.
        self.writers = 0
        #: Whether some of the messages may be there already.
        self.partly = False
        #: Set when no writer is left.
        self.whole = DeferredEvent(clock)


@dataclass
class _Request:
    """A phone asks for a page."""

    #: Whether others have been asked for all that the page lacks.
    settled: bool = False


_request: ContextVar[_Request | None] = ContextVar("usir_older_messages", default=None)


class OlderMessages:
    """Wraps what gets, writes and reads older messages. Installed from ``module.py``."""

    def __init__(self, ctx: ModuleContext) -> None:
        self._hs: Any = getattr(ctx.api, "_hs", None)
        self._rooms: dict[str, _Room] = {}
        #: How many older messages of each room were written since the start.
        self._written: Counter[str] = Counter()

    def install(self) -> None:
        hs = self._hs
        if not hasattr(hs, "get_federation_event_handler"):
            return  # a test double of ModuleApi
        events, federation = hs.get_federation_event_handler(), hs.get_federation_handler()
        if not hasattr(events, "_process_pulled_events"):
            return  # a handler double without it (another package's tests)
        store = hs.get_datastores().main
        self._store = store
        self._clock = hs.get_clock()
        self._take_all = events._process_pulled_events
        events._process_pulled_events = self._round
        self._write = events._run_push_actions_and_persist_event
        events._run_push_actions_and_persist_event = self._message
        self._get = federation.maybe_backfill
        federation.maybe_backfill = self._maybe_backfill
        self._missed = MissedMessages(store)
        self._read = store.paginate_room_events_by_topological_ordering
        store.paginate_room_events_by_topological_ordering = self._page
        paging = hs.get_pagination_handler()
        self._answer = paging.get_messages
        paging.get_messages = self._messages

    # -- writing ---------------------------------------------------------------

    @contextmanager
    def _writing(self, room_id: str) -> Iterator[_Room]:
        room = self._rooms.get(room_id)
        if room is None:
            room = self._rooms[room_id] = _Room(self._clock)
        room.writers += 1
        try:
            yield room
        finally:
            room.writers -= 1
            if not room.writers:
                del self._rooms[room_id]
                room.whole.set()

    async def _round(self, origin: str, events: Collection[Any], backfilled: bool) -> None:
        """All that one answer of another server brought."""
        if not backfilled or not events:
            return await self._take_all(origin, events, backfilled)
        with self._writing(next(iter(events)).room_id):
            await self._take_all(origin, events, backfilled)

    async def _message(self, event: Any, context: Any, backfilled: bool = False) -> None:
        """One of them; or one that comes by itself, because it could not be had before."""
        if not backfilled:
            return await self._write(event, context, backfilled)
        with self._writing(event.room_id) as room:
            room.partly = True
            self._written[event.room_id] += 1
            await self._write(event, context, backfilled)

    # -- reading ---------------------------------------------------------------

    async def _messages(self, *args: Any, **kwargs: Any) -> Any:
        _request.set(_Request())  # every request has a context of its own, which ends with it
        return await self._answer(*args, **kwargs)

    async def _page(
        self, *, direction: Direction = Direction.BACKWARDS, limit: int = 0, **asked: Any
    ) -> Page:
        asked.update(direction=direction, limit=limit)
        request = _request.get()
        if request is None or direction is not Direction.BACKWARDS:
            page: Page = await self._steady(self._read, **asked)
            return page
        asked = await self._anchor(asked)
        page = await self._whole(**asked)
        request.settled = len(page[0]) < limit
        return page

    async def _anchor(self, asked: dict[str, Any]) -> dict[str, Any]:
        """A sync hands the phone a place in the stream (``prev_batch``). Where that place is
        below zero, the phone's timeline reaches into history that this server got from others,
        whose place in the stream is not its place in the room: going back from it by the stream
        skips messages (issue #1423, found by the nightly check). Turn it into a place in the
        room's order instead. The event the sync kept is the one at ``stream + 1`` (Synapse writes
        ``prev_batch`` as that event's stream less one); its depth, with the stream as it was, is a
        historical token to the same boundary, so a phone that still holds the old place is read
        right too. A place at or above zero, or one already by depth, is left as it is."""
        from_key = asked.get("from_key")
        if from_key is None or from_key.topological is not None or from_key.stream >= 0:
            return asked
        depth = await self._topological_at(asked["room_id"], from_key.stream + 1)
        if depth is not None:
            key = RoomStreamToken(topological=depth, stream=from_key.stream)
            asked = {**asked, "from_key": key}
        return asked

    async def _topological_at(self, room_id: str, stream: int) -> int | None:
        """The depth of the event at this place in the stream, or None if there is none."""

        def txn(txn: Any) -> int | None:
            txn.execute(
                "SELECT topological_ordering FROM events WHERE room_id = ? AND stream_ordering = ?",
                (room_id, stream),
            )
            row = txn.fetchone()
            return None if row is None else int(row[0])

        return await self._store.db_pool.runInteraction("usir_anchor", txn)

    async def _whole(self, *, room_id: str, limit: int, **asked: Any) -> Page:
        """A page that lacks nothing: others are asked for what is missing at the latest place,
        and it ends before the next one. What cannot be had is passed over."""
        asked.update(room_id=room_id, limit=limit)
        in_vain: set[str] = set()
        for tries in range(ROUNDS):
            page, holes = await self._steady(self._missed.page, **asked)
            hole = next((hole for hole in holes if not hole.names <= in_vain), None)
            if hole is None:
                return page  # type: ignore[no-any-return]
            above = cut(page, hole)
            if len(above[0]) >= limit or (tries and above[0]):
                return above
            before = self._written[room_id]
            await self._get(room_id, hole.depth, limit=limit)
            if self._written[room_id] == before:
                in_vain |= hole.names
            # Otherwise it may still not be there: an answer has a hundred messages at most, and
            # may be full of others that are missing near there.
        page, _ = await self._steady(self._missed.page, **asked)
        return page  # type: ignore[no-any-return]

    async def _steady(
        self, read: Callable[..., Awaitable[Any]], *, room_id: str, **asked: Any
    ) -> Any:
        """What ``read`` gives while no round is half written."""
        until = self._clock.time() + PATIENCE_S
        while (left := until - self._clock.time()) > 0:
            room = self._rooms.get(room_id)
            if room is not None and room.partly:
                await room.whole.wait(left)
                continue
            before = self._written[room_id]
            page = await read(room_id=room_id, **asked)
            if self._written[room_id] == before:
                return page
        logger.warning("older messages of a room take long to be written")
        return await read(room_id=room_id, **asked)

    async def _maybe_backfill(self, *args: Any, **kwargs: Any) -> bool:
        """Synapse asks others for what is before a page: at once if that has too few messages,
        and otherwise ahead of the next one. ``_page`` has done the first."""
        request = _request.get()
        if request is not None and request.settled:
            return False
        return await self._get(*args, **kwargs)  # type: ignore[no-any-return]
