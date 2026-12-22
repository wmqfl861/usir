# SPDX-License-Identifier: AGPL-3.0-only
"""Email and SMS codes: six digits, valid for 10 minutes, at most five attempts.

A code belongs to a session the start request opens. The session row keeps the hash
of the identity it was sent to, the invite code given at the start, and a keyed hash
of the code (identities.IdentityKey), never the code or the address. Session IDs are
stored as SHA-256, like the other single-use values.

Every attempt first takes one of the session's attempts in a conditional update, then
compares: parallel guesses cannot get more than five comparisons. A right code gets its
attempt back and does not end the session yet; ``consume`` does, once the caller has
checked everything else (registration switches, invite code, rate limit, login
passphrase), so a refusal there leaves the code usable until it expires, however often
the app has to ask again. The transaction functions never raise for a wrong code:
Synapse rolls a transaction back when its function raises, which would give the
attempt back.
"""

from __future__ import annotations

import enum
import hashlib
import hmac
import secrets
from collections.abc import Callable
from dataclasses import dataclass
from typing import Any

from usir_synapse.auth.identities import IdentityKey
from usir_synapse.common.error_codes import USIR_AUTH_CODE_EXPIRED, USIR_AUTH_CODE_INVALID
from usir_synapse.common.errors import UsirError
from usir_synapse.common.migrations import DatabaseRunner
from usir_synapse.common.signing import b64url

CODE_DIGITS = 6
CODE_TTL_MS = 10 * 60 * 1000
MAX_ATTEMPTS = 5
SESSION_BYTES = 18
#: Login codes by email and SMS, and the second verification's codes by email and SMS
#: (reauth.py), which the login endpoints never take.
KINDS = ("email", "phone", "reauth_email", "reauth_phone")


def _session_hash(session_id: str) -> str:
    return hashlib.sha256(b"usir:code-session:v1\x00" + session_id.encode("ascii")).hexdigest()


def new_code() -> str:
    return f"{secrets.randbelow(10**CODE_DIGITS):0{CODE_DIGITS}d}"


@dataclass(frozen=True)
class CodeSession:
    session_id: str
    kind: str
    digest: str
    invite_code: str | None


class _Outcome(enum.Enum):
    RIGHT = "right"
    WRONG = "wrong"
    GONE = "gone"


class CodeSessions:
    def __init__(self, db: DatabaseRunner, clock_ms: Callable[[], int], key: IdentityKey) -> None:
        self._db = db
        self._clock_ms = clock_ms
        self._key = key

    async def create(self, kind: str, digest: str, invite_code: str | None) -> tuple[str, str, int]:
        """A new session; returns its ID, the code to deliver and when it expires."""
        if kind not in KINDS:
            raise ValueError(f"no codes for {kind!r}")
        session_id = b64url(secrets.token_bytes(SESSION_BYTES))
        code = new_code()
        expires_ts = self._clock_ms() + CODE_TTL_MS
        await self._db.run_db_interaction(
            "usir_auth_code_create",
            _create_txn,
            _session_hash(session_id),
            kind,
            digest,
            self._key.code_hash(session_id, code),
            invite_code,
            expires_ts,
        )
        return session_id, code, expires_ts

    async def discard(self, session_id: str) -> None:
        """Drop a session whose code could not be delivered."""
        await self._db.run_db_interaction(
            "usir_auth_code_discard", _discard_txn, _session_hash(session_id)
        )

    async def attempt(self, session_id: str, kind: str, code: str) -> CodeSession:
        """Try ``code``; a wrong one costs one of the attempts.

        Raises ``USIR_AUTH_CODE_INVALID`` with the attempts left for a wrong code, and
        ``USIR_AUTH_CODE_EXPIRED`` for an unknown, expired or used-up session.
        """
        try:
            session_id.encode("ascii")
        except UnicodeEncodeError:
            raise UsirError(USIR_AUTH_CODE_EXPIRED) from None
        outcome, row = await self._db.run_db_interaction(
            "usir_auth_code_attempt",
            _attempt_txn,
            _session_hash(session_id),
            kind,
            self._clock_ms(),
            lambda stored: hmac.compare_digest(stored, self._key.code_hash(session_id, code)),
        )
        if outcome is _Outcome.GONE:
            raise UsirError(USIR_AUTH_CODE_EXPIRED)
        if outcome is _Outcome.WRONG:
            raise UsirError(USIR_AUTH_CODE_INVALID, attempts_left=int(row))
        digest, invite_code = row
        return CodeSession(session_id, kind, str(digest), invite_code)

    async def consume(self, session: CodeSession) -> None:
        """End the session after a right code; raises if a parallel request ended it first."""
        ended = await self._db.run_db_interaction(
            "usir_auth_code_consume",
            _consume_txn,
            _session_hash(session.session_id),
            self._clock_ms(),
        )
        if not ended:
            raise UsirError(USIR_AUTH_CODE_EXPIRED)

    async def sweep(self) -> int:
        return int(
            await self._db.run_db_interaction("usir_auth_code_sweep", _sweep_txn, self._clock_ms())
        )


def _create_txn(
    txn: Any,
    session_hash: str,
    kind: str,
    digest: str,
    code_hash: str,
    invite_code: str | None,
    expires_ts: int,
) -> None:
    txn.execute(
        "INSERT INTO usir_auth_code_sessions"
        " (session_hash, kind, digest, code_hash, attempts_left, invite_code, expires_ts)"
        " VALUES (?, ?, ?, ?, ?, ?, ?)",
        (session_hash, kind, digest, code_hash, MAX_ATTEMPTS, invite_code, expires_ts),
    )


def _discard_txn(txn: Any, session_hash: str) -> None:
    txn.execute("DELETE FROM usir_auth_code_sessions WHERE session_hash = ?", (session_hash,))


def _attempt_txn(
    txn: Any,
    session_hash: str,
    kind: str,
    now: int,
    matches: Callable[[str], bool],
) -> tuple[_Outcome, Any]:
    txn.execute(
        "UPDATE usir_auth_code_sessions SET attempts_left = attempts_left - 1"
        " WHERE session_hash = ? AND kind = ? AND attempts_left > 0 AND expires_ts > ?",
        (session_hash, kind, now),
    )
    if int(txn.rowcount) != 1:
        return _Outcome.GONE, None
    txn.execute(
        "SELECT code_hash, attempts_left, digest, invite_code FROM usir_auth_code_sessions"
        " WHERE session_hash = ?",
        (session_hash,),
    )
    row = txn.fetchone()
    if row is None:  # pragma: no cover - the update above found it
        return _Outcome.GONE, None
    code_hash, attempts_left, digest, invite_code = row
    if matches(str(code_hash)):
        txn.execute(
            "UPDATE usir_auth_code_sessions SET attempts_left = attempts_left + 1"
            " WHERE session_hash = ?",
            (session_hash,),
        )
        return _Outcome.RIGHT, (digest, invite_code)
    if int(attempts_left) <= 0:
        _discard_txn(txn, session_hash)
    return _Outcome.WRONG, int(attempts_left)


def _consume_txn(txn: Any, session_hash: str, now: int) -> bool:
    txn.execute(
        "DELETE FROM usir_auth_code_sessions WHERE session_hash = ? AND expires_ts > ?",
        (session_hash, now),
    )
    return int(txn.rowcount) == 1


def _sweep_txn(txn: Any, now: int) -> int:
    txn.execute("DELETE FROM usir_auth_code_sessions WHERE expires_ts <= ?", (now,))
    return int(txn.rowcount)
