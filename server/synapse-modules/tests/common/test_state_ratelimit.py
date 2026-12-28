# SPDX-License-Identifier: AGPL-3.0-only
"""The in-memory state store and the rate limits by source address."""

from __future__ import annotations

import pytest

from usir_synapse.common.ratelimit import AddressRateLimiter, Limit, RateLimitedError, address_key
from usir_synapse.common.state import MemoryStateStore
from usir_synapse.common.testing import FakeClock, resolve


def take(store: MemoryStateStore, now: int, cost: int = 1, key: str = "k") -> int:
    return resolve(store.take(key, rate_per_s=2.0, burst=3, cost=cost, now_ms=now))


def test_token_bucket_burst_and_refill() -> None:
    store = MemoryStateStore()
    assert [take(store, 0) for _ in range(3)] == [0, 0, 0]
    assert take(store, 0) == 500  # one token comes back every 500 ms
    assert take(store, 499) == 2  # nothing is taken while waiting
    assert take(store, 500) == 0
    assert take(store, 10_000, cost=3) == 0  # refills to the burst, never above
    assert take(store, 10_000) == 500


def test_cost_must_fit_the_bucket() -> None:
    store = MemoryStateStore()
    for kwargs in ({"cost": 4}, {"cost": -1}):
        with pytest.raises(ValueError):
            resolve(store.take("k", rate_per_s=1.0, burst=3, now_ms=0, **kwargs))
    with pytest.raises(ValueError):
        resolve(store.take("k", rate_per_s=0.0, burst=3, cost=1, now_ms=0))
    with pytest.raises(ValueError):
        resolve(store.take("k", rate_per_s=1.0, burst=0, cost=0, now_ms=0))
    assert resolve(store.take("k", rate_per_s=1.0, burst=3, cost=0, now_ms=0)) == 0


def test_counters_expire() -> None:
    store = MemoryStateStore()
    assert resolve(store.incr("c", amount=1, ttl_ms=1000, now_ms=0)) == 1
    assert resolve(store.incr("c", amount=2, ttl_ms=1000, now_ms=999)) == 3
    assert resolve(store.get("c", now_ms=999)) == 3
    assert resolve(store.expires_in_ms("c", now_ms=400)) == 600  # from the first increment
    assert resolve(store.get("c", now_ms=1000)) == 0
    assert resolve(store.expires_in_ms("c", now_ms=1000)) == 0
    assert resolve(store.expires_in_ms("unset", now_ms=0)) == 0
    resolve(store.take("bucket", rate_per_s=1.0, burst=1, cost=1, now_ms=0))
    assert resolve(store.expires_in_ms("bucket", now_ms=0)) == 0  # not a counter
    assert resolve(store.incr("c", amount=1, ttl_ms=1000, now_ms=1000)) == 1  # new window
    resolve(store.delete("c"))
    assert resolve(store.get("c", now_ms=1000)) == 0
    with pytest.raises(ValueError):
        resolve(store.incr("c", amount=1, ttl_ms=0, now_ms=0))


def test_oldest_entries_are_dropped_first() -> None:
    store = MemoryStateStore(max_entries=2)
    resolve(store.incr("a", amount=1, ttl_ms=10, now_ms=0))
    resolve(store.incr("b", amount=1, ttl_ms=10, now_ms=0))
    resolve(store.incr("a", amount=1, ttl_ms=10, now_ms=0))  # "a" is now the newest
    resolve(store.incr("c", amount=1, ttl_ms=10, now_ms=0))
    assert len(store) == 2
    assert resolve(store.get("b", now_ms=0)) == 0
    assert resolve(store.get("a", now_ms=0)) == 2
    with pytest.raises(ValueError):
        MemoryStateStore(max_entries=0)


@pytest.mark.parametrize(
    ("first", "second", "same"),
    [
        ("198.51.100.7", "198.51.100.7", True),
        ("198.51.100.7", "198.51.100.8", False),
        ("198.51.100.7", "::ffff:198.51.100.7", True),
        ("2001:db8:1:2::1", "2001:db8:1:2:ffff:ffff:ffff:ffff", True),  # same /64
        ("2001:db8:1:2::1", "2001:db8:1:3::1", False),
        ("fe80::1%eth0", "fe80::2", True),
        ("unix-socket", "unix-socket", True),
        ("unix-socket", "198.51.100.7", False),
    ],
)
def test_address_keys(first: str, second: str, same: bool) -> None:
    assert (address_key(first) == address_key(second)) is same


def test_limiter_raises_429_with_retry_after() -> None:
    clock = FakeClock(0)
    limiter = AddressRateLimiter(MemoryStateStore(), lambda: clock.now_ms)
    limit = Limit(per_second=1.0, burst=2)
    for _ in range(2):
        resolve(limiter.check("auth.code", "198.51.100.7", limit))
    with pytest.raises(RateLimitedError) as raised:
        resolve(limiter.check("auth.code", "198.51.100.7", limit))
    e = raised.value
    assert (e.code, e.errcode, e.retry_after_ms) == (429, "M_LIMIT_EXCEEDED", 1000)
    assert e.error_dict(None)["retry_after_ms"] == 1000
    assert e.headers == {"Retry-After": "1"}
    # Another address, and another kind of action, have their own buckets.
    resolve(limiter.check("auth.code", "198.51.100.8", limit))
    resolve(limiter.check("public.lookup", "198.51.100.7", limit))
    clock.advance(1000)
    resolve(limiter.check("auth.code", "198.51.100.7", limit))


def test_a_whole_48_has_a_limit_of_its_own() -> None:
    clock = FakeClock(0)
    limiter = AddressRateLimiter(MemoryStateStore(), lambda: clock.now_ms)
    limit = Limit(per_second=1.0, burst=2)

    def accepted(address: str, times: int) -> int:
        count = 0
        for _ in range(times):
            try:
                resolve(limiter.check("auth.register", address, limit))
            except RateLimitedError:
                continue
            count += 1
        return count

    # However often the first is refused, the others keep what is theirs.
    assert accepted("2001:db8:1::1", 100) == 2
    assert [accepted(f"2001:db8:1:{n:x}::1", 3) for n in range(1, 16)] == [2] * 15
    assert accepted("2001:db8:1:ffff::1", 3) == 0
    # Another /48, IPv4, and another kind of action are not concerned.
    assert accepted("2001:db8:2:ffff::1", 3) == 2
    assert accepted("198.51.100.7", 3) == 2
    resolve(limiter.check("auth.code", "2001:db8:1:ffff::1", limit))
    # It fills up again as fast as sixteen of them.
    clock.advance(1000)
    assert sum(accepted(f"2001:db8:1:{n:x}::1", 1) for n in range(1, 40)) == 16


def test_addresses_are_not_kept_as_such() -> None:
    store = MemoryStateStore()
    first = AddressRateLimiter(store, lambda: 0)
    second = AddressRateLimiter(store, lambda: 0)
    resolve(first.check("auth.code", "198.51.100.7", Limit(1.0, 5)))
    resolve(second.check("auth.code", "198.51.100.7", Limit(1.0, 5)))
    keys = list(store._entries)
    assert len(keys) == 2  # a new secret per process: buckets do not carry over
    assert all("198.51" not in key and "c6336407" not in key for key in keys)


def test_limits_must_be_positive() -> None:
    for per_second, burst in ((0.0, 1), (1.0, 0), (-1.0, 3)):
        with pytest.raises(ValueError):
            Limit(per_second, burst)
