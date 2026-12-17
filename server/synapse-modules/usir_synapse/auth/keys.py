# SPDX-License-Identifier: AGPL-3.0-only
"""Key identities: accounts that prove themselves with an Ed25519 key.

The formats are in contracts/formats/identity.md and account-id.md.

The account ID comes from the root public key (``@k...``), so the same key gives the
same ID on every server. Registration sends only the root public key and a signature
over a challenge, never an identity declaration. A login signs a fresh challenge with
the current key::

    {"v": 1, "ctx": "usir:key-login:v1", "server_name": <this server>,
     "challenge": <from /auth/key/challenge>, "ts": <now>, "sig": ...}

A second verification (reauth.py) signs its own object, with the ``reauth_id`` of
``/auth/reauth/start`` and the purpose given there::

    {"v": 1, "ctx": "usir:key-reauth:v1", "server_name": <this server>,
     "reauth_id": <from /auth/reauth/start>, "purpose": "deactivate", "ts": <now>, "sig": ...}

The two never stand in for each other: their ``ctx`` differ. The server checks them
in the order of identity.md ("密钥登录的签名", "二次验证的签名"): the object within the
limits of canonical JSON, ``ctx``, the version (a larger one is ``unsupported_version``),
exactly the fields with valid values, the signature (common.signing, strictly), its own
``server_name``, the challenge or ``reauth_id`` it issued (and for a second verification
the purpose), and ``ts`` within ``MAX_SKEW_MS``. A challenge and a ``reauth_id`` are used
up, so an answer works once and on one server only. Every refusal is
``USIR_AUTH_KEY_SIGNATURE_INVALID``; its message ends with the reason code of the test
vectors (contracts/testvectors/identity/), never with a value from the request.

``usir_auth_keys`` keeps every key the account has had, the root at position 0. Only
the key at the highest position logs in; the older ones answer
``USIR_AUTH_KEY_SUPERSEDED``. Rotation (a later step) adds the next position, and the
unique (user_id, position) pair makes the first statement from a key the only one.
"""

from __future__ import annotations

from collections.abc import Callable
from dataclasses import dataclass
from typing import Any, NoReturn

from usir_synapse.auth.ids import PUBLIC_KEY_BYTES, key_localpart
from usir_synapse.common import signing
from usir_synapse.common.error_codes import USIR_AUTH_KEY_SIGNATURE_INVALID
from usir_synapse.common.errors import UsirError
from usir_synapse.common.migrations import DatabaseRunner

LOGIN_CTX = "usir:key-login:v1"
REAUTH_CTX = "usir:key-reauth:v1"
LOGIN_FIELDS = frozenset({"v", "ctx", "server_name", "challenge", "ts", "sig"})
REAUTH_FIELDS = frozenset({"v", "ctx", "server_name", "reauth_id", "purpose", "ts", "sig"})
CHALLENGE_PURPOSE = "key-login"
CHALLENGE_BYTES = 32
CHALLENGE_TTL_MS = 5 * 60 * 1000
#: How far the signed ``ts`` may be from the server's clock; exactly this far passes.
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


def refuse(reason: str) -> NoReturn:
    """``USIR_AUTH_KEY_SIGNATURE_INVALID``; ``reason`` is a reason code of the vectors."""
    raise UsirError(USIR_AUTH_KEY_SIGNATURE_INVALID, f"signature: {reason}")


def _integer(value: Any) -> bool:
    return isinstance(value, int) and not isinstance(value, bool)


def _random_32(value: Any) -> bytes | None:
    """32 bytes in strict base64url, or None."""
    try:
        decoded = signing.b64url_decode(value)
    except ValueError:
        return None
    return decoded if len(decoded) == CHALLENGE_BYTES else None


def _checked(
    signature: Any,
    ctx: str,
    fields: frozenset[str],
    public_key: bytes,
    server_name: str,
    valid: Callable[[dict[str, Any]], bool],
) -> dict[str, Any]:
    """Steps 1 to 4 of both signatures: the object, its fields, the signature, the server.

    ``valid`` checks the fields of this kind of signature (step 2)."""
    # 1. A JSON object within the limits of canonical JSON, the ctx, the version.
    if not isinstance(signature, dict):
        refuse("malformed")
    try:
        signing.check_limits(signature)
    except signing.SignatureError:
        refuse("malformed")
    if signature.get("ctx") != ctx:
        refuse("wrong_ctx")
    version = signature.get("v")
    if _integer(version) and version > 1:
        refuse("unsupported_version")
    # 2. Exactly the fields, each with a valid value.
    ts = signature.get("ts")
    if (
        set(signature) != fields
        or version != 1
        or not _integer(version)
        or not isinstance(signature["server_name"], str)
        or not (_integer(ts) and 0 <= ts <= signing.MAX_SAFE_INTEGER)
        or not isinstance(signature["sig"], str)
        or not valid(signature)
    ):
        refuse("malformed")
    # 3. The signature: its encoding, then the key.
    try:
        signing.verify(signature, ctx, public_key)
    except signing.SignatureError as e:
        refuse(e.reason)
    # 4. This server.
    if signature["server_name"] != server_name:
        refuse("wrong_server")
    return signature


def check_time(signature: dict[str, Any], now_ms: int) -> None:
    """The last step: ``ts`` at most ``MAX_SKEW_MS`` from the server's clock."""
    if abs(int(signature["ts"]) - now_ms) > MAX_SKEW_MS:
        refuse("ts_out_of_range")


def check_signature(signature: Any, public_key: bytes, server_name: str, now_ms: int) -> KeyLogin:
    """A key-login signature, steps 1 to 4 and 6 of identity.md; the caller uses the
    challenge up (step 5, ``wrong_challenge``)."""
    checked = _checked(
        signature,
        LOGIN_CTX,
        LOGIN_FIELDS,
        public_key,
        server_name,
        lambda s: _random_32(s["challenge"]) is not None,
    )
    check_time(checked, now_ms)
    return KeyLogin(public_key, signing.b64url_decode(checked["challenge"]))


def check_reauth_signature(
    signature: Any,
    public_key: bytes,
    server_name: str,
    *,
    reauth_id: str,
    purpose: str,
    now_ms: int,
) -> None:
    """A second-verification signature, the 7 steps of identity.md, for the open
    verification ``reauth_id`` (issued for this account, unused, unexpired) and the
    ``purpose`` it was started with. The caller uses ``reauth_id`` up afterwards."""
    checked = _checked(
        signature,
        REAUTH_CTX,
        REAUTH_FIELDS,
        public_key,
        server_name,
        lambda s: _random_32(s["reauth_id"]) is not None and isinstance(s["purpose"], str),
    )
    if checked["reauth_id"] != reauth_id:
        refuse("wrong_reauth_id")
    if checked["purpose"] != purpose:
        refuse("wrong_purpose")
    check_time(checked, now_ms)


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
