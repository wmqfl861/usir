# SPDX-License-Identifier: AGPL-3.0-only
"""Key identities: accounts that prove themselves with an Ed25519 key.

The formats are in contracts/formats/identity.md and account-id.md.

The account ID comes from the root public key (``@k...``), so the same key gives the
same ID on every server. Registration sends only the root public key and a signature
over a challenge, never an identity declaration. A login signs a fresh challenge with
the current key::

    {"v": 1, "ctx": "usir:key-login:v1", "server_name": <this server>,
     "challenge": <from /auth/key/challenge>, "ts": <now>, "sig": ...}

The server checks the signature strictly (common.signing), that ``server_name`` is its
own, that ``ts`` is within ``MAX_SKEW_MS``, and uses the challenge up, so an answer
works once and on one server only.

``usir_auth_keys`` keeps every key the account has had, the root at position 0. Only
the key at the highest position logs in; the older ones answer
``USIR_AUTH_KEY_SUPERSEDED``. Rotation (a later step) adds the next position, and the
unique (user_id, position) pair makes the first statement from a key the only one.
"""

from __future__ import annotations

from collections.abc import Callable
from dataclasses import dataclass
from typing import Any

from usir_synapse.auth.ids import PUBLIC_KEY_BYTES, key_localpart
from usir_synapse.common import signing
from usir_synapse.common.error_codes import USIR_AUTH_KEY_SIGNATURE_INVALID
from usir_synapse.common.errors import UsirError
from usir_synapse.common.migrations import DatabaseRunner

LOGIN_CTX = "usir:key-login:v1"
CHALLENGE_PURPOSE = "key-login"
CHALLENGE_BYTES = 32
CHALLENGE_TTL_MS = 5 * 60 * 1000
#: How far the signed ``ts`` may be from the server's clock.
MAX_SKEW_MS = 10 * 60 * 1000


@dataclass(frozen=True)
class KeyLogin:
    """A key-login signature that passed every check except the challenge's single use."""

    public_key: bytes
    challenge: bytes


@dataclass(frozen=True)
class KeyAccount:
    user_id: str
    current_key: bytes
    position: int


def check_signature(signature: Any, public_key: bytes, server_name: str, now_ms: int) -> KeyLogin:
    """Check a key-login signature object, or raise ``USIR_AUTH_KEY_SIGNATURE_INVALID``."""
    if not isinstance(signature, dict):
        raise UsirError(USIR_AUTH_KEY_SIGNATURE_INVALID, "signature must be an object")
    try:
        signing.verify(signature, LOGIN_CTX, public_key)
    except signing.SignatureError as e:
        raise UsirError(USIR_AUTH_KEY_SIGNATURE_INVALID, f"signature: {e.reason}") from None
    if set(signature) != {"v", "ctx", "server_name", "challenge", "ts", "sig"}:
        raise UsirError(USIR_AUTH_KEY_SIGNATURE_INVALID, "signature has other fields")
    if signature["v"] != 1 or isinstance(signature["v"], bool):
        raise UsirError(USIR_AUTH_KEY_SIGNATURE_INVALID, "unknown signature version")
    if signature["server_name"] != server_name:
        raise UsirError(USIR_AUTH_KEY_SIGNATURE_INVALID, "signed for another server")
    ts = signature["ts"]
    if not isinstance(ts, int) or isinstance(ts, bool) or abs(ts - now_ms) > MAX_SKEW_MS:
        raise UsirError(USIR_AUTH_KEY_SIGNATURE_INVALID, "signature time is off")
    try:
        challenge = signing.b64url_decode(signature["challenge"])
    except ValueError:
        challenge = b""
    if len(challenge) != CHALLENGE_BYTES:
        raise UsirError(USIR_AUTH_KEY_SIGNATURE_INVALID, "bad challenge")
    return KeyLogin(public_key, challenge)


class KeyStore:
    def __init__(self, db: DatabaseRunner, clock_ms: Callable[[], int]) -> None:
        self._db = db
        self._clock_ms = clock_ms

    async def account(self, user_id: str) -> KeyAccount | None:
        return await self._db.run_db_interaction("usir_auth_key_account", _account_txn, user_id)

    async def owner_of(self, public_key: bytes) -> tuple[str, int] | None:
        """The account that has (or had) this key, and the key's position."""
        return await self._db.run_db_interaction(
            "usir_auth_key_owner", _owner_txn, signing.b64url(public_key)
        )

    async def add_root(self, user_id: str, root_key: bytes) -> None:
        """Record the root key of a new key identity; nothing if it is already there."""
        if len(root_key) != PUBLIC_KEY_BYTES or user_id[1:].split(":", 1)[0] != key_localpart(
            root_key
        ):
            raise ValueError("the root key does not belong to this account ID")
        await self._db.run_db_interaction(
            "usir_auth_key_add_root",
            _add_root_txn,
            user_id,
            signing.b64url(root_key),
            self._clock_ms(),
        )

    async def forget(self, user_id: str) -> None:
        await self._db.run_db_interaction("usir_auth_key_forget", _forget_txn, user_id)


def _account_txn(txn: Any, user_id: str) -> KeyAccount | None:
    txn.execute(
        "SELECT public_key, position FROM usir_auth_keys WHERE user_id = ?"
        " ORDER BY position DESC LIMIT 1",
        (user_id,),
    )
    row = txn.fetchone()
    if row is None:
        return None
    return KeyAccount(user_id, signing.b64url_decode(str(row[0])), int(row[1]))


def _owner_txn(txn: Any, public_key: str) -> tuple[str, int] | None:
    txn.execute("SELECT user_id, position FROM usir_auth_keys WHERE public_key = ?", (public_key,))
    row = txn.fetchone()
    return None if row is None else (str(row[0]), int(row[1]))


def _add_root_txn(txn: Any, user_id: str, public_key: str, now: int) -> None:
    txn.execute("SELECT 1 FROM usir_auth_keys WHERE user_id = ? AND position = 0", (user_id,))
    if txn.fetchone() is not None:
        return
    txn.execute(
        "INSERT INTO usir_auth_keys (public_key, user_id, position, statement, created_ts)"
        " VALUES (?, ?, 0, NULL, ?)",
        (public_key, user_id, now),
    )


def _forget_txn(txn: Any, user_id: str) -> None:
    txn.execute("DELETE FROM usir_auth_keys WHERE user_id = ?", (user_id,))
