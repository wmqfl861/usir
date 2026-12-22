# SPDX-License-Identifier: AGPL-3.0-only
"""The governance log: every change made through the admin API, with who made it.

Rows go to ``usir_governance_actions``; the Synapse log gets one line per action
without the note. ``actor`` is the name from the admin session's login link
(admin-auth.yaml). Targets are server names, room IDs, account IDs, the first group of
an invite code or the key of a tunable, never message content or addresses.
"""

from __future__ import annotations

import itertools
import logging
import re
import secrets
from collections.abc import Callable
from dataclasses import dataclass
from typing import Any

from usir_synapse.common.migrations import DatabaseRunner

logger = logging.getLogger(__name__)

ACTION_RE = re.compile(r"[a-z]+\.[a-z_]+")


@dataclass(frozen=True)
class Action:
    action_id: str
    ts: int
    actor: str
    action: str
    target: str
    note: str | None


class ActionLog:
    def __init__(self, db: DatabaseRunner, clock_ms: Callable[[], int]) -> None:
        self._db = db
        self._clock_ms = clock_ms
        self._seq = itertools.count()

    async def record(self, actor: str, action: str, target: str, note: str | None) -> Action:
        if ACTION_RE.fullmatch(action) is None:
            raise ValueError(f"bad action name {action}")
        ts = self._clock_ms()
        # Sorts in the order the actions happened, also within one millisecond.
        action_id = f"{ts:015d}.{next(self._seq) % 10**6:06d}.{secrets.token_hex(6)}"
        row = Action(action_id, ts, actor, action, target, note)
        await self._db.run_db_interaction("usir_governance_action_record", _insert_txn, row)
        logger.info("admin %s: %s %s", actor, action, target)
        return row

    async def record_from(self, actor: str, action: str, target: str, note: str | None) -> None:
        """The handler of ``hooks.admin_action``: what other sub-packages' endpoints did."""
        await self.record(actor, action, target, note)

    async def recent(self, limit: int = 100) -> list[Action]:
        return await self._db.run_db_interaction("usir_governance_action_list", _recent_txn, limit)


def _insert_txn(txn: Any, row: Action) -> None:
    txn.execute(
        "INSERT INTO usir_governance_actions (action_id, ts, actor, action, target, note)"
        " VALUES (?, ?, ?, ?, ?, ?)",
        (row.action_id, row.ts, row.actor, row.action, row.target, row.note),
    )


def _recent_txn(txn: Any, limit: int) -> list[Action]:
    txn.execute(
        "SELECT action_id, ts, actor, action, target, note FROM usir_governance_actions"
        " ORDER BY ts DESC, action_id DESC LIMIT ?",
        (limit,),
    )
    return [
        Action(a, int(ts), actor, action, target, note)
        for a, ts, actor, action, target, note in txn.fetchall()
    ]
