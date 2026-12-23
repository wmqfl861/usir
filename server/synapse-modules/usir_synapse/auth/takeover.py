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
passphrase on the old device ends a pending takeover (``stop_others_txn``, login_guard.py).

The table holds one row per account with a pending takeover. The login check writes it in
the transaction that uses the login's grant up (``begin_txn``, logins.py), so whatever
ends the logins so far finds one of the two. Each ending is one transaction as well: it
takes the row away and notes the devices that lost, which are then logged out, for a
minute, because Synapse creates the device of a login only after the check (logouts.py).
So a takeover ends once, one way, and no device it logs out comes back.
"""

from __future__ import annotations

import logging
from collections.abc import Callable, Collection, Iterable, Sequence
from dataclasses import dataclass
from typing import Any

from usir_synapse.auth.logouts import Logouts, end_txn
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
        logouts: Logouts,
        clock_ms: Callable[[], int],
        idle_ms: Callable[[], int],
    ) -> None:
        self._db = db
        self._admin = admin
        self._logouts = logouts
        self._clock_ms = clock_ms
        self._idle_ms = idle_ms

    def deadline(self, now: int) -> int:
        """When a takeover times out whose new device was last heard of at ``now``."""
        return now + self._idle_ms()

    async def forget(self, user_id: str) -> None:
        """The account is gone: whatever was pending is moot."""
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

    async def device_logged_out(self, user_id: str, device_id: str) -> None:
        """A device of the account logged out (``on_logged_out``). If it was the new device
        of a pending takeover, that takeover is over at once, without waiting for the idle
        deadline, so the old device stops showing it. Any other device is not one the
        account waits on, so a row about a different device stays. The device is already
        logged out, so there is nothing to log out here."""
        dropped = await self._db.run_db_interaction(
            "usir_auth_takeover_device_gone", _cancel_txn, user_id, device_id
        )
        if dropped:
            logger.info("a pending takeover ended: its new device logged out")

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
            self.deadline(now),
        )
        if takeover is None:
            raise UsirError(USIR_AUTH_TAKEOVER_NOT_FOUND)
        return takeover.body()

    async def complete(self, user_id: str, device_id: str | None) -> None:
        """The new device is done: every other device is over."""
        takeover = await self.pending(user_id)
        if takeover is None or takeover.new_device_id != device_id:
            raise UsirError(USIR_AUTH_TAKEOVER_NOT_FOUND)
        others = [d for d in await self._admin.list_devices(user_id) if d != device_id]
        done = await self._db.run_db_interaction(
            "usir_auth_takeover_complete", _complete_txn, takeover, others, self._clock_ms()
        )
        if not done:  # it timed out or a newer login replaced it meanwhile
            raise UsirError(USIR_AUTH_TAKEOVER_NOT_FOUND)
        logger.info("a takeover was completed; %d device(s) to log out", len(others))
        await self._logouts.log_out(user_id, others)

    async def sweep(self) -> int:
        """End the takeovers whose deadline passed. Returns how many."""
        expired = await self._db.run_db_interaction(
            "usir_auth_takeover_expire", _expire_txn, self._clock_ms()
        )
        for takeover in expired:
            await self._logouts.log_out(takeover.user_id, [takeover.new_device_id])
        if expired:
            logger.info("%d takeover(s) timed out", len(expired))
        return len(expired)


_COLUMNS = "user_id, new_device_id, started_ts, deadline_ts"


def _row(row: tuple[Any, ...] | None) -> Takeover | None:
    if row is None:
        return None
    return Takeover(str(row[0]), str(row[1]), int(row[2]), int(row[3]))


def _get_txn(txn: Any, user_id: str) -> Takeover | None:
    txn.execute(f"SELECT {_COLUMNS} FROM usir_auth_takeovers WHERE user_id = ?", (user_id,))  # noqa: S608
    return _row(txn.fetchone())


def begin_txn(
    txn: Any, user_id: str, device_id: str, now: int, deadline_ts: int | None
) -> str | None:
    """A device is logging in. With a ``deadline_ts`` the account has other devices, and a
    takeover begins; with ``None`` it has none, and there is nothing to take over. A
    takeover that another device had begun is over either way: returns that device for the
    caller to log out (``Logouts.log_out``).

    One statement writes the row, so of two logins at the same moment PostgreSQL makes
    one run again (Synapse does so for it), which then finds the other's row."""
    previous = _get_txn(txn, user_id)
    if deadline_ts is None:
        _forget_txn(txn, user_id)
    else:
        txn.execute(
            f"INSERT INTO usir_auth_takeovers ({_COLUMNS}) VALUES (?, ?, ?, ?)"  # noqa: S608
            " ON CONFLICT (user_id) DO UPDATE SET new_device_id = excluded.new_device_id,"
            " started_ts = excluded.started_ts, deadline_ts = excluded.deadline_ts",
            (user_id, device_id, now, deadline_ts),
        )
    if previous is None or previous.new_device_id == device_id:
        return None
    end_txn(txn, user_id, [previous.new_device_id], now)
    return previous.new_device_id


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


def _complete_txn(txn: Any, takeover: Takeover, others: Sequence[str], now: int) -> bool:
    txn.execute(
        "DELETE FROM usir_auth_takeovers"
        " WHERE user_id = ? AND new_device_id = ? AND deadline_ts > ?",
        (takeover.user_id, takeover.new_device_id, now),
    )
    if int(txn.rowcount) != 1:
        return False
    end_txn(txn, takeover.user_id, others, now)
    return True


def _expire_txn(txn: Any, now: int) -> list[Takeover]:
    txn.execute(
        f"SELECT {_COLUMNS} FROM usir_auth_takeovers WHERE deadline_ts <= ?"  # noqa: S608
        " ORDER BY deadline_ts LIMIT 100",
        (now,),
    )
    expired = [t for t in (_row(r) for r in txn.fetchall()) if t is not None]
    for takeover in expired:
        _cancel_txn(txn, takeover.user_id, takeover.new_device_id)
        end_txn(txn, takeover.user_id, [takeover.new_device_id], now)
    return expired


def stop_others_txn(
    txn: Any, user_id: str, by_device: str | None, others: Iterable[str], now: int
) -> tuple[str, ...]:
    """Leave the account to ``by_device``: the ``others`` it has are over, and so is a
    pending takeover, whose new device can neither go on nor complete any more. But not
    in a takeover of ``by_device``'s own: it still gets its keys and history from the old
    device, and completing it ends all others. Returns the devices for the caller to log
    out (``Logouts.log_out``)."""
    ended = set(others)
    takeover = _get_txn(txn, user_id)
    if takeover is not None:
        if takeover.new_device_id == by_device:
            return ()
        _cancel_txn(txn, user_id, takeover.new_device_id)
        ended.add(takeover.new_device_id)
    end_txn(txn, user_id, sorted(ended), now)
    return tuple(sorted(ended))


def _cancel_txn(txn: Any, user_id: str, device_id: str) -> int:
    # Only the takeover that was looked at: a newer login may have replaced it meanwhile.
    txn.execute(
        "DELETE FROM usir_auth_takeovers WHERE user_id = ? AND new_device_id = ?",
        (user_id, device_id),
    )
    return int(txn.rowcount)
