# SPDX-License-Identifier: AGPL-3.0-only
"""Calls that are made once for everybody who asks while they run."""

from __future__ import annotations

from typing import Any

import pytest
from synapse.logging.context import SENTINEL_CONTEXT, LoggingContext, current_context
from synapse.module_api import run_in_background
from twisted.internet import defer

from usir_synapse.common.shared import SharedCalls
from usir_synapse.common.testing import resolve, started


class Work:
    """A call that ends when the test says so, and counts how often it was made."""

    def __init__(self) -> None:
        self.made = 0
        self.ending: defer.Deferred[Any] = defer.Deferred()

    async def __call__(self) -> Any:
        self.made += 1
        return await self.ending


def test_everybody_who_asks_meanwhile_gets_the_one_result() -> None:
    calls: SharedCalls[str, int] = SharedCalls()
    work = Work()
    waiting = [started(calls.run("a", work)) for _ in range(3)]
    assert work.made == 1 and calls.running("a")
    assert not any(d.called for d in waiting)
    work.ending.callback(7)
    assert [resolve(d) for d in waiting] == [7, 7, 7]
    assert not calls.running("a")


def test_whoever_asks_later_makes_a_new_call() -> None:
    calls: SharedCalls[str, int] = SharedCalls()
    for result in (1, 2):
        work = Work()
        waiting = started(calls.run("a", work))
        work.ending.callback(result)
        assert (resolve(waiting), work.made) == (result, 1)


def test_an_error_reaches_everybody_and_the_next_one_tries_again() -> None:
    calls: SharedCalls[str, int] = SharedCalls()
    work = Work()
    waiting = [started(calls.run("a", work)) for _ in range(3)]
    work.ending.errback(ConnectionError("down"))
    for d in waiting:
        with pytest.raises(ConnectionError, match="down"):
            resolve(d)
    assert not calls.running("a")
    work = Work()
    work.ending.callback(1)
    assert resolve(calls.run("a", work)) == 1


def test_each_key_has_its_own_call() -> None:
    calls: SharedCalls[str, int] = SharedCalls()
    a, b = Work(), Work()
    first, second = started(calls.run("a", a)), started(calls.run("b", b))
    b.ending.callback(2)
    assert resolve(second) == 2 and not first.called
    assert calls.running("a") and not calls.running("b")
    a.ending.callback(1)
    assert resolve(first) == 1


def test_a_call_that_ends_at_once_leaves_nothing() -> None:
    calls: SharedCalls[str, int] = SharedCalls()
    work = Work()
    work.ending.callback(1)
    assert resolve(calls.run("a", work)) == 1
    assert not calls.running("a")


def test_a_waiter_that_asks_again_makes_a_new_call() -> None:
    calls: SharedCalls[str, int] = SharedCalls()
    first, second = Work(), Work()

    async def twice() -> list[int]:
        return [await calls.run("a", first), await calls.run("a", second)]

    waiting = [started(twice()) for _ in range(2)]
    first.ending.callback(1)
    assert (first.made, second.made) == (1, 1) and not any(d.called for d in waiting)
    second.ending.callback(2)
    assert [resolve(d) for d in waiting] == [[1, 2], [1, 2]]


def test_a_crowd_is_answered() -> None:
    """More waiters than Python nests calls."""
    calls: SharedCalls[str, int] = SharedCalls()
    work = Work()
    waiting = [started(calls.run("a", work)) for _ in range(3000)]
    work.ending.callback(1)
    assert [resolve(d) for d in waiting] == [1] * 3000


def test_each_waiter_goes_on_in_its_own_log_context() -> None:
    calls: SharedCalls[str, int] = SharedCalls()
    work = Work()
    seen: list[tuple[str, str]] = []

    async def request(name: str) -> None:
        with LoggingContext(name=name, server_name="hs1.usir.test"):
            await calls.run("a", work)
            seen.append((name, str(current_context())))

    waiting = [run_in_background(request, name) for name in ("ann", "bob", "cat")]
    assert current_context() is SENTINEL_CONTEXT
    work.ending.callback(1)
    for d in waiting:
        resolve(d)
    assert seen == [("ann", "ann"), ("bob", "bob"), ("cat", "cat")]
    assert current_context() is SENTINEL_CONTEXT
