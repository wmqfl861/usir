# SPDX-License-Identifier: AGPL-3.0-only
"""Work that must not overlap, among the requests that this process serves."""

from __future__ import annotations

from collections.abc import AsyncIterator, Awaitable, Callable
from contextlib import asynccontextmanager

# PreserveLoggingContext is not part of the stable module API (see common/router.py).
from synapse.logging.context import PreserveLoggingContext
from synapse.module_api import make_deferred_yieldable
from twisted.internet.defer import DeferredLock


@asynccontextmanager
async def turn(lock: DeferredLock) -> AsyncIterator[None]:
    """Waits for the lock and holds it for as long as the block runs."""
    await make_deferred_yieldable(lock.acquire())
    try:
        yield
    finally:
        # Whoever waits next goes on right here, in its own request's log context. Without
        # this it would leave none behind, and the lines we log from now on would no
        # longer say which request they belong to.
        with PreserveLoggingContext():
            lock.release()


class Turns:
    """A ``turn`` for each name: who comes in the same one waits, the others do not."""

    def __init__(self) -> None:
        #: Those in use; nothing stays of a name once nobody is at it.
        self._locks: dict[str, DeferredLock] = {}

    @asynccontextmanager
    async def of(self, name: str) -> AsyncIterator[None]:
        lock = self._locks.setdefault(name, DeferredLock())
        try:
            async with turn(lock):
                yield
        finally:
            if not lock.locked and self._locks.get(name) is lock:
                del self._locks[name]


class FirstRead:
    """A list by which nothing is decided before it has been read.

    The module reads it while it starts. Synapse asks the module about events, joins and
    invites before that, and goes on asking when the start has failed: then the first to
    ask reads the list, and the others wait for that. While it cannot be read, everybody
    who asks gets the error and nothing goes through; an empty list would let in whoever
    is on it.
    """

    def __init__(self, read: Callable[[], Awaitable[None]]) -> None:
        self._read = read
        self._lock = DeferredLock()
        #: Set by whoever has read the list.
        self.done = False

    async def wait(self) -> None:
        if self.done:
            return
        async with turn(self._lock):
            while not self.done:  # again after a change that came in meanwhile
                await self._read()
