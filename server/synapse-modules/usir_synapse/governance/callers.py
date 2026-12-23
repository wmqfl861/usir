# SPDX-License-Identifier: AGPL-3.0-only
"""Whom an unsigned request counts against (WP10).

What a limit counts by decides whom it can shut out. The server name in a request that
nobody signed is a claim that anyone can make: a limit that all callers share for one
name lets any of them use it up for that server. So every caller has a share of its own,
and the limit of a name is several times as high, there only so that nobody can turn this
server against that one. The directory counts the same way
(server/directory/src/ratelimit.rs).

Callers are servers, but their addresses still must not end up anywhere: an address is
only the input of a hash whose key is random per process, and the counts are in memory
(``ctx.state``). Never logged and never written to the database.
"""

from __future__ import annotations

import hashlib
import secrets
from collections.abc import Callable
from dataclasses import dataclass

from usir_synapse.common.ratelimit import Limit, RateLimitedError, address_key
from usir_synapse.common.state import StateStore

#: A /48 of IPv6 addresses gets as much as this many callers. Tunnel brokers and hosting
#: companies hand out whole /48s, so that counting each of its 65536 /64s alone would be
#: no limit; and unrelated servers of one hosting company can share one, so it gets more
#: than a single caller.
CALLERS_PER_SITE = 4


@dataclass(frozen=True)
class Budget:
    """``amount`` in every ``window_ms``, which begins with the first that is spent."""

    amount: int
    window_ms: int


@dataclass(frozen=True)
class Caller:
    """What a caller counts against, never its address."""

    #: Its address. An IPv6 address counts by its /64: one host usually has a whole one.
    host: str
    #: The /48 of an IPv6 address.
    site: str | None = None

    @property
    def shares(self) -> tuple[tuple[str, int], ...]:
        """Each of them, with how many callers' shares it has."""
        if self.site is None:
            return ((self.host, 1),)
        return ((self.host, 1), (self.site, CALLERS_PER_SITE))


class Callers:
    """Turns addresses into ``Caller``s and counts what each of them does."""

    def __init__(self, store: StateStore, clock_ms: Callable[[], int]) -> None:
        self._store = store
        self._clock_ms = clock_ms
        self._secret = secrets.token_bytes(32)

    def of(self, address: str) -> Caller:
        counted = address_key(address)
        family, _, prefix = counted.partition(b":")
        site = self._key(b"site:" + prefix[:6]) if family == b"6" else None
        return Caller(self._key(counted), site)

    def _key(self, value: bytes) -> str:
        return hashlib.blake2b(value, key=self._secret, digest_size=16).hexdigest()

    async def take(self, name: str, caller: Caller, limit: Limit) -> None:
        """Counts one action of kind ``name``; raises ``RateLimitedError`` when the caller
        has none left. Its own share comes first, so that a caller over it does not use up
        what its /48 has."""
        for key, shares in caller.shares:
            wait_ms = await self._store.take(
                f"callers:{name}:{key}",
                rate_per_s=limit.per_second * shares,
                burst=limit.burst * shares,
                cost=1,
                now_ms=self._clock_ms(),
            )
            if wait_ms:
                raise RateLimitedError(wait_ms)

    async def check_left(self, name: str, caller: Caller, budget: Budget) -> None:
        """Raises ``RateLimitedError`` when the caller has spent its budget."""
        now = self._clock_ms()
        for key, shares in caller.shares:
            counter = f"callers:{name}:{key}"
            if await self._store.get(counter, now_ms=now) >= budget.amount * shares:
                raise RateLimitedError(await self._store.expires_in_ms(counter, now_ms=now))

    async def spend(self, name: str, caller: Caller, amount: int, budget: Budget) -> None:
        """Counts ``amount``, whether or not that much is left: for what is only known when
        it is too late to refuse. ``check_left`` then refuses until the window is over."""
        now = self._clock_ms()
        for key, _ in caller.shares:
            await self._store.incr(
                f"callers:{name}:{key}", amount=amount, ttl_ms=budget.window_ms, now_ms=now
            )
