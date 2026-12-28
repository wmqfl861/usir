# SPDX-License-Identifier: AGPL-3.0-only
"""Keeps a page of a room's history from lacking messages that are being written right then.

When somebody scrolls back past what this server has of a room, Synapse gets the hundred
messages before that from another server and writes them one by one, the oldest first. A page
read in between has the first few of them and then, as if nothing were missing, what was here
before. Synapse reads again only for the request that got the messages itself. One that had to
wait for it finds nothing left to get and answers with the page as it was: the phone goes on
from the oldest message there and never hears of the others (issue #1423). Two people who open
a channel at the same time are enough, or one phone that asks for the same page twice.

So a page is read when no such round is half written, and read again when one began to write
meanwhile. Whoever waited for somebody else's round is told that there is something new, and
Synapse reads the page again as if it had got the messages itself. The first page of a sync is
read in the same way. That a round is under way holds nobody up before its first message is
written, which can take long, since the other server is asked for the state of the room there.

Not part of the module API: it uses Synapse's internals, pinned together with Synapse 1.167.1
(requirements-dev.txt). ``tests/common/test_older_messages.py`` runs Synapse's own paging
through it, and fails if an upgrade takes away what is needed here.
"""

from __future__ import annotations

import logging
from collections import Counter
from collections.abc import Collection, Iterator
from contextlib import contextmanager
from typing import TYPE_CHECKING, Any

from synapse.util.async_helpers import DeferredEvent

if TYPE_CHECKING:
    from usir_synapse.common.context import ModuleContext

logger = logging.getLogger(__name__)

#: How long a page waits at most. A round is written in a second or two, unless the other
#: server has to be asked once more in the middle of it and does not answer.
PATIENCE_S = 10.0


class _Room:
    """A room that older messages are being got for."""

    def __init__(self, clock: Any) -> None:
        #: Rounds under way, and messages being written.
        self.writers = 0
        #: Whether some of the messages may be there already.
        self.partly = False
        #: Set when no writer is left.
        self.whole = DeferredEvent(clock)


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
        self._clock = hs.get_clock()
        self._take_all = events._process_pulled_events
        events._process_pulled_events = self._round
        self._write = events._run_push_actions_and_persist_event
        events._run_push_actions_and_persist_event = self._message
        self._get = federation.maybe_backfill
        federation.maybe_backfill = self._maybe_backfill
        self._read = store.paginate_room_events_by_topological_ordering
        store.paginate_room_events_by_topological_ordering = self._page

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

    async def _page(self, *, room_id: str, **asked: Any) -> Any:
        until = self._clock.time() + PATIENCE_S
        while (left := until - self._clock.time()) > 0:
            room = self._rooms.get(room_id)
            if room is not None and room.partly:
                await room.whole.wait(left)
                continue
            before = self._written[room_id]
            page = await self._read(room_id=room_id, **asked)
            if self._written[room_id] == before:
                return page
        logger.warning("older messages of a room take long to be written")
        return await self._read(room_id=room_id, **asked)

    async def _maybe_backfill(self, room_id: str, *args: Any, **kwargs: Any) -> bool:
        """Whether there is something new since the caller has read the page. Nothing else ran
        between that and this, so what was written until now is on it."""
        before = self._written[room_id]
        got: bool = await self._get(room_id, *args, **kwargs)
        return got or self._written[room_id] != before
