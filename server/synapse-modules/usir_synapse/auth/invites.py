# SPDX-License-Identifier: AGPL-3.0-only
"""Invite codes: with ``auth.invite_code_required`` on, registration needs one.

A code is 12 characters from an alphabet without look-alikes, shown in groups of four
(``K7QM-2XRA-9WEH``). Input is read leniently: case, spaces and hyphens do not matter.
Codes may have a use count and an expiry, and can be revoked. They are not personal
data and are stored as they are, so that the operator can list them.

A registration checks the code first (``check``), does the costly verification, and
only then takes a use (``take``): the count only goes up while it is below the limit,
in one statement, so concurrent registrations cannot overdraw it. If the registration
then fails, ``give_back`` returns the use.
"""

from __future__ import annotations

import secrets
from collections.abc import Callable
from dataclasses import dataclass
from typing import Any

from usir_synapse.common.error_codes import USIR_AUTH_INVITE_CODE_INVALID
from usir_synapse.common.errors import UsirError
from usir_synapse.common.migrations import DatabaseRunner

ALPHABET = "23456789ABCDEFGHJKLMNPQRSTUVWXYZ"  # no 0, 1, I, O
CODE_LENGTH = 12
MAX_INPUT_LENGTH = 64


@dataclass(frozen=True)
class InviteCode:
    code: str
    uses: int
    max_uses: int | None
    expires_ts: int | None
    created_ts: int
    revoked: bool

    def usable(self, now_ms: int) -> bool:
        return (
            not self.revoked
            and (self.expires_ts is None or self.expires_ts > now_ms)
            and (self.max_uses is None or self.uses < self.max_uses)
        )

    def body(self) -> dict[str, Any]:
        """The ``InviteCode`` of contracts/http/admin-auth.yaml."""
        body: dict[str, Any] = {
            "v": 1,
            "code": display(self.code),
            "uses": self.uses,
            "created_ts": self.created_ts,
            "revoked": self.revoked,
        }
        if self.max_uses is not None:
            body["max_uses"] = self.max_uses
        if self.expires_ts is not None:
            body["expires_ts"] = self.expires_ts
        return body


def normalize(value: Any) -> str | None:
    """The stored form of what someone typed, or None if it cannot be a code."""
    if not isinstance(value, str) or len(value) > MAX_INPUT_LENGTH:
        return None
    code = "".join(value.split()).replace("-", "").upper()
    if len(code) != CODE_LENGTH or any(c not in ALPHABET for c in code):
        return None
    return code


def display(code: str) -> str:
    return "-".join(code[i : i + 4] for i in range(0, len(code), 4))


def new_code() -> str:
    return "".join(secrets.choice(ALPHABET) for _ in range(CODE_LENGTH))


class InviteCodes:
    def __init__(self, db: DatabaseRunner, clock_ms: Callable[[], int]) -> None:
        self._db = db
        self._clock_ms = clock_ms

    async def create(
        self, *, max_uses: int | None = None, expires_ts: int | None = None
    ) -> InviteCode:
        if max_uses is not None and max_uses < 1:
            raise ValueError("max_uses must be at least 1")
        invite = InviteCode(new_code(), 0, max_uses, expires_ts, self._clock_ms(), False)
        await self._db.run_db_interaction("usir_auth_invite_create", _create_txn, invite)
        return invite

    async def get(self, value: Any) -> InviteCode | None:
        code = normalize(value)
        if code is None:
            return None
        return await self._db.run_db_interaction("usir_auth_invite_get", _get_txn, code)

    async def list(self, *, after: str | None = None, limit: int = 100) -> list[InviteCode]:
        return await self._db.run_db_interaction(
            "usir_auth_invite_list", _list_txn, after or "", limit
        )

    async def revoke(self, value: Any) -> bool:
        code = normalize(value)
        if code is None:
            return False
        return bool(
            await self._db.run_db_interaction(
                "usir_auth_invite_revoke", _revoke_txn, code, self._clock_ms()
            )
        )

    async def check(self, value: Any) -> str:
        """The stored form of a usable code, or ``USIR_AUTH_INVITE_CODE_INVALID``."""
        invite = await self.get(value)
        if invite is None or not invite.usable(self._clock_ms()):
            raise UsirError(USIR_AUTH_INVITE_CODE_INVALID)
        return invite.code

    async def take(self, code: str) -> None:
        """Use the code once, or ``USIR_AUTH_INVITE_CODE_INVALID`` if it ran out meanwhile."""
        taken = await self._db.run_db_interaction(
            "usir_auth_invite_take", _take_txn, code, self._clock_ms()
        )
        if not taken:
            raise UsirError(USIR_AUTH_INVITE_CODE_INVALID)

    async def give_back(self, code: str) -> None:
        await self._db.run_db_interaction("usir_auth_invite_give_back", _give_back_txn, code)


_COLUMNS = "code, uses, max_uses, expires_ts, created_ts, revoked_ts"


def _row(row: tuple[Any, ...]) -> InviteCode:
    return InviteCode(
        code=str(row[0]),
        uses=int(row[1]),
        max_uses=None if row[2] is None else int(row[2]),
        expires_ts=None if row[3] is None else int(row[3]),
        created_ts=int(row[4]),
        revoked=row[5] is not None,
    )


def _create_txn(txn: Any, invite: InviteCode) -> None:
    txn.execute(
        f"INSERT INTO usir_auth_invite_codes ({_COLUMNS}) VALUES (?, ?, ?, ?, ?, NULL)",  # noqa: S608
        (invite.code, 0, invite.max_uses, invite.expires_ts, invite.created_ts),
    )


def _get_txn(txn: Any, code: str) -> InviteCode | None:
    txn.execute(f"SELECT {_COLUMNS} FROM usir_auth_invite_codes WHERE code = ?", (code,))  # noqa: S608
    row = txn.fetchone()
    return None if row is None else _row(row)


def _list_txn(txn: Any, after: str, limit: int) -> list[InviteCode]:
    txn.execute(
        f"SELECT {_COLUMNS} FROM usir_auth_invite_codes WHERE code > ?"  # noqa: S608
        " ORDER BY code LIMIT ?",
        (after, limit),
    )
    return [_row(row) for row in txn.fetchall()]


def _revoke_txn(txn: Any, code: str, now: int) -> bool:
    txn.execute(
        "UPDATE usir_auth_invite_codes SET revoked_ts = ? WHERE code = ? AND revoked_ts IS NULL",
        (now, code),
    )
    if int(txn.rowcount) == 1:
        return True
    txn.execute("SELECT 1 FROM usir_auth_invite_codes WHERE code = ?", (code,))
    return txn.fetchone() is not None  # revoking twice is fine


def _take_txn(txn: Any, code: str, now: int) -> bool:
    txn.execute(
        "UPDATE usir_auth_invite_codes SET uses = uses + 1"
        " WHERE code = ? AND revoked_ts IS NULL"
        " AND (expires_ts IS NULL OR expires_ts > ?)"
        " AND (max_uses IS NULL OR uses < max_uses)",
        (code, now),
    )
    return int(txn.rowcount) == 1


def _give_back_txn(txn: Any, code: str) -> None:
    txn.execute(
        "UPDATE usir_auth_invite_codes SET uses = uses - 1 WHERE code = ? AND uses > 0", (code,)
    )
