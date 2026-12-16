# SPDX-License-Identifier: AGPL-3.0-only
"""Single-use random values the server hands out: key-login challenges, OIDC server nonces.

Kept in the database rather than in memory, so that a value stays single-use across a
restart and cannot be pushed out of a full in-memory store. The table holds only a
SHA-256 of each value, so reading it gives nothing to answer with, and nothing about
who asked. Rows expire after minutes and are swept periodically.
"""

from __future__ import annotations

import hashlib
import secrets
from collections.abc import Callable
from typing import Any

from usir_synapse.common.migrations import DatabaseRunner

NONCE_BYTES = 32


def _digest(purpose: str, nonce: bytes) -> str:
    return hashlib.sha256(purpose.encode("ascii") + b"\x00" + nonce).hexdigest()


class Nonces:
    def __init__(self, db: DatabaseRunner, clock_ms: Callable[[], int]) -> None:
        self._db = db
        self._clock_ms = clock_ms

    async def issue(self, purpose: str, ttl_ms: int) -> tuple[bytes, int]:
        """A new random value for ``purpose``, and when it expires."""
        nonce = secrets.token_bytes(NONCE_BYTES)
        expires_ts = self._clock_ms() + ttl_ms
        await self._db.run_db_interaction(
            "usir_auth_nonce_issue", _issue_txn, _digest(purpose, nonce), purpose, expires_ts
        )
        return nonce, expires_ts

    async def is_valid(self, purpose: str, nonce: bytes) -> bool:
        """Whether ``nonce`` could still be consumed (it is not used up by asking)."""
        return bool(
            await self._db.run_db_interaction(
                "usir_auth_nonce_check",
                _check_txn,
                _digest(purpose, nonce),
                purpose,
                self._clock_ms(),
            )
        )

    async def consume(self, purpose: str, nonce: bytes) -> bool:
        """Use ``nonce`` up. True exactly once per issued, unexpired value."""
        return bool(
            await self._db.run_db_interaction(
                "usir_auth_nonce_consume",
                _consume_txn,
                _digest(purpose, nonce),
                purpose,
                self._clock_ms(),
            )
        )

    async def use_once(self, purpose: str, nonce: bytes, expires_ts: int) -> bool:
        """Remember a value the server did not issue (a signed login link) as used.

        True the first time; the row stays until ``expires_ts``, when the value would
        be refused anyway.
        """
        return bool(
            await self._db.run_db_interaction(
                "usir_auth_nonce_use_once",
                _use_once_txn,
                _digest(purpose, nonce),
                purpose,
                expires_ts,
            )
        )

    async def sweep(self) -> int:
        return int(
            await self._db.run_db_interaction("usir_auth_nonce_sweep", _sweep_txn, self._clock_ms())
        )


def _issue_txn(txn: Any, digest: str, purpose: str, expires_ts: int) -> None:
    txn.execute(
        "INSERT INTO usir_auth_nonces (nonce_hash, purpose, expires_ts) VALUES (?, ?, ?)",
        (digest, purpose, expires_ts),
    )


def _check_txn(txn: Any, digest: str, purpose: str, now: int) -> bool:
    txn.execute(
        "SELECT 1 FROM usir_auth_nonces WHERE nonce_hash = ? AND purpose = ? AND expires_ts > ?",
        (digest, purpose, now),
    )
    return txn.fetchone() is not None


def _consume_txn(txn: Any, digest: str, purpose: str, now: int) -> bool:
    txn.execute(
        "DELETE FROM usir_auth_nonces WHERE nonce_hash = ? AND purpose = ? AND expires_ts > ?",
        (digest, purpose, now),
    )
    return int(txn.rowcount) == 1


def _use_once_txn(txn: Any, digest: str, purpose: str, expires_ts: int) -> bool:
    txn.execute(
        "INSERT INTO usir_auth_nonces (nonce_hash, purpose, expires_ts) VALUES (?, ?, ?)"
        " ON CONFLICT (nonce_hash) DO NOTHING",
        (digest, purpose, expires_ts),
    )
    return int(txn.rowcount) == 1


def _sweep_txn(txn: Any, now: int) -> int:
    txn.execute("DELETE FROM usir_auth_nonces WHERE expires_ts <= ?", (now,))
    return int(txn.rowcount)
