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
from typing import TYPE_CHECKING, Any

from usir_synapse.common.migrations import DatabaseRunner
from usir_synapse.common.router import Access, Call, Group
from usir_synapse.governance.admin import OWNER, invalid

if TYPE_CHECKING:
    from usir_synapse.common.router import Router

logger = logging.getLogger(__name__)

ACTION_RE = re.compile(r"[a-z]+\.[a-z_]+")
#: The part of an action's name before the dot: what it was done to.
KIND_RE = re.compile(r"[a-z]{1,32}")
ACTION_ID_RE = re.compile(r"[0-9]{15}\.[0-9]{6}\.[0-9a-f]{12}")
PAGE_SIZE = 50
#: Longer than any: the longest is an mxc:// URI, whose two parts may have 255 characters.
TARGET_MAX = 600


@dataclass(frozen=True)
class Action:
    action_id: str
    ts: int
    actor: str
    action: str
    target: str
    note: str | None

    def body(self) -> dict[str, Any]:
        """The ``Action`` of admin-governance.yaml."""
        body: dict[str, Any] = {
            "action_id": self.action_id,
            "ts": self.ts,
            "actor": self.actor,
            "action": self.action,
            "target": self.target,
        }
        if self.note:
            body["note"] = self.note
        return body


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
        return await self.page(None, None, None, limit)

    async def page(
        self, kind: str | None, target: str | None, before: str | None, limit: int
    ) -> list[Action]:
        """Newest first: the actions on ``kind`` of thing, on exactly ``target``, or all, that
        are older than the action with the ID ``before``."""
        return await self._db.run_db_interaction(
            "usir_governance_action_page", _page_txn, kind, target, before, limit
        )


def _insert_txn(txn: Any, row: Action) -> None:
    txn.execute(
        "INSERT INTO usir_governance_actions (action_id, ts, actor, action, target, note)"
        " VALUES (?, ?, ?, ?, ?, ?)",
        (row.action_id, row.ts, row.actor, row.action, row.target, row.note),
    )


def _page_txn(
    txn: Any, kind: str | None, target: str | None, before: str | None, limit: int
) -> list[Action]:
    sql = "SELECT action_id, ts, actor, action, target, note FROM usir_governance_actions"
    conditions: list[str] = []
    values: list[Any] = []
    if kind is not None:
        conditions.append("action LIKE ?")
        values.append(f"{kind}.%")  # KIND_RE: no wildcards in it
    if target is not None:
        conditions.append("target = ?")
        values.append(target)
    if before is not None:
        conditions.append("action_id < ?")
        values.append(before)
    if conditions:
        sql += " WHERE " + " AND ".join(conditions)
    txn.execute(sql + " ORDER BY action_id DESC LIMIT ?", (*values, limit))
    return [
        Action(str(action_id), int(ts), actor, action, target, note)
        for action_id, ts, actor, action, target, note in txn.fetchall()
    ]


class ActionsAdmin:
    """``GET /_usir/admin/v1/actions``: the log, for the operators of this server. Reading
    it is not an action, and nothing here changes or deletes a row; they are kept for
    good."""

    def __init__(self, log: ActionLog) -> None:
        self._log = log

    def register(self, router: Router) -> None:
        router.add(Group.ADMIN, "GET", "/actions", self.list, access=Access.ADMIN, owner=OWNER)

    async def list(self, call: Call) -> tuple[int, dict[str, Any]]:
        kind = call.query("kind")
        if kind is not None and KIND_RE.fullmatch(kind) is None:
            raise invalid("kind")
        target = call.query("target")
        if target is not None and not 0 < len(target) <= TARGET_MAX:
            raise invalid("target")
        before = call.query("cursor")
        if before is not None and ACTION_ID_RE.fullmatch(before) is None:
            raise invalid("cursor")
        rows = await self._log.page(kind, target, before, PAGE_SIZE + 1)
        answer: dict[str, Any] = {"v": 1, "items": [row.body() for row in rows[:PAGE_SIZE]]}
        if len(rows) > PAGE_SIZE:
            answer["next_cursor"] = rows[PAGE_SIZE - 1].action_id
        return 200, answer
