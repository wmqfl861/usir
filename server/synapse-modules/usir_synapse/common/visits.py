# SPDX-License-Identifier: AGPL-3.0-only
"""Nothing is kept of the days on which an account used this server.

Every five minutes Synapse writes into ``user_daily_visits`` which devices were there today:
a row for each device and day, for its statistics of how many users stay (``report_stats``,
which is off here). It never deletes one, not even with the account, and no setting turns
this off. So the rows are deleted here every hour. What stays is when each device was there
last, in ``devices``, and that goes with the device.

Not part of the module API: pinned together with Synapse 1.167.1 (requirements-dev.txt).
"""

from __future__ import annotations

from typing import TYPE_CHECKING, Any

if TYPE_CHECKING:
    from usir_synapse.common.context import ModuleContext

EVERY_MS = 3_600_000


def forget_visits(ctx: ModuleContext) -> None:
    """Does so from now on."""

    async def forget() -> None:
        await ctx.api.run_db_interaction("usir_common_forget_visits", _forget_txn)

    ctx.tasks.every("forget_visits", EVERY_MS, forget)


def _forget_txn(txn: Any) -> None:
    txn.execute("DELETE FROM user_daily_visits")
