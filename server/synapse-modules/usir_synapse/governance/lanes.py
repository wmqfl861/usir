# SPDX-License-Identifier: AGPL-3.0-only
"""Queues whose items wait for other servers: several at once, in the background (WP10).

Another server can take as long as its time limit allows, on purpose too. With one item
after the other, a few such servers stop everything behind them.
"""

from __future__ import annotations

import functools
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from usir_synapse.common.tasks import Task, Tasks


class Lanes:
    """Runs one task in up to ``count`` places at once.

    The task takes items until it finds none that it can take. ``kick`` after each new item
    starts it in one more place while there is a free one; when all are taken, one of them
    finds the item once it is done with its own.
    """

    def __init__(self, tasks: Tasks, name: str, count: int, task: Task) -> None:
        self._tasks = tasks
        self._name = name
        self._task = task
        self._free = set(range(count))

    def kick(self) -> None:
        if self._free:
            lane = self._free.pop()
            self._tasks.later(f"{self._name}_{lane}", 0, functools.partial(self._run, lane))

    async def _run(self, lane: int) -> None:
        try:
            await self._task()
        finally:
            # Nothing waits between the task finding no more and this: no item is missed.
            self._free.add(lane)
