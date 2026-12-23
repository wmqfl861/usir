# SPDX-License-Identifier: AGPL-3.0-only
"""Calls that several requests need at the same moment and that are made once for all.

``SharedCalls.run(key, call)`` makes the call. Whoever asks for the same key while it
runs waits for it and gets its result, or its error; whoever asks later makes a new one.
What a result is still good for afterwards is up to the caller.

Not a ``DeferredLock`` that every request takes in turn: a lock wakes each waiter from
inside the one before it. Waiters that find the work done and go on without waiting again
nest that way, and a good hundred of them reach Python's recursion limit: the lock stays
taken, and everyone who asks for it afterwards waits forever. Here one loop wakes them all.
"""

from __future__ import annotations

from collections.abc import Awaitable, Callable, Hashable

from synapse.module_api import make_deferred_yieldable, run_in_background

# Not part of the stable module API: pinned together with Synapse (requirements-dev.txt).
from synapse.util.async_helpers import ObservableDeferred


class SharedCalls[K: Hashable, T]:
    """At most one call per key at a time, in this process."""

    def __init__(self) -> None:
        self._running: dict[K, ObservableDeferred[T]] = {}

    def running(self, key: K) -> bool:
        return key in self._running

    async def run(self, key: K, call: Callable[[], Awaitable[T]]) -> T:
        running = self._running.get(key)
        if running is None:
            running = ObservableDeferred(
                run_in_background(self._call, key, call), consumeErrors=True
            )
            if not running.has_called():
                self._running[key] = running
        return await make_deferred_yieldable(running.observe())

    async def _call(self, key: K, call: Callable[[], Awaitable[T]]) -> T:
        try:
            return await call()
        finally:
            # Before the waiters go on: one that asks again makes a new call.
            self._running.pop(key, None)
