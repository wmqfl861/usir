# SPDX-License-Identifier: AGPL-3.0-only
"""The retention tables (``migrations/``): copies of other servers' communities, which of
those communities were dissolved, and the hours in which rooms got events. Each method is
one transaction."""

from __future__ import annotations

from collections.abc import Iterable
from typing import Any

from usir_synapse.common.migrations import DatabaseRunner


class Store:
    def __init__(self, db: DatabaseRunner) -> None:
        self._db = db
        #: Copies this process wrote down: a server that joins a big community is told of
        #: every removal there ever was, hundreds at once, and each names the same rooms.
        self._written: dict[str, str] = {}
        #: ``dissolved()`` as it was read last, and those written down since.
        self.known_dissolved: dict[str, int] = {}

    async def copies(self) -> dict[str, str]:
        """Room ID -> space ID of every copy written down."""

        def txn(t: Any) -> dict[str, str]:
            t.execute("SELECT room_id, space_id FROM usir_retention_copies")
            return {str(room_id): str(space_id) for room_id, space_id in t.fetchall()}

        return await self._db.run_db_interaction("usir_retention_copies", txn)

    async def add_copy(self, room_id: str, space_id: str, now: int) -> None:
        if self._written.get(room_id) == space_id:
            return

        def txn(t: Any) -> None:
            t.execute(
                "INSERT INTO usir_retention_copies (room_id, space_id, seen_ts) VALUES (?, ?, ?)"
                " ON CONFLICT (room_id) DO UPDATE SET space_id = excluded.space_id",
                (room_id, space_id, now),
            )

        self._written[room_id] = space_id
        try:
            await self._db.run_db_interaction("usir_retention_add_copy", txn)
        except BaseException:
            self._written.pop(room_id, None)
            raise

    async def forget_copies(self, room_ids: Iterable[str]) -> None:
        rows = [(room_id,) for room_id in room_ids]
        if not rows:
            return
        for (room_id,) in rows:
            self._written.pop(room_id, None)

        def txn(t: Any) -> None:
            for row in rows:
                t.execute("DELETE FROM usir_retention_copies WHERE room_id = ?", row)

        await self._db.run_db_interaction("usir_retention_forget_copies", txn)

    async def dissolved(self) -> dict[str, int]:
        """Space ID -> when this server learned that the community was dissolved."""

        def txn(t: Any) -> dict[str, int]:
            t.execute("SELECT space_id, dissolved_ts FROM usir_retention_dissolved")
            return {str(space_id): int(ts) for space_id, ts in t.fetchall()}

        rows = await self._db.run_db_interaction("usir_retention_dissolved", txn)
        self.known_dissolved = dict(rows)
        return rows

    async def add_dissolved(self, space_id: str, now: int) -> None:
        def txn(t: Any) -> None:
            t.execute(
                "INSERT INTO usir_retention_dissolved (space_id, dissolved_ts) VALUES (?, ?)"
                " ON CONFLICT (space_id) DO NOTHING",
                (space_id, now),
            )

        await self._db.run_db_interaction("usir_retention_add_dissolved", txn)
        self.known_dissolved.setdefault(space_id, now)

    async def forget_dissolved(self, space_ids: Iterable[str]) -> None:
        rows = [(space_id,) for space_id in space_ids]
        if not rows:
            return

        def txn(t: Any) -> None:
            for row in rows:
                t.execute("DELETE FROM usir_retention_dissolved WHERE space_id = ?", row)

        await self._db.run_db_interaction("usir_retention_forget_dissolved", txn)

    async def add_hour(self, room_id: str, hour: int) -> None:
        def txn(t: Any) -> None:
            t.execute(
                "INSERT INTO usir_retention_hours (room_id, hour) VALUES (?, ?)"
                " ON CONFLICT (room_id, hour) DO NOTHING",
                (room_id, hour),
            )

        await self._db.run_db_interaction("usir_retention_add_hour", txn)

    async def oldest_hours(self) -> dict[str, int]:
        """Room ID -> the oldest hour written down."""

        def txn(t: Any) -> dict[str, int]:
            t.execute("SELECT room_id, MIN(hour) FROM usir_retention_hours GROUP BY room_id")
            return {str(room_id): int(hour) for room_id, hour in t.fetchall()}

        return await self._db.run_db_interaction("usir_retention_oldest_hours", txn)

    async def forget_hours(self, room_ids: Iterable[str], up_to: int) -> None:
        """Forget these rooms' hours up to this one, itself included."""
        rows = [(room_id, up_to) for room_id in room_ids]
        if not rows:
            return

        def txn(t: Any) -> None:
            for row in rows:
                t.execute("DELETE FROM usir_retention_hours WHERE room_id = ? AND hour <= ?", row)

        await self._db.run_db_interaction("usir_retention_forget_hours", txn)
