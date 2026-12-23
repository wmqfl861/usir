# SPDX-License-Identifier: AGPL-3.0-only
"""Logging out devices whose time is over, also those that are still on their way.

A login takes two steps: the login check lets it through (logins.py), and then Synapse
creates its device. A logout between the two finds nothing, and the device that comes a
moment later stays logged in with nobody knowing of it. So whatever ends a device notes
it in ``usir_auth_logouts``, in the transaction that ends it, and logs it out right after.
What Synapse creates later is logged out

- as soon as it is there: Synapse tells the modules before it hands the token out
  (``AuthService.on_user_login``), and what is noted by then goes (``catch_up``). The note
  of a device is kept for a day, longer than any login takes, however slow the database is.
  It cannot hit the next login of the same phone: each login gets a new device ID (logins.py);
- by every sweep until a minute has passed, and for as long as the logout fails.

Noted are

- the devices that lose a takeover (takeover.py): the old ones when it completes, the new
  one when it times out and when a newer login replaces it (logins.py);
- the other devices of an account that sets a login passphrase (login_guard.py);
- every device of an account that is deactivated, by its owner or by the operator
  (deactivate.py). Synapse logs the devices out first and marks the account deactivated
  some steps later; a login in between gets a device, and Synapse does not look at the
  mark when a token is used.

A key rotation does the same in rounds of its own (rotation.py): it knows which devices
stay, not which ones go.
"""

from __future__ import annotations

import logging
from collections.abc import Callable, Container, Iterable, Set
from dataclasses import dataclass
from typing import Any

from usir_synapse.common.migrations import DatabaseRunner
from usir_synapse.common.service import SynapseAdminClient

logger = logging.getLogger(__name__)

#: In place of a device ID: every device of the account.
EVERY = ""
#: How long after its end the sweeps log a device out again.
REPEAT_MS = 60 * 1000
#: How long after its end a device is logged out when Synapse creates it.
KEEP_MS = 24 * 60 * 60 * 1000


@dataclass(frozen=True)
class Ended:
    user_id: str
    device_id: str
    ended_ts: int


class Logouts:
    def __init__(
        self, db: DatabaseRunner, admin: SynapseAdminClient, clock_ms: Callable[[], int]
    ) -> None:
        self._db = db
        self._admin = admin
        self._clock_ms = clock_ms

    async def log_out(self, user_id: str, device_ids: Iterable[str]) -> None:
        """Log out devices that a transaction has noted (``end_txn``). A failure is left
        to the sweep: what ended them stands."""
        try:
            await self._round(user_id, frozenset(device_ids))
        except Exception as e:
            _warn(e)

    async def log_out_everything(self, user_id: str) -> None:
        """Note and log out every device of a deactivated account."""
        await self._db.run_db_interaction(
            "usir_auth_logout_end", _end_account_txn, user_id, self._clock_ms()
        )
        await self.log_out(user_id, [EVERY])

    async def catch_up(self, user_id: str) -> None:
        """Synapse has created the device of a login: log out what was ended before.

        When that fails, the sweeps do it, and the login goes on: it need not be the one that
        is over. But a device that the sweeps were done with has only just been created, so
        it is this login's, which fails: nobody else would log it out."""
        noted = await self._db.run_db_interaction("usir_auth_logout_noted", _noted_txn, user_id)
        devices = await self._there(user_id, noted) if noted else []
        if not devices:
            return
        try:
            await self._admin.logout_devices(user_id, devices)
        except Exception as e:
            again = [device_id for device_id in devices if noted.get(device_id)]
            if again:
                await self._db.run_db_interaction(
                    "usir_auth_logout_again", _again_txn, user_id, again
                )
                raise
            _warn(e)
            return
        logger.info("logged out %d device(s) whose time was over before a login", len(devices))

    async def forget(self, user_id: str) -> None:
        """The account is active again: its new logins stay."""
        await self._db.run_db_interaction("usir_auth_logout_forget", _forget_txn, user_id)

    async def sweep(self) -> None:
        now = self._clock_ms()
        late = 0
        for ended in await self._db.run_db_interaction("usir_auth_logout_ended", _ended_txn):
            try:
                late += await self._round(ended.user_id, {ended.device_id})
            except Exception as e:
                _warn(e)
                continue
            if ended.ended_ts <= now - REPEAT_MS:
                await self._db.run_db_interaction("usir_auth_logout_done", _done_txn, ended)
        await self._db.run_db_interaction("usir_auth_logout_old", _drop_old_txn, now - KEEP_MS)
        if late:
            logger.info("logged out %d device(s) whose time was over", late)

    async def _round(self, user_id: str, device_ids: Set[str]) -> int:
        devices = await self._there(user_id, device_ids)
        await self._admin.logout_devices(user_id, devices)
        return len(devices)

    async def _there(self, user_id: str, device_ids: Container[str]) -> list[str]:
        # Only devices that are there: logging out one that is not would still tell every
        # server the account shares a room with that its devices changed.
        devices = await self._admin.list_devices(user_id)
        return [d for d in devices if EVERY in device_ids or d in device_ids]


def _warn(error: Exception) -> None:
    logger.warning(
        "could not log out what was ended (%s); the sweep tries again", type(error).__name__
    )


def end_txn(txn: Any, user_id: str, device_ids: Iterable[str], now: int) -> None:
    """Note devices in the transaction that ends them; ``log_out`` them afterwards."""
    for device_id in device_ids:
        txn.execute(
            "INSERT INTO usir_auth_logouts (user_id, device_id, ended_ts, swept)"
            " VALUES (?, ?, ?, 0) ON CONFLICT (user_id, device_id) DO UPDATE SET"
            " ended_ts = excluded.ended_ts, swept = 0",
            (user_id, device_id, now),
        )


def _end_account_txn(txn: Any, user_id: str, now: int) -> None:
    _forget_txn(txn, user_id)
    end_txn(txn, user_id, [EVERY], now)


def _ended_txn(txn: Any) -> list[Ended]:
    txn.execute(
        "SELECT user_id, device_id, ended_ts FROM usir_auth_logouts WHERE swept = 0"
        " ORDER BY ended_ts LIMIT 100"
    )
    return [Ended(str(user), str(device), int(ts)) for user, device, ts in txn.fetchall()]


def _noted_txn(txn: Any, user_id: str) -> dict[str, bool]:
    """The devices, and whether the sweeps are done with them."""
    txn.execute("SELECT device_id, swept FROM usir_auth_logouts WHERE user_id = ?", (user_id,))
    return {str(device_id): bool(swept) for device_id, swept in txn.fetchall()}


def _again_txn(txn: Any, user_id: str, device_ids: Iterable[str]) -> None:
    for device_id in device_ids:
        txn.execute(
            "UPDATE usir_auth_logouts SET swept = 0 WHERE user_id = ? AND device_id = ?",
            (user_id, device_id),
        )


def _done_txn(txn: Any, ended: Ended) -> None:
    # Unless it was ended once more meanwhile. That an account is over, Synapse knows
    # itself: nothing is kept of it.
    done = "DELETE FROM usir_auth_logouts"
    if ended.device_id != EVERY:
        done = "UPDATE usir_auth_logouts SET swept = 1"
    txn.execute(
        f"{done} WHERE user_id = ? AND device_id = ? AND ended_ts = ?",
        (ended.user_id, ended.device_id, ended.ended_ts),
    )


def _drop_old_txn(txn: Any, before: int) -> None:
    txn.execute("DELETE FROM usir_auth_logouts WHERE swept = 1 AND ended_ts <= ?", (before,))


def _forget_txn(txn: Any, user_id: str) -> None:
    txn.execute("DELETE FROM usir_auth_logouts WHERE user_id = ?", (user_id,))
