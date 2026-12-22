# SPDX-License-Identifier: AGPL-3.0-only
"""The retention tables (``migrations/``): copies of other servers' communities and
which of those communities were dissolved. Each method is one transaction."""

from __future__ import annotations

from collections.abc import Iterable
from typing import Any

from usir_synapse.common.migrations import DatabaseRunner


class Store:
    def __init__(self, db: DatabaseRunner) -> None:
        self._db = db

    async def copies(self) -> dict[str, str]:
        """Room ID -> space ID of every copy written down."""

        def txn(t: Any) -> dict[str, str]:
            t.execute("SELECT room_id, space_id FROM usir_retention_copies")
            return {str(room_id): str(space_id) for room_id, space_id in t.fetchall()}

        return await self._db.run_db_interaction("usir_retention_copies", txn)

    async def add_copy(self, room_id: str, space_id: str, now: int) -> None:
        def txn(t: Any) -> None:
            t.execute(
                "INSERT INTO usir_retention_copies (room_id, space_id, seen_ts) VALUES (?, ?, ?)"
                " ON CONFLICT (room_id) DO UPDATE SET space_id = excluded.space_id",
                (room_id, space_id, now),
            )

        await self._db.run_db_interaction("usir_retention_add_copy", txn)

    async def forget_copies(self, room_ids: Iterable[str]) -> None:
        rows = [(room_id,) for room_id in room_ids]
        if not rows:
            return

        def txn(t: Any) -> None:
            for row in rows:
                t.execute("DELETE FROM usir_retention_copies WHERE room_id = ?", row)

        await self._db.run_db_interaction("usir_retention_forget_copies", txn)

    async def dissolved(self) -> dict[str, int]:
        """Space ID -> when this server learned that the community was dissolved."""

        def txn(t: Any) -> dict[str, int]:
            t.execute("SELECT space_id, dissolved_ts FROM usir_retention_dissolved")
            return {str(space_id): int(ts) for space_id, ts in t.fetchall()}

        return await self._db.run_db_interaction("usir_retention_dissolved", txn)

    async def add_dissolved(self, space_id: str, now: int) -> None:
        def txn(t: Any) -> None:
            t.execute(
                "INSERT INTO usir_retention_dissolved (space_id, dissolved_ts) VALUES (?, ?)"
                " ON CONFLICT (space_id) DO NOTHING",
                (space_id, now),
            )

        await self._db.run_db_interaction("usir_retention_add_dissolved", txn)

    async def forget_dissolved(self, space_ids: Iterable[str]) -> None:
        rows = [(space_id,) for space_id in space_ids]
        if not rows:
            return

        def txn(t: Any) -> None:
            for row in rows:
                t.execute("DELETE FROM usir_retention_dissolved WHERE space_id = ?", row)

        await self._db.run_db_interaction("usir_retention_forget_dissolved", txn)
