# SPDX-License-Identifier: AGPL-3.0-only
"""Logging out devices whose time is over, also those that are still on their way.

A login takes two steps: the login check lets it through (logins.py), and then Synapse
creates its device. A logout between the two finds nothing, and the device that comes a
moment later stays logged in with nobody knowing of it. So whatever ends a device notes
it in ``usir_auth_logouts``, in the transaction that ends it, and logs it out right after;
every sweep does so again until a minute has passed, which is longer than Synapse takes
to create a device, and for as long as the logout fails. Noted are

- the devices that lose a takeover (takeover.py): the old ones when it completes, the new
  one when it times out, when a newer login replaces it (logins.py) and when a login
  passphrase ends it (login_guard.py);
- every device of an account that is deactivated, by its owner or by the operator
  (deactivate.py). Synapse logs the devices out first and marks the account deactivated
  some steps later; a login in between gets a device, and Synapse does not look at the
  mark when a token is used.

A key rotation has rounds of its own (rotation.py): it knows which devices stay, not
which ones go.
"""

from __future__ import annotations

import logging
from collections.abc import Callable, Iterable, Set
from dataclasses import dataclass
from typing import Any

from usir_synapse.common.migrations import DatabaseRunner
from usir_synapse.common.service import SynapseAdminClient

logger = logging.getLogger(__name__)

#: In place of a device ID: every device of the account.
EVERY = ""
#: How long after its end a device is still logged out again.
REPEAT_MS = 60 * 1000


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
            logger.warning(
                "could not log out what was ended (%s); the sweep tries again", type(e).__name__
            )

    async def log_out_everything(self, user_id: str) -> None:
        """Note and log out every device of a deactivated account."""
        await self._db.run_db_interaction(
            "usir_auth_logout_end", end_txn, user_id, [EVERY], self._clock_ms()
        )
        await self.log_out(user_id, [EVERY])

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
                logger.warning(
                    "could not log out what was ended (%s); the next sweep tries again",
                    type(e).__name__,
                )
                continue
            if ended.ended_ts <= now - REPEAT_MS:
                await self._db.run_db_interaction("usir_auth_logout_done", _done_txn, ended)
        if late:
            logger.info("logged out %d device(s) whose time was over", late)

    async def _round(self, user_id: str, device_ids: Set[str]) -> int:
        # Only devices that are there: logging out one that is not would still tell every
        # server the account shares a room with that its devices changed.
        devices = await self._admin.list_devices(user_id)
        if EVERY not in device_ids:
            devices = [device_id for device_id in devices if device_id in device_ids]
        await self._admin.logout_devices(user_id, devices)
        return len(devices)


def end_txn(txn: Any, user_id: str, device_ids: Iterable[str], now: int) -> None:
    """Note devices in the transaction that ends them; ``log_out`` them afterwards."""
    for device_id in device_ids:
        txn.execute(
            "INSERT INTO usir_auth_logouts (user_id, device_id, ended_ts) VALUES (?, ?, ?)"
            " ON CONFLICT (user_id, device_id) DO UPDATE SET ended_ts = excluded.ended_ts",
            (user_id, device_id, now),
        )


def _ended_txn(txn: Any) -> list[Ended]:
    txn.execute(
        "SELECT user_id, device_id, ended_ts FROM usir_auth_logouts ORDER BY ended_ts LIMIT 100"
    )
    return [Ended(str(user), str(device), int(ts)) for user, device, ts in txn.fetchall()]


def _done_txn(txn: Any, ended: Ended) -> None:
    # Unless the account was ended once more meanwhile.
    txn.execute(
        "DELETE FROM usir_auth_logouts WHERE user_id = ? AND device_id = ? AND ended_ts = ?",
        (ended.user_id, ended.device_id, ended.ended_ts),
    )


def _forget_txn(txn: Any, user_id: str) -> None:
    txn.execute("DELETE FROM usir_auth_logouts WHERE user_id = ?", (user_id,))
