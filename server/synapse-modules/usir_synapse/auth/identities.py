# SPDX-License-Identifier: AGPL-3.0-only
"""Email addresses, phone numbers and third-party account IDs, kept only as keyed hashes.

The module finds an account by ``HMAC-SHA256(identity key, label || kind || value)`` and
never stores the value itself, nor registers it as a Matrix third-party ID: other users
cannot look it up, and a copy of the database gives nothing to search by without the
key. The key comes from the configuration (``identity_key`` or ``identity_key_path``)
and never goes into the database. A fingerprint of it does: starting with another key
is refused, because every address would quietly get a second account.

The same key hashes the email and SMS codes (codes.py) and goes into the hashes of login
passphrases (login_guard.py), so the database alone gives neither a code that is still
valid nor anything to try passphrases on.
"""

from __future__ import annotations

import base64
import binascii
import hashlib
import hmac
import re
import unicodedata
from collections.abc import Callable
from typing import Any, TypeVar

from usir_synapse.common.migrations import DatabaseRunner

IDENTITY_LABEL = b"usir:identity:v1"
CODE_LABEL = b"usir:code:v1"
PASSPHRASE_LABEL = b"usir:login-passphrase:v1"
FINGERPRINT_LABEL = b"usir:identity-key-id:v1"
#: How an identity was verified; ``key`` identities live in keys.py instead.
KINDS = ("email", "phone", "google", "apple")
MIN_KEY_BYTES = 32
META_FINGERPRINT = "identity_key_fingerprint"

MAX_EMAIL = 254
_LOCAL_RE = re.compile(r"[a-z0-9!#$%&'*+/=?^_`{|}~-]+(?:\.[a-z0-9!#$%&'*+/=?^_`{|}~-]+)*")
_LABEL_RE = re.compile(r"(?!-)[a-z0-9-]{1,63}(?<!-)")


class IdentityKeyMismatchError(RuntimeError):
    """The configured identity key is not the one the stored identities were made with."""


class SecretKey:
    """A secret of at least 32 bytes from the configuration, never shown in a repr."""

    def __init__(self, key: bytes) -> None:
        if len(key) < MIN_KEY_BYTES:
            raise ValueError(f"the key needs at least {MIN_KEY_BYTES} bytes")
        self._key = bytes(key)

    @classmethod
    def parse(cls: type[_K], text: str) -> _K:
        """Base64, standard or URL-safe, padding optional; whitespace is ignored."""
        compact = "".join(text.split()).replace("-", "+").replace("_", "/")
        compact += "=" * (-len(compact) % 4)
        try:
            raw = base64.b64decode(compact, validate=True)
        except (binascii.Error, ValueError):
            raise ValueError("the key must be base64") from None
        return cls(raw)


_K = TypeVar("_K", bound=SecretKey)


class IdentityKey(SecretKey):
    """The secret behind every identity hash and code hash."""

    def _mac(self, *parts: bytes) -> str:
        return hmac.new(self._key, b"\x00".join(parts), hashlib.sha256).hexdigest()

    def digest(self, kind: str, value: str) -> str:
        """The stored form of an identity: hex HMAC-SHA256 over label, kind and value."""
        if kind not in KINDS:
            raise ValueError(f"unknown identity kind {kind!r}")
        return self._mac(IDENTITY_LABEL, kind.encode("ascii"), value.encode("utf-8"))

    def code_hash(self, session_id: str, code: str) -> str:
        return self._mac(CODE_LABEL, session_id.encode("ascii"), code.encode("ascii"))

    def passphrase_mac(self, passphrase: str) -> bytes:
        """What the slow hash of a login passphrase is made from; not to be stored itself."""
        return self._mac(PASSPHRASE_LABEL, passphrase.encode("utf-8")).encode("ascii")

    @property
    def fingerprint(self) -> str:
        """Identifies the key without revealing it: safe to store and to compare."""
        return hashlib.sha256(FINGERPRINT_LABEL + b"\x00" + self._key).hexdigest()[:32]


def normalize_email(raw: str) -> str:
    """The canonical form of an address, or ``ValueError``.

    Lower case throughout, the domain in its ASCII (IDNA) form, one trailing dot of the
    domain dropped. Only dot-atom local parts: no quoted strings, comments or non-ASCII
    local parts, which few mail systems deliver anyway. Provider-specific aliases (dots
    and ``+tags`` at some providers) are left alone, as the provider defines them.
    """
    value = unicodedata.normalize("NFC", raw.strip())
    local, at, domain = value.rpartition("@")
    if not at or not local or not domain:
        raise ValueError("not an email address")
    local = local.lower()
    if len(local) > 64 or _LOCAL_RE.fullmatch(local) is None:
        raise ValueError("not an email address")
    if domain.endswith("."):
        domain = domain[:-1]
    try:
        ascii_domain = domain.encode("idna").decode("ascii").lower()
    except UnicodeError:
        raise ValueError("not an email address") from None
    labels = ascii_domain.split(".")
    if (
        len(labels) < 2
        or len(ascii_domain) > 253
        or not all(_LABEL_RE.fullmatch(label) for label in labels)
        or labels[-1].isdigit()
    ):
        raise ValueError("not an email address")
    address = f"{local}@{ascii_domain}"
    if len(address) > MAX_EMAIL:
        raise ValueError("not an email address")
    return address


class Identities:
    """Which account an identity hash belongs to (``usir_auth_identities``)."""

    def __init__(self, db: DatabaseRunner, clock_ms: Callable[[], int]) -> None:
        self._db = db
        self._clock_ms = clock_ms

    async def check_key(self, key: IdentityKey) -> None:
        """Remember the key's fingerprint, or refuse a key that differs from it."""
        stored = await self._db.run_db_interaction(
            "usir_auth_identity_key", _check_key_txn, key.fingerprint
        )
        if stored != key.fingerprint:
            raise IdentityKeyMismatchError(
                "auth: identity_key is not the key the stored identities were hashed with;"
                " restore the original key"
            )

    async def owner(self, kind: str, digest: str) -> str | None:
        return await self._db.run_db_interaction(
            "usir_auth_identity_owner", _owner_txn, kind, digest
        )

    async def claim(self, kind: str, digest: str, user_id: str) -> str:
        """Bind the identity to ``user_id`` unless it is bound already; returns the owner."""
        owner = await self._db.run_db_interaction(
            "usir_auth_identity_claim", _claim_txn, kind, digest, user_id, self._clock_ms()
        )
        return str(owner)

    async def release(self, kind: str, digest: str, user_id: str) -> None:
        """Undo a claim whose account could not be created."""
        await self._db.run_db_interaction(
            "usir_auth_identity_release", _release_txn, kind, digest, user_id
        )

    async def forget_user(self, user_id: str) -> int:
        """Drop every identity of an account (deactivation): the address can register anew."""
        return int(
            await self._db.run_db_interaction("usir_auth_identity_forget", _forget_txn, user_id)
        )

    async def digests_of(self, user_id: str) -> list[tuple[str, str]]:
        """Every identity of an account: its kind and its hash."""
        return list(
            await self._db.run_db_interaction("usir_auth_identity_digests", _digests_txn, user_id)
        )

    async def kinds_of(self, user_id: str) -> list[str]:
        return list(
            await self._db.run_db_interaction("usir_auth_identity_kinds", _kinds_txn, user_id)
        )


def _check_key_txn(txn: Any, fingerprint: str) -> str:
    """The stored fingerprint; the first process to start stores its own."""
    txn.execute(
        "INSERT INTO usir_auth_meta (name, value) VALUES (?, ?) ON CONFLICT (name) DO NOTHING",
        (META_FINGERPRINT, fingerprint),
    )
    txn.execute("SELECT value FROM usir_auth_meta WHERE name = ?", (META_FINGERPRINT,))
    row = txn.fetchone()
    if row is None:  # pragma: no cover - written just above or before
        raise RuntimeError("identity key fingerprint lost its row")
    return str(row[0])


def _owner_txn(txn: Any, kind: str, digest: str) -> str | None:
    txn.execute(
        "SELECT user_id FROM usir_auth_identities WHERE kind = ? AND digest = ?", (kind, digest)
    )
    row = txn.fetchone()
    return None if row is None else str(row[0])


def _claim_txn(txn: Any, kind: str, digest: str, user_id: str, now: int) -> str:
    txn.execute(
        "INSERT INTO usir_auth_identities (kind, digest, user_id, created_ts) VALUES (?, ?, ?, ?)"
        " ON CONFLICT (kind, digest) DO NOTHING",
        (kind, digest, user_id, now),
    )
    owner = _owner_txn(txn, kind, digest)
    if owner is None:  # pragma: no cover - the row was just written or already there
        raise RuntimeError("identity claim lost its row")
    return owner


def _release_txn(txn: Any, kind: str, digest: str, user_id: str) -> None:
    txn.execute(
        "DELETE FROM usir_auth_identities WHERE kind = ? AND digest = ? AND user_id = ?",
        (kind, digest, user_id),
    )


def _forget_txn(txn: Any, user_id: str) -> int:
    txn.execute("DELETE FROM usir_auth_identities WHERE user_id = ?", (user_id,))
    return int(txn.rowcount)


def _digests_txn(txn: Any, user_id: str) -> list[tuple[str, str]]:
    txn.execute("SELECT kind, digest FROM usir_auth_identities WHERE user_id = ?", (user_id,))
    return [(str(kind), str(digest)) for kind, digest in txn.fetchall()]


def _kinds_txn(txn: Any, user_id: str) -> list[str]:
    txn.execute("SELECT kind FROM usir_auth_identities WHERE user_id = ? ORDER BY kind", (user_id,))
    return [str(row[0]) for row in txn.fetchall()]
