# SPDX-License-Identifier: AGPL-3.0-only
"""A queue worked in several places at once (``governance.lanes``)."""

from __future__ import annotations

from typing import Any

import pytest
from twisted.internet import defer

from usir_synapse.common.testing import started
from usir_synapse.governance.lanes import Lanes


class Work:
    """Items that take until the test ends them, and tasks started at once."""

    def __init__(self, count: int) -> None:
        self.queue: list[str] = []
        self.under_way: dict[str, defer.Deferred[None]] = {}
        self.names: list[str] = []
        self.runs: list[defer.Deferred[Any]] = []
        self.lanes = Lanes(self, "work", count, self.task)  # type: ignore[arg-type]

    def later(self, name: str, delay_ms: int, task: Any) -> None:
        self.names.append(name)
        self.runs.append(started(task()))

    async def task(self) -> None:
        while self.queue:
            item = self.queue.pop(0)
            self.under_way[item] = defer.Deferred()
            await self.under_way[item]

    def add(self, item: str) -> None:
        self.queue.append(item)
        self.lanes.kick()

    def end(self, item: str, error: Exception | None = None) -> None:
        ending = self.under_way.pop(item)
        if error is None:
            ending.callback(None)
        else:
            ending.errback(error)


def test_so_many_are_under_way_at_once_and_no_more() -> None:
    work = Work(2)
    for item in "abc":
        work.add(item)
    assert list(work.under_way) == ["a", "b"] and work.queue == ["c"]
    assert sorted(work.names) == ["work_0", "work_1"]


def test_one_that_is_slow_holds_up_its_own_place_only() -> None:
    work = Work(2)
    for item in ("slow", "b", "c", "d"):
        work.add(item)
    for item in "bcd":
        assert item in work.under_way
        work.end(item)
    assert list(work.under_way) == ["slow"] and work.queue == []


def test_a_place_is_free_again_once_there_is_nothing_left() -> None:
    work = Work(1)
    for item in "abc":
        work.add(item)
        work.end(item)
    assert work.names == ["work_0"] * 3
    assert all(run.called for run in work.runs)


def test_a_task_that_fails_gives_its_place_back() -> None:
    work = Work(1)
    work.add("a")
    work.end("a", ConnectionError("down"))
    with pytest.raises(ConnectionError):
        work.runs[0].result.raiseException()
    work.runs[0].addErrback(lambda _: None)
    work.add("b")
    assert list(work.under_way) == ["b"]
