# SPDX-License-Identifier: AGPL-3.0-only
"""Single-device takeover (C3 ``/auth/takeover/*``).

An account uses one device at a time. A login on an account that already has a device
starts a takeover: the new device is in, the old one stays logged in and shows that
another device is logging in. The new device then

- reports progress (``/takeover/progress``) at least every ``auth.takeover_idle_minutes``
  (10 by default) while it restores keys and history: each report renews the deadline;
- completes (``/takeover/complete``) at any time, also when the old phone is lost and
  never takes part: every other device of the account is logged out.

A new device that misses its deadline is logged out by the sweep, and the account stays
on the old device. A later login replaces a pending takeover, and the device of the
replaced one is logged out: there is never more than one device waiting. Setting a login
passphrase on the old device ends a pending takeover (``stop_txn``, login_guard.py).

The table holds one row per account with a pending takeover. Completing and expiring
change it with conditional statements, so the two can never both win.
"""

from __future__ import annotations

import logging
from collections.abc import Callable, Collection
from dataclasses import dataclass
from typing import Any

from usir_synapse.common.error_codes import USIR_AUTH_TAKEOVER_NOT_FOUND
from usir_synapse.common.errors import UsirError
from usir_synapse.common.migrations import DatabaseRunner
from usir_synapse.common.service import SynapseAdminClient

logger = logging.getLogger(__name__)

IDLE_TUNABLE = "auth.takeover_idle_minutes"
DEFAULT_IDLE_MINUTES = 10


@dataclass(frozen=True)
class Takeover:
    user_id: str
    new_device_id: str
    started_ts: int
    deadline_ts: int

    def body(self) -> dict[str, Any]:
        return {
            "v": 1,
            "state": "pending",
            "new_device_id": self.new_device_id,
            "expires_ts": self.deadline_ts,
        }


NONE_BODY = {"v": 1, "state": "none"}


class Takeovers:
    def __init__(
        self,
        db: DatabaseRunner,
        admin: SynapseAdminClient,
        clock_ms: Callable[[], int],
        idle_ms: Callable[[], int],
    ) -> None:
        self._db = db
        self._admin = admin
        self._clock_ms = clock_ms
        self._idle_ms = idle_ms

    async def begin(self, user_id: str, new_device_id: str) -> None:
        """A device is logging in to an account that has devices: start (or replace) it."""
        now = self._clock_ms()
        replaced = await self._db.run_db_interaction(
            "usir_auth_takeover_begin",
            _begin_txn,
            Takeover(user_id, new_device_id, now, now + self._idle_ms()),
        )
        if replaced is not None and replaced != new_device_id:
            logger.info("takeover of %s replaced by a newer login", user_id)
            await self._admin.logout_devices(user_id, [replaced])

    async def forget(self, user_id: str) -> None:
        """The account has no other device: whatever was pending is moot."""
        await self._db.run_db_interaction("usir_auth_takeover_forget", _forget_txn, user_id)

    async def cancel(self, user_id: str, *, unless: Collection[str] = ()) -> bool:
        """Drop the pending takeover unless its new device is one of ``unless`` (a key
        rotation keeps a takeover by a device that logged in with the new key). The new
        device stays logged in: the caller logs it out. True if one was dropped."""
        takeover = await self._db.run_db_interaction("usir_auth_takeover_get", _get_txn, user_id)
        if takeover is None or takeover.new_device_id in unless:
            return False
        return bool(
            await self._db.run_db_interaction(
                "usir_auth_takeover_cancel", _cancel_txn, user_id, takeover.new_device_id
            )
        )

    async def pending(self, user_id: str) -> Takeover | None:
        takeover = await self._db.run_db_interaction("usir_auth_takeover_get", _get_txn, user_id)
        if takeover is None or takeover.deadline_ts <= self._clock_ms():
            return None
        return takeover

    async def status(self, user_id: str) -> dict[str, Any]:
        takeover = await self.pending(user_id)
        return NONE_BODY.copy() if takeover is None else takeover.body()

    async def progress(self, user_id: str, device_id: str | None) -> dict[str, Any]:
        """The new device is still working: move its deadline."""
        now = self._clock_ms()
        takeover = await self._db.run_db_interaction(
            "usir_auth_takeover_progress",
            _renew_txn,
            user_id,
            device_id,
            now,
            now + self._idle_ms(),
        )
        if takeover is None:
            raise UsirError(USIR_AUTH_TAKEOVER_NOT_FOUND)
        return takeover.body()

    async def complete(self, user_id: str, device_id: str | None) -> None:
        """The new device is done: log every other device out."""
        now = self._clock_ms()
        # Renew first, so that the sweep cannot log this device out meanwhile.
        takeover = await self._db.run_db_interaction(
            "usir_auth_takeover_claim",
            _renew_txn,
            user_id,
            device_id,
            now,
            now + self._idle_ms(),
        )
        if takeover is None or device_id is None:
            raise UsirError(USIR_AUTH_TAKEOVER_NOT_FOUND)
        others = [d for d in await self._admin.list_devices(user_id) if d != device_id]
        await self._admin.logout_devices(user_id, others)
        await self._db.run_db_interaction("usir_auth_takeover_done", _done_txn, user_id, device_id)
        logger.info("takeover of %s completed, %d device(s) logged out", user_id, len(others))

    async def sweep(self) -> int:
        """Log out the new devices whose deadline passed. Returns how many."""
        now = self._clock_ms()
        expired = await self._db.run_db_interaction("usir_auth_takeover_expired", _expired_txn, now)
        count = 0
        for takeover in expired:
            # Log out first: if that fails the row stays, and the next sweep retries.
            await self._admin.logout_devices(takeover.user_id, [takeover.new_device_id])
            removed = await self._db.run_db_interaction(
                "usir_auth_takeover_expire",
                _expire_txn,
                takeover.user_id,
                takeover.new_device_id,
                now,
            )
            count += removed
        if count:
            logger.info("%d takeover(s) timed out; their new devices are logged out", count)
        return count


_COLUMNS = "user_id, new_device_id, started_ts, deadline_ts"


def _row(row: tuple[Any, ...] | None) -> Takeover | None:
    if row is None:
        return None
    return Takeover(str(row[0]), str(row[1]), int(row[2]), int(row[3]))


def _get_txn(txn: Any, user_id: str) -> Takeover | None:
    txn.execute(f"SELECT {_COLUMNS} FROM usir_auth_takeovers WHERE user_id = ?", (user_id,))  # noqa: S608
    return _row(txn.fetchone())


def _begin_txn(txn: Any, takeover: Takeover) -> str | None:
    previous = _get_txn(txn, takeover.user_id)
    txn.execute("DELETE FROM usir_auth_takeovers WHERE user_id = ?", (takeover.user_id,))
    txn.execute(
        f"INSERT INTO usir_auth_takeovers ({_COLUMNS}) VALUES (?, ?, ?, ?)",  # noqa: S608
        (takeover.user_id, takeover.new_device_id, takeover.started_ts, takeover.deadline_ts),
    )
    return previous.new_device_id if previous is not None else None


def _forget_txn(txn: Any, user_id: str) -> None:
    txn.execute("DELETE FROM usir_auth_takeovers WHERE user_id = ?", (user_id,))


def _renew_txn(
    txn: Any, user_id: str, device_id: str | None, now: int, deadline_ts: int
) -> Takeover | None:
    if device_id is None:
        return None
    txn.execute(
        "UPDATE usir_auth_takeovers SET deadline_ts = ?"
        " WHERE user_id = ? AND new_device_id = ? AND deadline_ts > ?",
        (deadline_ts, user_id, device_id, now),
    )
    if int(txn.rowcount) != 1:
        return None
    return _get_txn(txn, user_id)


def _done_txn(txn: Any, user_id: str, device_id: str) -> None:
    txn.execute(
        "DELETE FROM usir_auth_takeovers WHERE user_id = ? AND new_device_id = ?",
        (user_id, device_id),
    )


def _expired_txn(txn: Any, now: int) -> list[Takeover]:
    txn.execute(
        f"SELECT {_COLUMNS} FROM usir_auth_takeovers WHERE deadline_ts <= ?"  # noqa: S608
        " ORDER BY deadline_ts LIMIT 100",
        (now,),
    )
    return [t for t in (_row(r) for r in txn.fetchall()) if t is not None]


def _expire_txn(txn: Any, user_id: str, device_id: str, now: int) -> int:
    txn.execute(
        "DELETE FROM usir_auth_takeovers"
        " WHERE user_id = ? AND new_device_id = ? AND deadline_ts <= ?",
        (user_id, device_id, now),
    )
    return int(txn.rowcount)


def stop_txn(txn: Any, user_id: str, by_device: str | None, now: int) -> str | None:
    """End the pending takeover, unless it is ``by_device``'s own: its new device can
    neither go on nor complete any more. Returns that device, for the caller to log out
    right away. The sweep does it once more, for a login that was let through just before
    but whose device Synapse creates only now."""
    takeover = _get_txn(txn, user_id)
    if takeover is None or takeover.new_device_id == by_device:
        return None
    txn.execute(
        "UPDATE usir_auth_takeovers SET deadline_ts = ?"
        " WHERE user_id = ? AND new_device_id = ? AND deadline_ts > ?",
        (now, user_id, takeover.new_device_id, now),
    )
    return takeover.new_device_id


def _cancel_txn(txn: Any, user_id: str, device_id: str) -> int:
    # Only the takeover that was looked at: a newer login may have replaced it meanwhile.
    txn.execute(
        "DELETE FROM usir_auth_takeovers WHERE user_id = ? AND new_device_id = ?",
        (user_id, device_id),
    )
    return int(txn.rowcount)
