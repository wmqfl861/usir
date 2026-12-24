# SPDX-License-Identifier: AGPL-3.0-only
"""The community tables (``migrations/``): what the reconciler must not forget.

Only what cannot be read back from the rooms is stored: which communities this
server runs, the accepted desired state, the rejected events and the channel rooms;
and which communities this server's accounts are in, which the rooms do not answer
quickly (``joins``). Each method is one transaction.
"""

from __future__ import annotations

import json
from dataclasses import dataclass
from typing import Any

from usir_synapse.common.migrations import DatabaseRunner

CREATING = "creating"
ACTIVE = "active"
DISSOLVING = "dissolving"
DISSOLVED = "dissolved"


@dataclass(frozen=True)
class SpaceRow:
    space_id: str
    owner: str
    state: str
    encrypted: bool
    created_ts: int
    #: The place up to which nothing of the space's state is missing (``merges``).
    state_seen: int | None = None


@dataclass(frozen=True)
class AcceptedRow:
    event_type: str
    state_key: str
    event_id: str
    content: dict[str, Any]


@dataclass(frozen=True)
class RejectedRow:
    event_id: str
    event_type: str
    state_key: str
    reason: str
    rejected_ts: int


@dataclass(frozen=True)
class ChannelRow:
    channel_id: str
    space_id: str
    key: str
    kind: str
    room_id: str | None
    created_by: str
    created_ts: int
    #: When the channel left the list, when nothing was left to do but to delete its room,
    #: and when that was done.
    removed_ts: int | None = None
    ended_ts: int | None = None
    deleted_ts: int | None = None

    @property
    def listed(self) -> bool:
        return self.removed_ts is None

    @property
    def over(self) -> bool:
        return self.ended_ts is not None or self.deleted_ts is not None


#: How long, at least, a request to create a community can be sent again.
REQUESTS_KEPT_MS = 86_400_000

_SPACE_COLUMNS = "space_id, owner, state, encrypted, created_ts, state_seen"
_CHANNEL_COLUMNS = (
    "channel_id, space_id, channel_key, kind, room_id, created_by, created_ts, removed_ts,"
    " ended_ts, deleted_ts"
)


def _space(row: tuple[Any, ...]) -> SpaceRow:
    return SpaceRow(
        space_id=str(row[0]),
        owner=str(row[1]),
        state=str(row[2]),
        encrypted=bool(row[3]),
        created_ts=int(row[4]),
        state_seen=None if row[5] is None else int(row[5]),
    )


def _channel(row: tuple[Any, ...]) -> ChannelRow:
    return ChannelRow(
        channel_id=str(row[0]),
        space_id=str(row[1]),
        key=str(row[2]),
        kind=str(row[3]),
        room_id=None if row[4] is None else str(row[4]),
        created_by=str(row[5]),
        created_ts=int(row[6]),
        removed_ts=None if row[7] is None else int(row[7]),
        ended_ts=None if row[8] is None else int(row[8]),
        deleted_ts=None if row[9] is None else int(row[9]),
    )


class Store:
    def __init__(self, db: DatabaseRunner) -> None:
        self._db = db

    # -- communities ----------------------------------------------------------

    async def spaces(self) -> list[SpaceRow]:
        def txn(t: Any) -> list[SpaceRow]:
            t.execute(
                f"SELECT {_SPACE_COLUMNS} FROM usir_community_spaces"  # noqa: S608
                " ORDER BY created_ts"
            )
            return [_space(row) for row in t.fetchall()]

        return await self._db.run_db_interaction("usir_community_spaces", txn)

    async def space(self, space_id: str) -> SpaceRow | None:
        def txn(t: Any) -> SpaceRow | None:
            t.execute(
                f"SELECT {_SPACE_COLUMNS} FROM usir_community_spaces"  # noqa: S608
                " WHERE space_id = ?",
                (space_id,),
            )
            row = t.fetchone()
            return _space(row) if row else None

        return await self._db.run_db_interaction("usir_community_space", txn)

    async def add_space(
        self, space_id: str, owner: str, encrypted: bool, now: int, request_id: str | None = None
    ) -> None:
        """Record a community being created. Repeating it changes nothing. ``request_id``: the
        number that the app gave the request, for ``created_with``."""

        def txn(t: Any) -> None:
            t.execute(
                "INSERT INTO usir_community_spaces"
                " (space_id, owner, state, encrypted, created_ts, updated_ts)"
                " VALUES (?, ?, ?, ?, ?, ?) ON CONFLICT (space_id) DO NOTHING",
                (space_id, owner, CREATING, encrypted, now, now),
            )
            t.execute(
                "DELETE FROM usir_community_requests WHERE created_ts <= ?",
                (now - REQUESTS_KEPT_MS,),
            )
            if request_id is not None:
                t.execute(
                    "INSERT INTO usir_community_requests"
                    " (user_id, request_id, space_id, created_ts) VALUES (?, ?, ?, ?)"
                    " ON CONFLICT (user_id, request_id) DO UPDATE"
                    " SET space_id = excluded.space_id, created_ts = excluded.created_ts",
                    (owner, request_id, space_id, now),
                )

        await self._db.run_db_interaction("usir_community_add_space", txn)

    async def created_with(self, user_id: str, request_id: str) -> SpaceRow | None:
        """The community that came of an account's request with this number."""

        def txn(t: Any) -> SpaceRow | None:
            t.execute(
                f"SELECT {_SPACE_COLUMNS} FROM usir_community_spaces WHERE space_id ="  # noqa: S608
                " (SELECT space_id FROM usir_community_requests"
                " WHERE user_id = ? AND request_id = ?)",
                (user_id, request_id),
            )
            row = t.fetchone()
            return _space(row) if row else None

        return await self._db.run_db_interaction("usir_community_created_with", txn)

    async def update_space(
        self,
        space_id: str,
        now: int,
        *,
        owner: str | None = None,
        state: str | None = None,
        encrypted: bool | None = None,
    ) -> None:
        sets, args = ["updated_ts = ?"], [now]
        for column, value in (("owner", owner), ("state", state), ("encrypted", encrypted)):
            if value is not None:
                sets.append(f"{column} = ?")
                args.append(value)

        def txn(t: Any) -> None:
            t.execute(
                f"UPDATE usir_community_spaces SET {', '.join(sets)}"  # noqa: S608
                " WHERE space_id = ?",
                (*args, space_id),
            )

        await self._db.run_db_interaction("usir_community_update_space", txn)

    async def set_state_seen(self, space_id: str, place: int) -> None:
        def txn(t: Any) -> None:
            t.execute(
                "UPDATE usir_community_spaces SET state_seen = ? WHERE space_id = ?",
                (place, space_id),
            )

        await self._db.run_db_interaction("usir_community_state_seen", txn)

    async def set_pending(self, space_id: str, since: int | None) -> None:
        """Mark a community as having unfinished work (a mark keeps its first time),
        or clear the mark (``None``)."""

        def txn(t: Any) -> None:
            if since is None:
                t.execute(
                    "UPDATE usir_community_spaces SET pending_since = NULL"
                    " WHERE space_id = ? AND pending_since IS NOT NULL",
                    (space_id,),
                )
            else:
                t.execute(
                    "UPDATE usir_community_spaces SET pending_since = ?"
                    " WHERE space_id = ? AND pending_since IS NULL",
                    (since, space_id),
                )

        await self._db.run_db_interaction("usir_community_set_pending", txn)

    async def behind(self) -> list[tuple[str, int]]:
        """The communities that this server may have lost something of (``recovery``), and where
        the stream of events went on from after the restore. The deployment's
        ``after-restore.sql`` puts that into ``pending_since``, below zero."""

        def txn(t: Any) -> list[tuple[str, int]]:
            t.execute(
                "SELECT space_id, -pending_since FROM usir_community_spaces"
                " WHERE pending_since < 0 AND state <> ?",
                (DISSOLVED,),
            )
            return [(str(row[0]), int(row[1])) for row in t.fetchall()]

        return await self._db.run_db_interaction("usir_community_behind", txn)

    async def pending_spaces(self) -> list[str]:
        """Communities with unfinished work, the longest waiting first."""

        def txn(t: Any) -> list[str]:
            t.execute(
                "SELECT space_id FROM usir_community_spaces"
                " WHERE pending_since IS NOT NULL AND state <> ?"
                " ORDER BY pending_since, space_id",
                (DISSOLVED,),
            )
            return [str(row[0]) for row in t.fetchall()]

        return await self._db.run_db_interaction("usir_community_pending_spaces", txn)

    async def forget_space(self, space_id: str) -> None:
        """A community whose space was never finished: drop every row of it."""

        def txn(t: Any) -> None:
            for table in (
                "usir_community_spaces",
                "usir_community_accepted",
                "usir_community_rejected",
                "usir_community_channels",
                "usir_community_joined",
                "usir_community_requests",
                "usir_community_answers",
            ):
                t.execute(f"DELETE FROM {table} WHERE space_id = ?", (space_id,))  # noqa: S608

        await self._db.run_db_interaction("usir_community_forget_space", txn)

    async def owned_count(self, owner: str) -> int:
        """Communities of this owner that are not dissolved (or being dissolved)."""

        def txn(t: Any) -> int:
            t.execute(
                "SELECT COUNT(*) FROM usir_community_spaces WHERE owner = ? AND state IN (?, ?)",
                (owner, CREATING, ACTIVE),
            )
            row = t.fetchone()
            return int(row[0]) if row else 0

        return await self._db.run_db_interaction("usir_community_owned_count", txn)

    # -- communities of this server's accounts ---------------------------------

    async def joined_spaces(self, user_id: str) -> list[str]:
        """The communities this account is in, of this server and of others."""

        def txn(t: Any) -> list[str]:
            t.execute(
                "SELECT space_id FROM usir_community_joined WHERE user_id = ? ORDER BY space_id",
                (user_id,),
            )
            return [str(row[0]) for row in t.fetchall()]

        return await self._db.run_db_interaction("usir_community_joined_spaces", txn)

    async def add_joined(self, user_id: str, space_id: str) -> bool:
        """The account is in the community now; False if it was already."""

        def txn(t: Any) -> bool:
            t.execute(
                "INSERT INTO usir_community_joined (user_id, space_id) VALUES (?, ?)"
                " ON CONFLICT (user_id, space_id) DO NOTHING",
                (user_id, space_id),
            )
            return bool(t.rowcount > 0)

        return await self._db.run_db_interaction("usir_community_add_joined", txn)

    async def remove_joined(self, user_id: str, space_id: str) -> bool:
        """The account is not in the community, or in the room at all; False if it was not
        known to be."""

        def txn(t: Any) -> bool:
            t.execute(
                "DELETE FROM usir_community_joined WHERE user_id = ? AND space_id = ?",
                (user_id, space_id),
            )
            return bool(t.rowcount > 0)

        return await self._db.run_db_interaction("usir_community_remove_joined", txn)

    async def sync_joined(self, space_id: str, members: set[str]) -> list[str]:
        """Add the rows missing for these members of a community; returns the accounts
        that have a row but are not among them."""

        def txn(t: Any) -> list[str]:
            t.execute("SELECT user_id FROM usir_community_joined WHERE space_id = ?", (space_id,))
            rows = {str(row[0]) for row in t.fetchall()}
            for user_id in sorted(members - rows):
                t.execute(
                    "INSERT INTO usir_community_joined (user_id, space_id) VALUES (?, ?)"
                    " ON CONFLICT (user_id, space_id) DO NOTHING",
                    (user_id, space_id),
                )
            return sorted(rows - members)

        return await self._db.run_db_interaction("usir_community_sync_joined", txn)

    # -- what applicants answered (``knocks``) -----------------------------------

    async def note_answer(self, space_id: str, user_id: str, event_id: str) -> None:
        """An application with an answer is there. Repeating it changes nothing."""

        def txn(t: Any) -> None:
            t.execute(
                "INSERT INTO usir_community_answers (event_id, space_id, user_id)"
                " VALUES (?, ?, ?) ON CONFLICT (event_id) DO NOTHING",
                (event_id, space_id, user_id),
            )

        await self._db.run_db_interaction("usir_community_note_answer", txn)

    async def answers(self, space_id: str) -> dict[str, str]:
        """The applications whose answer is still there, and who applied."""

        def txn(t: Any) -> dict[str, str]:
            t.execute(
                "SELECT event_id, user_id FROM usir_community_answers WHERE space_id = ?",
                (space_id,),
            )
            return {str(row[0]): str(row[1]) for row in t.fetchall()}

        return await self._db.run_db_interaction("usir_community_answers", txn)

    async def forget_answer(self, event_id: str) -> None:
        def txn(t: Any) -> None:
            t.execute("DELETE FROM usir_community_answers WHERE event_id = ?", (event_id,))

        await self._db.run_db_interaction("usir_community_forget_answer", txn)

    # -- accepted and rejected desired state ----------------------------------

    async def accepted(self, space_id: str) -> dict[tuple[str, str], AcceptedRow]:
        def txn(t: Any) -> dict[tuple[str, str], AcceptedRow]:
            t.execute(
                "SELECT event_type, state_key, event_id, content FROM usir_community_accepted"
                " WHERE space_id = ?",
                (space_id,),
            )
            rows = [
                AcceptedRow(str(r[0]), str(r[1]), str(r[2]), json.loads(r[3])) for r in t.fetchall()
            ]
            return {(row.event_type, row.state_key): row for row in rows}

        return await self._db.run_db_interaction("usir_community_accepted", txn)

    async def accept(
        self,
        space_id: str,
        event_type: str,
        state_key: str,
        event_id: str,
        content: Any,
        now: int,
    ) -> None:
        raw = json.dumps(content, sort_keys=True, separators=(",", ":"))

        def txn(t: Any) -> None:
            t.execute(
                "INSERT INTO usir_community_accepted"
                " (space_id, event_type, state_key, event_id, content, accepted_ts)"
                " VALUES (?, ?, ?, ?, ?, ?)"
                " ON CONFLICT (space_id, event_type, state_key) DO UPDATE SET"
                " event_id = excluded.event_id, content = excluded.content,"
                " accepted_ts = excluded.accepted_ts",
                (space_id, event_type, state_key, event_id, raw, now),
            )

        await self._db.run_db_interaction("usir_community_accept", txn)

    async def reject(
        self, space_id: str, event_id: str, event_type: str, state_key: str, reason: str, now: int
    ) -> None:
        def txn(t: Any) -> None:
            t.execute(
                "INSERT INTO usir_community_rejected"
                " (space_id, event_id, event_type, state_key, reason, rejected_ts)"
                " VALUES (?, ?, ?, ?, ?, ?) ON CONFLICT (space_id, event_id) DO NOTHING",
                (space_id, event_id, event_type, state_key, reason, now),
            )

        await self._db.run_db_interaction("usir_community_reject", txn)

    async def rejected(self, space_id: str, limit: int) -> list[RejectedRow]:
        """The newest rejections first."""

        def txn(t: Any) -> list[RejectedRow]:
            t.execute(
                "SELECT event_id, event_type, state_key, reason, rejected_ts"
                " FROM usir_community_rejected WHERE space_id = ?"
                " ORDER BY rejected_ts DESC, event_id LIMIT ?",
                (space_id, limit),
            )
            return [
                RejectedRow(str(r[0]), str(r[1]), str(r[2]), str(r[3]), int(r[4]))
                for r in t.fetchall()
            ]

        return await self._db.run_db_interaction("usir_community_rejected", txn)

    async def rejected_ids(self, space_id: str, event_ids: list[str]) -> set[str]:
        if not event_ids:
            return set()

        def txn(t: Any) -> set[str]:
            found: set[str] = set()
            for start in range(0, len(event_ids), 100):
                chunk = event_ids[start : start + 100]
                marks = ", ".join("?" for _ in chunk)
                t.execute(
                    "SELECT event_id FROM usir_community_rejected"  # noqa: S608
                    f" WHERE space_id = ? AND event_id IN ({marks})",
                    (space_id, *chunk),
                )
                found.update(str(r[0]) for r in t.fetchall())
            return found

        return await self._db.run_db_interaction("usir_community_rejected_ids", txn)

    # -- channels -------------------------------------------------------------

    async def channels(self, space_id: str) -> list[ChannelRow]:
        def txn(t: Any) -> list[ChannelRow]:
            t.execute(
                f"SELECT {_CHANNEL_COLUMNS} FROM usir_community_channels"  # noqa: S608
                " WHERE space_id = ? ORDER BY created_ts, channel_id",
                (space_id,),
            )
            return [_channel(row) for row in t.fetchall()]

        return await self._db.run_db_interaction("usir_community_channels", txn)

    async def all_channels(self) -> list[ChannelRow]:
        def txn(t: Any) -> list[ChannelRow]:
            t.execute(
                f"SELECT {_CHANNEL_COLUMNS} FROM usir_community_channels"  # noqa: S608
                " WHERE deleted_ts IS NULL AND room_id IS NOT NULL"
            )
            return [_channel(row) for row in t.fetchall()]

        return await self._db.run_db_interaction("usir_community_all_channels", txn)

    async def add_channel(self, row: ChannelRow) -> None:
        def txn(t: Any) -> None:
            t.execute(
                f"INSERT INTO usir_community_channels ({_CHANNEL_COLUMNS})"  # noqa: S608
                " VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                (
                    row.channel_id,
                    row.space_id,
                    row.key,
                    row.kind,
                    row.room_id,
                    row.created_by,
                    row.created_ts,
                    row.removed_ts,
                    row.ended_ts,
                    row.deleted_ts,
                ),
            )

        await self._db.run_db_interaction("usir_community_add_channel", txn)

    async def claim_channel_room(self, space_id: str, key: str, room_id: str) -> bool:
        """Fill in the room of the channel being created with this key. Called while
        Synapse creates the room; False if no channel of the space is waiting for one."""

        def txn(t: Any) -> bool:
            t.execute(
                "SELECT channel_id FROM usir_community_channels WHERE room_id = ?", (room_id,)
            )
            if t.fetchone():
                return True
            t.execute(
                "SELECT channel_id FROM usir_community_channels WHERE space_id = ?"
                " AND channel_key = ? AND room_id IS NULL AND removed_ts IS NULL"
                " ORDER BY created_ts DESC",
                (space_id, key),
            )
            row = t.fetchone()
            if row is None:
                return False
            t.execute(
                "UPDATE usir_community_channels SET room_id = ? WHERE channel_id = ?",
                (room_id, row[0]),
            )
            return True

        return await self._db.run_db_interaction("usir_community_claim_room", txn)

    async def set_channel_room(self, channel_id: str, room_id: str | None) -> None:
        def txn(t: Any) -> None:
            t.execute(
                "UPDATE usir_community_channels SET room_id = ? WHERE channel_id = ?",
                (room_id, channel_id),
            )

        await self._db.run_db_interaction("usir_community_set_room", txn)

    async def mark_channel(
        self,
        channel_id: str,
        *,
        removed_ts: int | None = None,
        ended_ts: int | None = None,
        deleted_ts: int | None = None,
    ) -> None:
        """Write down when each of these happened; the first time counts."""
        times = (("removed_ts", removed_ts), ("ended_ts", ended_ts), ("deleted_ts", deleted_ts))

        def txn(t: Any) -> None:
            for column, ts in times:
                if ts is not None:
                    t.execute(
                        f"UPDATE usir_community_channels SET {column} = ?"  # noqa: S608
                        f" WHERE channel_id = ? AND {column} IS NULL",
                        (ts, channel_id),
                    )

        await self._db.run_db_interaction("usir_community_mark_channel", txn)

    # -- rooms that are over ---------------------------------------------------

    async def space_ended(self, space_id: str, now: int) -> None:
        """Everyone is out of a dissolved community."""

        def txn(t: Any) -> None:
            t.execute(
                "UPDATE usir_community_spaces SET state = ?, ended_ts = ?, updated_ts = ?"
                " WHERE space_id = ?",
                (DISSOLVED, now, now, space_id),
            )

        await self._db.run_db_interaction("usir_community_space_ended", txn)

    async def ended_rooms(self, channels_before: int, spaces_before: int) -> list[str]:
        """The rooms still to delete: channels that ended until the first time, spaces
        until the second."""

        def txn(t: Any) -> list[str]:
            t.execute(
                "SELECT room_id FROM usir_community_channels WHERE ended_ts <= ?"
                " AND deleted_ts IS NULL AND room_id IS NOT NULL ORDER BY ended_ts, room_id",
                (channels_before,),
            )
            rooms = [str(row[0]) for row in t.fetchall()]
            t.execute(
                "SELECT space_id FROM usir_community_spaces WHERE ended_ts <= ?"
                " AND deleted_ts IS NULL ORDER BY ended_ts, space_id",
                (spaces_before,),
            )
            return rooms + [str(row[0]) for row in t.fetchall()]

        return await self._db.run_db_interaction("usir_community_ended_rooms", txn)

    async def room_deleted(self, room_id: str, now: int) -> None:
        """A room of ``ended_rooms`` is gone."""

        def txn(t: Any) -> None:
            t.execute(
                "UPDATE usir_community_channels SET deleted_ts = ?"
                " WHERE room_id = ? AND deleted_ts IS NULL",
                (now, room_id),
            )
            t.execute(
                "UPDATE usir_community_spaces SET deleted_ts = ?"
                " WHERE space_id = ? AND deleted_ts IS NULL",
                (now, room_id),
            )
            t.execute("DELETE FROM usir_community_answers WHERE space_id = ?", (room_id,))

        await self._db.run_db_interaction("usir_community_room_deleted", txn)
