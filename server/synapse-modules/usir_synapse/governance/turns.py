# SPDX-License-Identifier: AGPL-3.0-only
"""Work that must not overlap, among the requests that this process serves."""

from __future__ import annotations

from collections.abc import AsyncIterator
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
