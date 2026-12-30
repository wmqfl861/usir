# SPDX-License-Identifier: AGPL-3.0-only
"""Periodic and delayed background tasks.

- ``every`` runs a task periodically, only in the Synapse process configured to run
  background tasks (the main process by default), and never overlaps a run with the
  previous one: a run that is still going when the next is due is skipped.
- ``later`` runs a task once after a delay in the current process. Scheduling the same
  name again replaces the pending call. Delayed calls do not survive a restart, so a
  task whose execution matters (a purge, say) also needs a periodic catch-up.

Tasks run outside any request, in their own Synapse log context.

A name may end in the ID of a room or an event, which Synapse is not told: it keeps seven
numbers for its metrics under every description that it has ever seen, until it restarts.
"""

from __future__ import annotations

import logging
import re
from collections.abc import Awaitable, Callable
from typing import Any, Protocol

logger = logging.getLogger(__name__)

Task = Callable[[], Awaitable[None]]

#: From the ID of a room, an event or a user on.
_ID = re.compile(r"_[!$@].*", re.DOTALL)


def _description(name: str) -> str:
    return "usir_" + _ID.sub("", name)


class _DelayedCall(Protocol):
    def active(self) -> bool: ...

    def cancel(self) -> None: ...


class _Api(Protocol):
    def looping_background_call(
        self, f: Callable[..., Any], msec: float, *args: Any, desc: str | None = None
    ) -> None: ...

    def delayed_background_call(
        self, msec: float, f: Callable[..., Any], *args: Any, desc: str | None = None
    ) -> _DelayedCall: ...

    def should_run_background_tasks(self) -> bool: ...


class Tasks:
    def __init__(self, api: _Api) -> None:
        self._api = api
        self._periodic: dict[str, Task] = {}
        self._running: set[str] = set()
        self._delayed: dict[str, _DelayedCall] = {}

    @property
    def runs_periodic_tasks(self) -> bool:
        return self._api.should_run_background_tasks()

    def every(self, name: str, interval_ms: int, task: Task) -> None:
        """Run ``task`` every ``interval_ms``, first after one interval."""
        if name in self._periodic:
            raise RuntimeError(f"periodic task {name} registered twice")
        if interval_ms < 1000:
            raise ValueError("periodic tasks run at most once a second")
        self._periodic[name] = task
        self._api.looping_background_call(self._run, interval_ms, name, desc=_description(name))

    async def run_now(self, name: str) -> bool:
        """Run a periodic task at once (tests, admin actions). False if it is already running."""
        return await self._run(name)

    async def _run(self, name: str) -> bool:
        if name in self._running:
            logger.info("periodic task %s still running, skipping this round", name)
            return False
        self._running.add(name)
        try:
            await self._periodic[name]()
        except Exception:
            logger.exception("periodic task %s failed", name)
        finally:
            self._running.discard(name)
        return True

    def later(self, name: str, delay_ms: int, task: Task) -> None:
        """Run ``task`` once after ``delay_ms``; replaces a pending call with the same name."""
        pending = self._delayed.pop(name, None)
        if pending is not None and pending.active():
            pending.cancel()

        async def run() -> None:
            self._delayed.pop(name, None)
            try:
                await task()
            except Exception:
                logger.exception("delayed task %s failed", name)

        self._delayed[name] = self._api.delayed_background_call(
            delay_ms, run, desc=_description(name)
        )

    def cancel(self, name: str) -> bool:
        pending = self._delayed.pop(name, None)
        if pending is not None and pending.active():
            pending.cancel()
            return True
        return False
