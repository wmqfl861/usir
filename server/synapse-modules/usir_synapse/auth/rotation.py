# SPDX-License-Identifier: AGPL-3.0-only
"""Rotating the key of a key identity: ``POST /auth/key/rotate`` (C3 ``rotateKey``).

identity.md ("更换密钥的做法", "持有证明"): the app signs a rotation statement with the
current key and a proof of possession with the new key, the proof carrying the
statement, and submits the proof from a logged-in device of the account. The server
checks the proof's 7 steps (``keys.check_rotation_proof``), then its own bookkeeping: a
chain that already holds 64 statements is full (``USIR_AUTH_KEY_CHAIN_FULL``), and a new
key this server has recorded for any account, as its root, current or a replaced key,
is refused (``USIR_AUTH_KEY_ROTATION_INVALID``, reason ``known_key``).

Accepting is one transaction: the new key takes the next position (``keys.rotate_txn``),
so the old key answers ``USIR_AUTH_KEY_SUPERSEDED`` from then on; the account's unused
login grants and its second verifications, started or finished, are dropped; the device
that asked moves to the new position; a mark records the rotation. What the old key
earns in a transaction of its own, a grant or a credential, holds the old key's row
first (``keys.hold_current_txn``), so it is either there for this transaction to drop or
refused after it.

Then every device of the account that did not log in with the new key is logged out,
and a takeover in progress is cancelled unless its new device logged in with the new key
(someone holding the old seed may be taking over, or logged in on another device). The
sweep does this once more a minute later, for a Matrix login that used its grant just
before the rotation but whose device Synapse created after the first round; when the
first round fails, the sweep's round is the one that counts. The mark stays for a day:
until then every login of the account does it too, once its device is there
(``AuthService.on_user_login``), for a device that took Synapse longer than a minute.
The answer is 200 once the transaction is committed: the rotation is done, and a retry
of it finds the current key moved (``USIR_AUTH_KEY_ROTATION_CONFLICT``), after which the
app logs in with the new key to see that it went through (identity.md).

The logs say that a key identity rotated, never which: no account, key or device.
"""

from __future__ import annotations

import logging
from dataclasses import dataclass
from typing import TYPE_CHECKING, Any

from usir_synapse.auth import keys, payload
from usir_synapse.auth.logins import forget_grants_txn
from usir_synapse.auth.logouts import KEEP_MS
from usir_synapse.auth.reauth import forget_reauth_txn
from usir_synapse.common.error_codes import (
    USIR_AUTH_KEY_CHAIN_FULL,
    USIR_AUTH_KEY_ROTATION_CONFLICT,
)
from usir_synapse.common.errors import UsirError
from usir_synapse.common.ratelimit import Limit
from usir_synapse.common.router import Access, Call, Group

if TYPE_CHECKING:
    from usir_synapse.auth.service import AuthService

logger = logging.getLogger(__name__)

OWNER = "wp1"
#: Per account. A rotation is rare; the app retries one that got no answer.
LIMIT = Limit(per_second=0.1, burst=10)
#: The sweep's round: longer than Synapse usually takes to create the device of a Matrix
#: login whose grant was used just before the rotation. A round that fails is tried again
#: at every sweep until it succeeds: the mark does not expire before.
SECOND_ROUND_MS = 60 * 1000


@dataclass(frozen=True)
class Mark:
    user_id: str
    #: The device that asked for the rotation; ``None`` for a token without a device.
    device_id: str | None
    rotated_ts: int


class Rotations:
    def __init__(self, service: AuthService) -> None:
        self.service = service
        self.ctx = service.ctx

    def setup(self) -> None:
        self.ctx.router.add(
            Group.CLIENT,
            "POST",
            "/auth/key/rotate",
            self.rotate,
            access=Access.USER,
            owner=OWNER,
        )

    async def rotate(self, call: Call) -> tuple[int, dict[str, Any]]:
        body = call.json()
        payload.version(body)
        user_id = call.user_id
        if user_id is None:  # the router authenticates Access.USER routes
            raise RuntimeError("user route without a user")
        await self.ctx.limiter.check("auth.key_rotate", user_id, LIMIT)
        account = await self.service.keys.account(user_id)
        if account is None:
            keys.refuse_rotation("not_a_key_identity")
        now = self.ctx.clock_ms()
        rotation = keys.check_rotation_proof(
            body.get("proof"), self.ctx.api.server_name, account.current_key, now
        )
        mark = Mark(user_id, call.device_id, now)
        failure = await self.ctx.api.run_db_interaction(
            "usir_auth_key_rotate", _rotate_txn, rotation, mark
        )
        if failure == "wrong_prev_key":  # another rotation was accepted meanwhile
            raise UsirError(USIR_AUTH_KEY_ROTATION_CONFLICT, "rotation: wrong_prev_key")
        if failure == "chain_full":
            raise UsirError(USIR_AUTH_KEY_CHAIN_FULL)
        if failure is not None:
            keys.refuse_rotation(failure)
        logger.info("a key identity rotated its key")
        try:
            await self.log_out_others(mark)
        except Exception as e:
            # The rotation stands; the mark stays and the sweep logs them out.
            _warn(e)
        return 200, {"v": 1}

    async def log_out_others(self, mark: Mark) -> int:
        """Log out every device that did not log in with the current key, and cancel a
        takeover unless its new device did. Returns how many devices were logged out."""
        service = self.service
        current = await service.keys.current_devices(mark.user_id)
        others = [d for d in await self.ctx.admin.list_devices(mark.user_id) if d not in current]
        # The device that asked is current, but a takeover it was the new device of is
        # over: the old device is among the others.
        await service.takeovers.cancel(mark.user_id, unless=current - {mark.device_id})
        if others:
            await self.ctx.admin.logout_devices(mark.user_id, others)
        return len(others)

    async def catch_up(self, user_id: str) -> None:
        """Synapse has created the device of a login: the same once more, if the account
        rotated its key within the last day. A failure is left to the sweep's round. After
        that round it ends the login: only a device just created can be left over then."""
        db = self.ctx.api.run_db_interaction
        mark, swept = await db("usir_auth_rotation_mark", _mark_txn, user_id)
        if mark is None:
            return
        try:
            count = await self.log_out_others(mark)
        except Exception as e:
            if swept:
                await db("usir_auth_rotation_again", _swept_txn, mark, False)
                raise
            _warn(e)
            return
        if count:
            logger.info("logged out %d device(s) left over from a key rotation", count)

    async def sweep(self) -> None:
        """The second round of logouts, a minute after a rotation."""
        now = self.ctx.clock_ms()
        marks = await self.ctx.api.run_db_interaction(
            "usir_auth_rotation_marks", _marks_txn, now - SECOND_ROUND_MS
        )
        for mark in marks:
            try:
                count = await self.log_out_others(mark)
            except Exception as e:
                _warn(e)
                continue
            await self.ctx.api.run_db_interaction(
                "usir_auth_rotation_swept", _swept_txn, mark, True
            )
            if count:
                logger.info("logged out %d device(s) left over from a key rotation", count)
        await self.ctx.api.run_db_interaction(
            "usir_auth_rotation_old", _drop_old_txn, now - KEEP_MS
        )


def _warn(error: Exception) -> None:
    logger.warning(
        "could not log out the other devices after a key rotation (%s); the sweep tries again",
        type(error).__name__,
    )


def _rotate_txn(txn: Any, rotation: keys.Rotation, mark: Mark) -> str | None:
    """The rotation and everything the old key earned, in one transaction."""
    failure, position = keys.rotate_txn(txn, mark.user_id, rotation, mark.rotated_ts)
    if failure is not None:
        return failure
    forget_grants_txn(txn, mark.user_id)
    forget_reauth_txn(txn, mark.user_id)
    if mark.device_id is not None:
        txn.execute(
            "INSERT INTO usir_auth_key_devices (user_id, device_id, position) VALUES (?, ?, ?)"
            " ON CONFLICT (user_id, device_id) DO UPDATE SET position = excluded.position",
            (mark.user_id, mark.device_id, position),
        )
    # Devices below the new position are logged out now: their rows are of no more use.
    txn.execute(
        "DELETE FROM usir_auth_key_devices WHERE user_id = ? AND position < ?",
        (mark.user_id, position),
    )
    txn.execute(
        "INSERT INTO usir_auth_rotations (user_id, device_id, rotated_ts, swept)"
        " VALUES (?, ?, ?, 0) ON CONFLICT (user_id) DO UPDATE SET"
        " device_id = excluded.device_id, rotated_ts = excluded.rotated_ts, swept = 0",
        (mark.user_id, mark.device_id, mark.rotated_ts),
    )
    return None


def _mark_txn(txn: Any, user_id: str) -> tuple[Mark | None, bool]:
    """The account's mark, and whether the sweep's round is done."""
    txn.execute(
        "SELECT device_id, rotated_ts, swept FROM usir_auth_rotations WHERE user_id = ?",
        (user_id,),
    )
    row = txn.fetchone()
    if row is None:
        return None, False
    return Mark(user_id, None if row[0] is None else str(row[0]), int(row[1])), bool(row[2])


def _marks_txn(txn: Any, before: int) -> list[Mark]:
    txn.execute(
        "SELECT user_id, device_id, rotated_ts FROM usir_auth_rotations"
        " WHERE swept = 0 AND rotated_ts <= ? ORDER BY rotated_ts LIMIT 100",
        (before,),
    )
    return [
        Mark(str(user_id), None if device_id is None else str(device_id), int(rotated_ts))
        for user_id, device_id, rotated_ts in txn.fetchall()
    ]


def _swept_txn(txn: Any, mark: Mark, swept: bool) -> None:
    # Only this rotation's mark: a newer rotation of the account has its own rounds.
    txn.execute(
        "UPDATE usir_auth_rotations SET swept = ? WHERE user_id = ? AND rotated_ts = ?",
        (int(swept), mark.user_id, mark.rotated_ts),
    )


def _drop_old_txn(txn: Any, before: int) -> None:
    txn.execute("DELETE FROM usir_auth_rotations WHERE swept = 1 AND rotated_ts <= ?", (before,))
