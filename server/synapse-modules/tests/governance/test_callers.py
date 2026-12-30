# SPDX-License-Identifier: AGPL-3.0-only
"""What unsigned requests of one caller count against (``governance.callers``)."""

from __future__ import annotations

import pytest

from usir_synapse.common.ratelimit import Limit, RateLimitedError
from usir_synapse.common.state import MemoryStateStore
from usir_synapse.common.testing import FakeClock, resolve
from usir_synapse.governance.callers import CALLERS_PER_SITE, Budget, Caller, Callers

LIMIT = Limit(per_second=1 / 60, burst=3)
BUDGET = Budget(amount=1000, window_ms=60_000)


class Counted:
    def __init__(self) -> None:
        self.clock = FakeClock()
        self.store = MemoryStateStore()
        self.callers = Callers(self.store, lambda: self.clock.now_ms)

    def take(self, address: str) -> int:
        """0 when counted, otherwise after how many milliseconds to ask again."""
        try:
            resolve(self.callers.take("test", self.callers.of(address), LIMIT))
        except RateLimitedError as e:
            return e.retry_after_ms
        return 0

    def left(self, address: str) -> int:
        try:
            resolve(self.callers.check_left("bytes", self.callers.of(address), BUDGET))
        except RateLimitedError as e:
            return e.retry_after_ms
        return 0

    def spend(self, address: str, amount: int) -> None:
        resolve(self.callers.spend("bytes", self.callers.of(address), amount, BUDGET))


@pytest.fixture
def counted() -> Counted:
    return Counted()


def test_every_caller_has_its_own_share(counted: Counted) -> None:
    assert [counted.take("203.0.113.7") for _ in range(4)] == [0, 0, 0, 60_000]
    assert counted.take("203.0.113.8") == 0
    counted.clock.advance(60_000)
    assert counted.take("203.0.113.7") == 0


def test_an_ipv6_caller_is_its_64(counted: Counted) -> None:
    assert [counted.take(f"2001:db8:1:2::{i}") for i in range(4)] == [0, 0, 0, 60_000]
    assert counted.take("2001:db8:1:3::1") == 0
    # An IPv4 address is the same caller however it is written.
    assert counted.callers.of("::ffff:203.0.113.7") == counted.callers.of("203.0.113.7")


def test_a_48_gets_as_much_as_a_few_callers(counted: Counted) -> None:
    taken = [counted.take(f"2001:db8:1:{i:x}::1") for i in range(3 * CALLERS_PER_SITE)]
    assert taken == [0] * 3 * CALLERS_PER_SITE
    assert counted.take("2001:db8:1:ffff::1") > 0
    assert counted.take("2001:db8:2::1") == 0


def test_a_caller_over_its_share_uses_up_nothing_of_its_48(counted: Counted) -> None:
    for _ in range(3 * CALLERS_PER_SITE):
        counted.take("2001:db8:1:1::1")
    others = [counted.take(f"2001:db8:1:{i:x}::1") for i in range(2, 2 + 3 * 3)]
    assert others == [0] * 9


def test_what_was_spent_refuses_until_the_window_is_over(counted: Counted) -> None:
    counted.spend("203.0.113.7", 999)
    assert counted.left("203.0.113.7") == 0
    counted.clock.advance(20_000)
    counted.spend("203.0.113.7", 5000)  # known too late to refuse it
    assert counted.left("203.0.113.7") == 40_000
    assert counted.left("203.0.113.8") == 0
    counted.clock.advance(40_000)
    assert counted.left("203.0.113.7") == 0


def test_a_48_spends_together(counted: Counted) -> None:
    for i in range(CALLERS_PER_SITE):
        assert counted.left("2001:db8:1:ffff::1") == 0
        counted.spend(f"2001:db8:1:{i:x}::1", 1000)
    assert counted.left("2001:db8:1:ffff::1") == 60_000
    assert counted.left("2001:db8:2::1") == 0


def test_no_address_is_kept(counted: Counted) -> None:
    counted.take("203.0.113.7")
    counted.spend("2001:db8:1:2::1", 1)
    kept = repr([*counted.store._entries, counted.callers.of("203.0.113.7")])
    # What is kept is random hex digits, so only what cannot be among them by chance.
    assert "203.0.113" not in kept and "2001:" not in kept
    assert b"203.0.113".hex() not in kept and "cb007107" not in kept and "20010db8" not in kept
    # Nor can anyone who knows the address find it again: the key is another each time.
    assert Counted().callers.of("203.0.113.7") != counted.callers.of("203.0.113.7")
    assert isinstance(counted.callers.of("a test client"), Caller)
