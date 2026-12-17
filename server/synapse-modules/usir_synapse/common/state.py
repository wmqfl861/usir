# SPDX-License-Identifier: AGPL-3.0-only
"""The module's in-memory state, behind one replaceable interface.

Counters that must not be written to disk (rate limits by address, registration
attempts, ...) live here. The first version runs in one Synapse process and keeps
everything in memory; a deployment with several processes replaces ``MemoryStateStore``
with a shared store implementing the same ``StateStore`` protocol, without touching
the callers. Nothing in here is ever logged or persisted.
"""

from __future__ import annotations

import math
from collections import OrderedDict
from dataclasses import dataclass
from typing import Protocol

#: Upper bound on the number of keys kept in memory. The oldest entries are dropped
#: first, so a flood of new keys cannot exhaust memory; it can only forget old ones.
DEFAULT_MAX_ENTRIES = 200_000


class StateStore(Protocol):
    async def take(self, key: str, *, rate_per_s: float, burst: int, cost: int, now_ms: int) -> int:
        """Token bucket: take ``cost`` tokens from bucket ``key``.

        The bucket holds at most ``burst`` tokens and refills at ``rate_per_s``.
        Returns 0 when the tokens were taken, otherwise the milliseconds until they
        would be available (nothing is taken then).
        """

    async def incr(self, key: str, *, amount: int, ttl_ms: int, now_ms: int) -> int:
        """Add ``amount`` to a counter that expires ``ttl_ms`` after its first increment."""

    async def get(self, key: str, *, now_ms: int) -> int:
        """Current value of a counter, 0 when unset or expired."""

    async def expires_in_ms(self, key: str, *, now_ms: int) -> int:
        """Milliseconds until a counter expires, 0 when unset or expired."""

    async def delete(self, key: str) -> None:
        """Forget a bucket or counter."""


@dataclass
class _Bucket:
    tokens: float
    updated_ms: int


@dataclass
class _Counter:
    value: int
    expires_ms: int


class MemoryStateStore:
    """``StateStore`` for a single process. Not thread-safe; Synapse runs it on the reactor."""

    def __init__(self, max_entries: int = DEFAULT_MAX_ENTRIES) -> None:
        if max_entries < 1:
            raise ValueError("max_entries must be positive")
        self._max_entries = max_entries
        self._entries: OrderedDict[str, _Bucket | _Counter] = OrderedDict()

    def __len__(self) -> int:
        return len(self._entries)

    def _put(self, key: str, entry: _Bucket | _Counter) -> None:
        self._entries[key] = entry
        self._entries.move_to_end(key)
        while len(self._entries) > self._max_entries:
            self._entries.popitem(last=False)

    async def take(self, key: str, *, rate_per_s: float, burst: int, cost: int, now_ms: int) -> int:
        if rate_per_s <= 0 or burst < 1 or not 0 <= cost <= burst:
            raise ValueError("rate_per_s and burst must be positive and cost within 0..burst")
        entry = self._entries.get(key)
        if isinstance(entry, _Bucket):
            elapsed_s = max(0, now_ms - entry.updated_ms) / 1000
            tokens = min(float(burst), entry.tokens + elapsed_s * rate_per_s)
        else:
            tokens = float(burst)
        if tokens >= cost:
            self._put(key, _Bucket(tokens - cost, now_ms))
            return 0
        self._put(key, _Bucket(tokens, now_ms))
        return max(1, math.ceil((cost - tokens) / rate_per_s * 1000))

    async def incr(self, key: str, *, amount: int, ttl_ms: int, now_ms: int) -> int:
        if ttl_ms <= 0:
            raise ValueError("ttl_ms must be positive")
        entry = self._entries.get(key)
        if isinstance(entry, _Counter) and entry.expires_ms > now_ms:
            entry.value += amount
            self._entries.move_to_end(key)
            return entry.value
        self._put(key, _Counter(amount, now_ms + ttl_ms))
        return amount

    async def get(self, key: str, *, now_ms: int) -> int:
        entry = self._entries.get(key)
        if isinstance(entry, _Counter) and entry.expires_ms > now_ms:
            return entry.value
        return 0

    async def expires_in_ms(self, key: str, *, now_ms: int) -> int:
        entry = self._entries.get(key)
        if isinstance(entry, _Counter) and entry.expires_ms > now_ms:
            return entry.expires_ms - now_ms
        return 0

    async def delete(self, key: str) -> None:
        self._entries.pop(key, None)
