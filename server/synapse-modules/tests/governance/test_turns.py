# SPDX-License-Identifier: AGPL-3.0-only
"""Work that must not overlap, among the requests that one process serves."""

from __future__ import annotations

import pytest
from synapse.logging.context import (
    SENTINEL_CONTEXT,
    LoggingContext,
    current_context,
    make_deferred_yieldable,
)
from twisted.internet.defer import Deferred, DeferredLock

from usir_synapse.common.testing import resolve, started
from usir_synapse.governance.turns import Turns, turn


class Requests:
    """Requests that each hold the lock until the database has answered them."""

    def __init__(self) -> None:
        self.lock = DeferredLock()
        self.holding: list[tuple[str, Deferred[None]]] = []
        self.contexts: dict[str, bool] = {}

    async def request(self, name: str) -> None:
        with LoggingContext(name=name, server_name="hs1.usir.test") as own:
            async with turn(self.lock):
                database = Deferred[None]()
                self.holding.append((name, database))
                await make_deferred_yieldable(database)
            self.contexts[name] = current_context() is own

    def answer(self) -> str:
        name, database = self.holding.pop()
        database.callback(None)
        return name


def test_one_at_a_time_in_the_order_they_came() -> None:
    requests = Requests()
    pending = [started(requests.request(name)) for name in ("一", "二", "三")]
    for name in ("一", "二", "三"):
        assert len(requests.holding) == 1
        assert requests.answer() == name
    for done in pending:
        assert resolve(done) is None
    assert not requests.lock.locked


def test_each_goes_on_in_its_own_log_context() -> None:
    requests = Requests()
    for name in ("一", "二"):
        started(requests.request(name))
    requests.answer()
    assert requests.contexts == {"一": True}
    assert current_context() is SENTINEL_CONTEXT
    requests.answer()
    assert requests.contexts == {"一": True, "二": True}
    assert current_context() is SENTINEL_CONTEXT


def test_who_goes_by_another_name_does_not_wait() -> None:
    turns = Turns()
    done: list[str] = []
    databases: dict[str, Deferred[None]] = {}

    async def request(name: str, label: str) -> None:
        async with turns.of(name):
            databases[label] = Deferred[None]()
            await make_deferred_yieldable(databases[label])
            done.append(label)

    for name, label in (("a", "a1"), ("a", "a2"), ("b", "b1")):
        started(request(name, label))
    assert databases.keys() == {"a1", "b1"}
    databases["b1"].callback(None)
    assert done == ["b1"]
    databases["a1"].callback(None)
    assert databases.keys() == {"a1", "b1", "a2"}
    started(request("a", "a3"))  # while the second one is at it
    assert "a3" not in databases
    databases["a2"].callback(None)
    databases["a3"].callback(None)
    assert done == ["b1", "a1", "a2", "a3"]
    assert turns._locks == {}  # no name stays behind


def test_what_fails_lets_the_next_one_go_on() -> None:
    lock = DeferredLock()

    async def fails() -> None:
        async with turn(lock):
            raise RuntimeError("the database is gone")

    with pytest.raises(RuntimeError):
        resolve(fails())
    assert not lock.locked

    turns = Turns()

    async def fails_by_name() -> None:
        async with turns.of("a"):
            raise RuntimeError("the database is gone")

    with pytest.raises(RuntimeError):
        resolve(fails_by_name())
    assert turns._locks == {}
