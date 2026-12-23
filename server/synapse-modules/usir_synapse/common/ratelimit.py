# SPDX-License-Identifier: AGPL-3.0-only
"""Rate limits by source address for the ``auth`` and ``public`` APIs.

Counted in memory only (``StateStore``), never logged and never written to the
database. An IPv6 address counts by its /64 prefix, because one subscriber usually
gets a whole /64, and with the other addresses of its /48 (``SHARES_OF_A_48``). The
address is not kept as such: buckets are keyed by a keyed hash that changes with every
process start.
"""

from __future__ import annotations

import hashlib
import ipaddress
import secrets
from collections.abc import Callable
from dataclasses import dataclass

from synapse.module_api.errors import Codes, SynapseError

from usir_synapse.common.errors import retry_after_header
from usir_synapse.common.state import StateStore

#: What all addresses of an IPv6 /48 get together, in limits of a single /64. Tunnel
#: brokers and hosting companies hand out a whole /48, which has 65536 of them: counting
#: only each would be no limit. Not fewer, because a mobile network gives every phone a
#: /64 of its own, and thousands of phones can come out of one /48.
SHARES_OF_A_48 = 16


@dataclass(frozen=True)
class Limit:
    """``burst`` actions at once, refilled at ``per_second``."""

    per_second: float
    burst: int

    def __post_init__(self) -> None:
        if self.per_second <= 0 or self.burst < 1:
            raise ValueError("per_second and burst must be positive")


class RateLimitedError(SynapseError):
    """HTTP 429 M_LIMIT_EXCEEDED with ``retry_after_ms``, the standard Matrix shape."""

    def __init__(
        self, retry_after_ms: int, msg: str = "Too many requests from this address"
    ) -> None:
        super().__init__(
            429,
            msg,
            errcode=Codes.LIMIT_EXCEEDED,
            additional_fields={"retry_after_ms": retry_after_ms},
            headers=retry_after_header(retry_after_ms),
        )
        self.retry_after_ms = retry_after_ms


def address_key(address: str) -> bytes:
    """The part of an address that is counted: an IPv4 address, or an IPv6 /64 prefix.

    IPv4-mapped IPv6 addresses count as their IPv4 address. Anything that is not an IP
    address (a UNIX socket, a test client) counts as itself.
    """
    try:
        ip = ipaddress.ip_address(address.split("%", 1)[0])
    except ValueError:
        return b"other:" + address.encode("utf-8", "replace")
    if isinstance(ip, ipaddress.IPv6Address) and ip.ipv4_mapped is not None:
        ip = ip.ipv4_mapped
    if isinstance(ip, ipaddress.IPv4Address):
        return b"4:" + ip.packed
    return b"6:" + ip.packed[:8]


class AddressRateLimiter:
    """``await limiter.check("auth.code", address, Limit(0.2, 5))`` raises ``RateLimitedError``."""

    def __init__(self, store: StateStore, clock_ms: Callable[[], int]) -> None:
        self._store = store
        self._clock_ms = clock_ms
        self._secret = secrets.token_bytes(32)

    async def check(self, name: str, address: str, limit: Limit) -> None:
        """Count one action of kind ``name`` from ``address``; raise when over ``limit``."""
        counted = address_key(address)
        await self._take(name, counted, limit, 1)
        # Only then the /48: an address over its own limit uses nothing up for the others.
        if counted.startswith(b"6:"):
            await self._take(name, b"48:" + counted[2:8], limit, SHARES_OF_A_48)

    async def _take(self, name: str, counted: bytes, limit: Limit, shares: int) -> None:
        digest = hashlib.blake2b(counted, key=self._secret, digest_size=16)
        wait_ms = await self._store.take(
            f"ratelimit:{name}:{digest.hexdigest()}",
            rate_per_s=limit.per_second * shares,
            burst=limit.burst * shares,
            cost=1,
            now_ms=self._clock_ms(),
        )
        if wait_ms:
            raise RateLimitedError(wait_ms)
