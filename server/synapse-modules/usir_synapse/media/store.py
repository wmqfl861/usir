# SPDX-License-Identifier: AGPL-3.0-only
"""The media tables (``migrations/``). Each method is one transaction."""

from __future__ import annotations

from collections.abc import Iterable
from dataclasses import dataclass
from typing import Any

from usir_synapse.common.migrations import DatabaseRunner

DECLARED = "declared"
UPLOADED = "uploaded"
CONFIRMED = "confirmed"
#: Categories of community files: the kind of the channel, the community's picture, or the
#: one that a member shows in this community only.
CHAT = "chat"
FILES = "files"
ANNOUNCEMENT = "announcement"
AVATAR = "avatar"
MEMBER_AVATAR = "member"
DM = "dm"
PROFILE = "profile"


@dataclass(frozen=True)
class Claim:
    claim_id: str
    user_id: str
    media_id: str
    category: str
    space_id: str | None
    channel_key: str | None
    channel_room_id: str | None
    size: int
    state: str
    declared_ts: int
    uploaded_ts: int | None
    confirmed_ts: int | None
    event_id: str | None

    @property
    def event_room(self) -> str | None:
        """The room of the event the claim is confirmed with: its channel, or the space
        for the community's picture and a member's. None for a DM file, whose event may be
        in any room, and for a profile picture, which has no event."""
        pictures = (AVATAR, MEMBER_AVATAR)
        return self.space_id if self.category in pictures else self.channel_room_id

    def same_content(self, other: Claim) -> bool:
        """Whether a second declaration of the address says the same as this one."""
        return (
            self.user_id,
            self.category,
            self.space_id,
            self.channel_key,
            self.size,
        ) == (other.user_id, other.category, other.space_id, other.channel_key, other.size)


_COLUMNS = (
    "claim_id, user_id, media_id, category, space_id, channel_key, channel_room_id, size,"
    " state, declared_ts, uploaded_ts, confirmed_ts, event_id"
)


def _optional_int(value: Any) -> int | None:
    return None if value is None else int(value)


def _optional_str(value: Any) -> str | None:
    return None if value is None else str(value)


def _claim(row: tuple[Any, ...]) -> Claim:
    return Claim(
        claim_id=str(row[0]),
        user_id=str(row[1]),
        media_id=str(row[2]),
        category=str(row[3]),
        space_id=_optional_str(row[4]),
        channel_key=_optional_str(row[5]),
        channel_room_id=_optional_str(row[6]),
        size=int(row[7]),
        state=str(row[8]),
        declared_ts=int(row[9]),
        uploaded_ts=_optional_int(row[10]),
        confirmed_ts=_optional_int(row[11]),
        event_id=_optional_str(row[12]),
    )


@dataclass(frozen=True)
class Usage:
    """Bytes the claims hold for the four limits."""

    account: int
    member: int
    community: int


class Store:
    def __init__(self, db: DatabaseRunner) -> None:
        self._db = db

    async def add_claim(self, claim: Claim) -> Claim:
        """Store a new claim, or return the claim already made for the address."""

        def txn(t: Any) -> Claim:
            t.execute(
                f"SELECT {_COLUMNS} FROM usir_media_claims WHERE media_id = ?",  # noqa: S608
                (claim.media_id,),
            )
            row = t.fetchone()
            if row is not None:
                return _claim(row)
            t.execute(
                f"INSERT INTO usir_media_claims ({_COLUMNS})"  # noqa: S608
                " VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                (
                    claim.claim_id,
                    claim.user_id,
                    claim.media_id,
                    claim.category,
                    claim.space_id,
                    claim.channel_key,
                    claim.channel_room_id,
                    claim.size,
                    claim.state,
                    claim.declared_ts,
                    claim.uploaded_ts,
                    claim.confirmed_ts,
                    claim.event_id,
                ),
            )
            return claim

        return await self._db.run_db_interaction("usir_media_add_claim", txn)

    async def claim(self, claim_id: str) -> Claim | None:
        return await self._one("claim_id", claim_id)

    async def claim_for_media(self, media_id: str) -> Claim | None:
        return await self._one("media_id", media_id)

    async def _one(self, column: str, value: str) -> Claim | None:
        def txn(t: Any) -> Claim | None:
            t.execute(
                f"SELECT {_COLUMNS} FROM usir_media_claims WHERE {column} = ?",  # noqa: S608
                (value,),
            )
            row = t.fetchone()
            return _claim(row) if row else None

        return await self._db.run_db_interaction("usir_media_claim", txn)

    async def usage(self, user_id: str, space_id: str | None) -> Usage:
        def txn(t: Any) -> Usage:
            t.execute(
                "SELECT COALESCE(SUM(size), 0) FROM usir_media_claims WHERE user_id = ?",
                (user_id,),
            )
            account = int(t.fetchone()[0])
            member = community = 0
            if space_id is not None:
                t.execute(
                    "SELECT COALESCE(SUM(size), 0) FROM usir_media_claims"
                    " WHERE space_id = ? AND user_id = ?",
                    (space_id, user_id),
                )
                member = int(t.fetchone()[0])
                t.execute(
                    "SELECT COALESCE(SUM(size), 0) FROM usir_media_claims WHERE space_id = ?",
                    (space_id,),
                )
                community = int(t.fetchone()[0])
            return Usage(account, member, community)

        return await self._db.run_db_interaction("usir_media_usage", txn)

    async def open_claim_of_size(self, user_id: str, size: int) -> bool:
        """Whether the account declared a file of this size that has not arrived yet."""

        def txn(t: Any) -> bool:
            t.execute(
                "SELECT 1 FROM usir_media_claims WHERE user_id = ? AND size = ? AND state = ?",
                (user_id, size, DECLARED),
            )
            return t.fetchone() is not None

        return await self._db.run_db_interaction("usir_media_open_claim", txn)

    async def mark_uploaded(self, claim_id: str, now: int) -> None:
        def txn(t: Any) -> None:
            t.execute(
                "UPDATE usir_media_claims SET state = ?, uploaded_ts = ?"
                " WHERE claim_id = ? AND state = ?",
                (UPLOADED, now, claim_id, DECLARED),
            )

        await self._db.run_db_interaction("usir_media_mark_uploaded", txn)

    async def confirm(self, claim: Claim, event_id: str | None, now: int) -> None:
        # Nobody has to look again at the event of a member's picture (``deletions``). For the
        # picture of a profile it is the profile (``expiry``).
        has_room = claim.event_room is not None and claim.category != MEMBER_AVATAR
        looked_at = claim.category == PROFILE or (event_id is not None and has_room)
        checked = now if looked_at else None

        def txn(t: Any) -> None:
            t.execute(
                "UPDATE usir_media_claims SET state = ?, confirmed_ts = ?, event_id = ?,"
                " checked_ts = ? WHERE claim_id = ?",
                (CONFIRMED, now, event_id, checked, claim.claim_id),
            )

        await self._db.run_db_interaction("usir_media_confirm", txn)

    async def unconfirm_pictures(self, user_id: str) -> int:
        """The account's pictures, in its profile and in single communities, are as if they
        had never been confirmed; returns how many were."""

        def txn(t: Any) -> int:
            t.execute(
                "UPDATE usir_media_claims SET state = ?, confirmed_ts = NULL, event_id = NULL,"
                " checked_ts = NULL WHERE user_id = ? AND category IN (?, ?) AND state = ?",
                (UPLOADED, user_id, PROFILE, MEMBER_AVATAR, CONFIRMED),
            )
            return int(t.rowcount or 0)

        return await self._db.run_db_interaction("usir_media_unconfirm_pictures", txn)

    async def claims_of_event(self, event_id: str) -> list[Claim]:
        """The files confirmed with an event, usually a file and its thumbnail."""

        def txn(t: Any) -> list[Claim]:
            t.execute(
                f"SELECT {_COLUMNS} FROM usir_media_claims"  # noqa: S608
                " WHERE event_id = ? ORDER BY claim_id",
                (event_id,),
            )
            return [_claim(row) for row in t.fetchall()]

        return await self._db.run_db_interaction("usir_media_claims_of_event", txn)

    async def checked_before(
        self, before: int, limit: int, *, of_profiles: bool = False
    ) -> list[Claim]:
        """Claims whose event was last looked at by then (``deletions``), the longest ago
        first; or the pictures of profiles, where that is the profile (``expiry``)."""
        equals = "=" if of_profiles else "<>"

        def txn(t: Any) -> list[Claim]:
            t.execute(
                f"SELECT {_COLUMNS} FROM usir_media_claims"  # noqa: S608
                f" WHERE checked_ts <= ? AND category {equals} ?"
                " ORDER BY checked_ts, claim_id LIMIT ?",
                (before, PROFILE, limit),
            )
            return [_claim(row) for row in t.fetchall()]

        return await self._db.run_db_interaction("usir_media_checked_before", txn)

    async def mark_checked(self, claim_id: str, now: int) -> None:
        def txn(t: Any) -> None:
            t.execute(
                "UPDATE usir_media_claims SET checked_ts = ? WHERE claim_id = ?", (now, claim_id)
            )

        await self._db.run_db_interaction("usir_media_mark_checked", txn)

    async def delete_claim(self, claim_id: str) -> None:
        def txn(t: Any) -> None:
            t.execute("DELETE FROM usir_media_claims WHERE claim_id = ?", (claim_id,))

        await self._db.run_db_interaction("usir_media_delete_claim", txn)

    async def forget_media(self, media_id: str) -> bool:
        """Drop the claim and the system record of a file that is gone; whether any was."""

        def txn(t: Any) -> bool:
            t.execute("DELETE FROM usir_media_claims WHERE media_id = ?", (media_id,))
            claims = int(t.rowcount or 0)
            t.execute("DELETE FROM usir_media_system WHERE media_id = ?", (media_id,))
            return claims + int(t.rowcount or 0) > 0

        return await self._db.run_db_interaction("usir_media_forget_media", txn)

    async def unconfirmed_before(self, declared_before: int, limit: int) -> list[Claim]:
        def txn(t: Any) -> list[Claim]:
            t.execute(
                f"SELECT {_COLUMNS} FROM usir_media_claims"  # noqa: S608
                " WHERE state <> ? AND declared_ts <= ? ORDER BY declared_ts LIMIT ?",
                (CONFIRMED, declared_before, limit),
            )
            return [_claim(row) for row in t.fetchall()]

        return await self._db.run_db_interaction("usir_media_unconfirmed", txn)

    async def uploaded_in(self, categories: Iterable[str], after: str, limit: int) -> list[Claim]:
        """Claims with a file, of these categories, by claim ID after ``after``."""
        wanted = sorted(set(categories))
        marks = ", ".join("?" for _ in wanted)

        def txn(t: Any) -> list[Claim]:
            t.execute(
                f"SELECT {_COLUMNS} FROM usir_media_claims"  # noqa: S608
                f" WHERE category IN ({marks}) AND state <> ? AND claim_id > ?"
                " ORDER BY claim_id LIMIT ?",
                (*wanted, DECLARED, after, limit),
            )
            return [_claim(row) for row in t.fetchall()]

        return await self._db.run_db_interaction("usir_media_uploaded_in", txn)

    async def spaces(self) -> list[str]:
        def txn(t: Any) -> list[str]:
            t.execute("SELECT DISTINCT space_id FROM usir_media_claims WHERE space_id IS NOT NULL")
            return [str(row[0]) for row in t.fetchall()]

        return await self._db.run_db_interaction("usir_media_spaces", txn)

    async def claims_in(self, space_id: str, after: str, limit: int) -> list[Claim]:
        def txn(t: Any) -> list[Claim]:
            t.execute(
                f"SELECT {_COLUMNS} FROM usir_media_claims"  # noqa: S608
                " WHERE space_id = ? AND claim_id > ? ORDER BY claim_id LIMIT ?",
                (space_id, after, limit),
            )
            return [_claim(row) for row in t.fetchall()]

        return await self._db.run_db_interaction("usir_media_claims_in", txn)

    async def members_usage(self, space_id: str) -> list[tuple[str, int]]:
        def txn(t: Any) -> list[tuple[str, int]]:
            t.execute(
                "SELECT user_id, SUM(size) FROM usir_media_claims WHERE space_id = ?"
                " GROUP BY user_id ORDER BY user_id",
                (space_id,),
            )
            return [(str(row[0]), int(row[1])) for row in t.fetchall()]

        return await self._db.run_db_interaction("usir_media_members_usage", txn)

    # -- the system category ----------------------------------------------------

    async def add_system_bytes(self, user_id: str, day_ts: int, size: int, limit: int) -> bool:
        """Count an upload against the day's limit; False (and nothing counted) if over."""

        def txn(t: Any) -> bool:
            t.execute(
                "SELECT bytes FROM usir_media_system_usage WHERE user_id = ? AND day_ts = ?",
                (user_id, day_ts),
            )
            row = t.fetchone()
            used = int(row[0]) if row else 0
            if used + size > limit:
                return False
            if row is None:
                t.execute(
                    "INSERT INTO usir_media_system_usage (user_id, day_ts, bytes) VALUES (?, ?, ?)",
                    (user_id, day_ts, size),
                )
            else:
                t.execute(
                    "UPDATE usir_media_system_usage SET bytes = ? WHERE user_id = ? AND day_ts = ?",
                    (used + size, user_id, day_ts),
                )
            return True

        return await self._db.run_db_interaction("usir_media_system_bytes", txn)

    async def add_system_file(self, media_id: str, size: int, now: int) -> None:
        def txn(t: Any) -> None:
            t.execute(
                "INSERT INTO usir_media_system (media_id, size, uploaded_ts) VALUES (?, ?, ?)"
                " ON CONFLICT (media_id) DO NOTHING",
                (media_id, size, now),
            )

        await self._db.run_db_interaction("usir_media_system_file", txn)

    async def system_files_before(self, uploaded_before: int, limit: int) -> list[str]:
        def txn(t: Any) -> list[str]:
            t.execute(
                "SELECT media_id FROM usir_media_system WHERE uploaded_ts <= ?"
                " ORDER BY uploaded_ts LIMIT ?",
                (uploaded_before, limit),
            )
            return [str(row[0]) for row in t.fetchall()]

        return await self._db.run_db_interaction("usir_media_system_files", txn)

    async def delete_system_file(self, media_id: str) -> None:
        def txn(t: Any) -> None:
            t.execute("DELETE FROM usir_media_system WHERE media_id = ?", (media_id,))

        await self._db.run_db_interaction("usir_media_delete_system_file", txn)

    async def forget_system_days(self, before_day_ts: int) -> None:
        def txn(t: Any) -> None:
            t.execute("DELETE FROM usir_media_system_usage WHERE day_ts < ?", (before_day_ts,))

        await self._db.run_db_interaction("usir_media_forget_system_days", txn)
