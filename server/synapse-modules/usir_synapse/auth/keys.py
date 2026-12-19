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

``usir_auth_keys`` keeps every key the account has had, the root at position 0, each
rotation one position up with the statement that introduced the key. Only the key at
the highest position logs in; the older ones answer ``USIR_AUTH_KEY_SUPERSEDED``. A
rotation (rotation.py) submits a proof of possession signed by the new key that carries
the rotation statement signed by the current key (identity.md "持有证明"), checked in its
7 steps by ``check_rotation_proof``; the unique (user_id, position) pair makes the first
statement from a key the only one, and the primary key on ``public_key`` keeps a key
this server has recorded for any account from coming back.

Whatever a key earns, a login grant or a second verification's credential, is recorded
in a transaction that first takes the row of that key (``hold_current_txn``) and checks
that it is still the current one. A rotation takes the same row before it adds the new
key and drops what the old key earned, so the two never overlap: either the grant is
there for the rotation to drop, or the key is no longer current and nothing is issued.
"""

from __future__ import annotations

from collections.abc import Callable
from dataclasses import dataclass
from typing import Any, NoReturn

from usir_synapse.auth.ids import PUBLIC_KEY_BYTES, key_localpart
from usir_synapse.common import signing
from usir_synapse.common.error_codes import (
    USIR_AUTH_KEY_ROTATION_CONFLICT,
    USIR_AUTH_KEY_ROTATION_INVALID,
    USIR_AUTH_KEY_SIGNATURE_INVALID,
)
from usir_synapse.common.errors import UsirError
from usir_synapse.common.migrations import DatabaseRunner

LOGIN_CTX = "usir:key-login:v1"
REAUTH_CTX = "usir:key-reauth:v1"
LOGIN_FIELDS = frozenset({"v", "ctx", "server_name", "challenge", "ts", "sig"})
REAUTH_FIELDS = frozenset({"v", "ctx", "server_name", "reauth_id", "purpose", "ts", "sig"})
ROTATION_CTX = "usir:key-rotation:v1"
PROOF_CTX = "usir:key-rotation-proof:v1"
ROTATION_FIELDS = frozenset({"v", "ctx", "prev_key", "new_key", "ts", "sig"})
PROOF_FIELDS = frozenset({"v", "ctx", "server_name", "rotation", "ts", "sig"})
#: Rotation statements a chain holds at most (identity.md): the root, then 64 more keys.
MAX_CHAIN = 64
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


@dataclass(frozen=True)
class Rotation:
    """A rotation whose proof passed the 7 steps: ``statement`` exactly as submitted."""

    prev_key: bytes
    new_key: bytes
    statement: dict[str, Any]


def refuse(reason: str) -> NoReturn:
    """``USIR_AUTH_KEY_SIGNATURE_INVALID``; ``reason`` is a reason code of the vectors."""
    raise UsirError(USIR_AUTH_KEY_SIGNATURE_INVALID, f"signature: {reason}")


def refuse_rotation(reason: str) -> NoReturn:
    """``USIR_AUTH_KEY_ROTATION_INVALID``, the message ending with the reason code of the
    vectors (identity/rotation-proof.json) or of the server's own bookkeeping."""
    raise UsirError(USIR_AUTH_KEY_ROTATION_INVALID, f"rotation: {reason}")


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


class _BadRotation(Exception):
    """The rotation statement inside a proof failed one of its own checks."""


def _public_key(value: Any) -> bytes | None:
    try:
        return signing.decode_public_key(value)
    except signing.SignatureError:
        return None


def _valid_ts(value: Any) -> bool:
    return _integer(value) and 0 <= value <= signing.MAX_SAFE_INTEGER


def _check_statement(statement: Any) -> tuple[bytes, bytes]:
    """A rotation statement on its own (identity.md "更换密钥的声明"), in its order: the
    object and canonical JSON's limits, ``ctx``, the version, the structure, the
    signature's encoding, the signature by ``prev_key``. Any fault is ``_BadRotation``."""
    if not isinstance(statement, dict):
        raise _BadRotation
    try:
        signing.check_limits(statement)
    except signing.SignatureError:
        raise _BadRotation from None
    if statement.get("ctx") != ROTATION_CTX:
        raise _BadRotation
    version = statement.get("v")
    if _integer(version) and version > 1:
        raise _BadRotation
    if set(statement) != ROTATION_FIELDS or version != 1 or not _integer(version):
        raise _BadRotation
    prev_key = _public_key(statement["prev_key"])
    new_key = _public_key(statement["new_key"])
    if (
        prev_key is None
        or new_key is None
        or prev_key == new_key
        or not _valid_ts(statement["ts"])
        or not isinstance(statement["sig"], str)
    ):
        raise _BadRotation
    try:
        signing.verify(statement, ROTATION_CTX, prev_key)
    except signing.SignatureError:
        raise _BadRotation from None
    return prev_key, new_key


def check_rotation_proof(proof: Any, server_name: str, current_key: bytes, now_ms: int) -> Rotation:
    """A proof of possession with its rotation, the 7 steps of identity.md ("持有证明"),
    for an account whose current key is ``current_key``.

    Step 6 (the rotation does not start at the current key) is
    ``USIR_AUTH_KEY_ROTATION_CONFLICT``: the same or another rotation from that key may
    have been accepted already. Every other step is ``USIR_AUTH_KEY_ROTATION_INVALID``.
    """
    # 1. A JSON object within the limits of canonical JSON, the ctx, the version.
    if not isinstance(proof, dict):
        refuse_rotation("malformed")
    try:
        signing.check_limits(proof)
    except signing.SignatureError:
        refuse_rotation("malformed")
    if proof.get("ctx") != PROOF_CTX:
        refuse_rotation("wrong_ctx")
    version = proof.get("v")
    if _integer(version) and version > 1:
        refuse_rotation("unsupported_version")
    # 2. Exactly the fields, each with a valid value.
    if (
        set(proof) != PROOF_FIELDS
        or version != 1
        or not _integer(version)
        or not isinstance(proof["server_name"], str)
        or not isinstance(proof["rotation"], dict)
        or not _valid_ts(proof["ts"])
        or not isinstance(proof["sig"], str)
    ):
        refuse_rotation("malformed")
    # 3. The rotation statement, as one received on its own.
    try:
        prev_key, new_key = _check_statement(proof["rotation"])
    except _BadRotation:
        refuse_rotation("bad_rotation")
    # 4. The signature: its encoding, then the new key.
    try:
        signing.verify(proof, PROOF_CTX, new_key)
    except signing.SignatureError as e:
        refuse_rotation(e.reason)
    # 5. This server.
    if proof["server_name"] != server_name:
        refuse_rotation("wrong_server")
    # 6. From the account's current key.
    if prev_key != current_key:
        raise UsirError(USIR_AUTH_KEY_ROTATION_CONFLICT, "rotation: wrong_prev_key")
    # 7. The time.
    if abs(int(proof["ts"]) - now_ms) > MAX_SKEW_MS:
        refuse_rotation("ts_out_of_range")
    return Rotation(prev_key, new_key, dict(proof["rotation"]))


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
        """Drop the keys of a deactivated account, the positions of its devices and a
        rotation whose logouts were not done (Synapse logged every device out)."""
        await self._db.run_db_interaction("usir_auth_key_forget", _forget_txn, user_id)

    async def current_devices(self, user_id: str) -> set[str]:
        """The devices that logged in with the account's current key, or asked for the
        rotation that made it current."""
        return set(
            await self._db.run_db_interaction(
                "usir_auth_key_current_devices", _current_devices_txn, user_id
            )
        )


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
    txn.execute("DELETE FROM usir_auth_key_devices WHERE user_id = ?", (user_id,))
    txn.execute("DELETE FROM usir_auth_rotations WHERE user_id = ?", (user_id,))


def _current_position_txn(txn: Any, user_id: str) -> int | None:
    txn.execute("SELECT MAX(position) FROM usir_auth_keys WHERE user_id = ?", (user_id,))
    row = txn.fetchone()
    return None if row is None or row[0] is None else int(row[0])


def hold_current_txn(txn: Any, user_id: str, position: int) -> bool:
    """Whether the key at ``position`` is still the account's current key, holding its
    row until the transaction ends. Run it first in a transaction that records something
    the key earned: a rotation takes the same row (``rotate_txn``), so PostgreSQL makes
    one of the two wait and retries it (Synapse retries a serialization failure), and
    SQLite runs one transaction at a time anyway."""
    txn.execute(
        "UPDATE usir_auth_keys SET position = position WHERE user_id = ? AND position = ?",
        (user_id, position),
    )
    if int(txn.rowcount) != 1:
        return False
    return _current_position_txn(txn, user_id) == position


def record_device_txn(txn: Any, user_id: str, device_id: str) -> None:
    """The device logs in with the account's current key (a key grant is being used)."""
    position = _current_position_txn(txn, user_id)
    if position is None:
        return
    txn.execute(
        "INSERT INTO usir_auth_key_devices (user_id, device_id, position) VALUES (?, ?, ?)"
        " ON CONFLICT (user_id, device_id) DO UPDATE SET position = excluded.position",
        (user_id, device_id, position),
    )


def rotate_txn(txn: Any, user_id: str, rotation: Rotation, now: int) -> tuple[str | None, int]:
    """Add the rotation's new key one position above the current one, if the current key
    is still its ``prev_key``. Returns ``(None, new position)``, or the reason for a
    refusal: ``not_a_key_identity``, ``wrong_prev_key``, ``chain_full`` or ``known_key``.

    The current key's row is taken first, as ``hold_current_txn`` does: grants and
    credentials the old key earned are either committed before (and the caller drops
    them in this transaction) or refused after."""
    txn.execute(
        "SELECT public_key, position FROM usir_auth_keys WHERE user_id = ?"
        " ORDER BY position DESC LIMIT 1",
        (user_id,),
    )
    row = txn.fetchone()
    if row is None:
        return "not_a_key_identity", -1
    current, position = str(row[0]), int(row[1])
    txn.execute("UPDATE usir_auth_keys SET position = position WHERE public_key = ?", (current,))
    if signing.b64url_decode(current) != rotation.prev_key:
        return "wrong_prev_key", position
    if position >= MAX_CHAIN:
        return "chain_full", position
    new_key = signing.b64url(rotation.new_key)
    txn.execute("SELECT 1 FROM usir_auth_keys WHERE public_key = ?", (new_key,))
    if txn.fetchone() is not None:
        return "known_key", position
    statement = signing.canonical_json(rotation.statement).decode("utf-8")
    txn.execute(
        "INSERT INTO usir_auth_keys (public_key, user_id, position, statement, created_ts)"
        " VALUES (?, ?, ?, ?, ?) ON CONFLICT DO NOTHING",
        (new_key, user_id, position + 1, statement, now),
    )
    if int(txn.rowcount) != 1:
        # Another account took the key meanwhile (the position is held above).
        return "known_key", position
    return None, position + 1


def _current_devices_txn(txn: Any, user_id: str) -> list[str]:
    txn.execute(
        "SELECT device_id FROM usir_auth_key_devices WHERE user_id = ? AND position >="
        " (SELECT MAX(position) FROM usir_auth_keys WHERE user_id = ?)",
        (user_id, user_id),
    )
    return [str(device_id) for (device_id,) in txn.fetchall()]
