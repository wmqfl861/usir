# SPDX-License-Identifier: AGPL-3.0-only
"""The operator's announcements (admin-governance.yaml, ``announcements``), published in
``server_info.announcements`` (contracts/http/client-auth.yaml, WP1).

The server cannot email or text its users, so the operator tells them things, a
shutdown included (R01-09), through announcements that the apps show after they
start. ``GET``, ``POST /announcements`` and ``PUT``, ``DELETE
/announcements/{announcement_id}`` behind the admin session; the server makes up the
id and sets ``ts`` to the time of publishing or of the last change, so an app that
compares id and ts sees a changed announcement as new.

Kept in ``usir_governance_announcements`` and in memory. server_info runs its provider
on every request, before login and on every app start, so the provider reads memory
only and hands out new objects each time. Changes go to the database first and then
to memory; the list is read again every minute, like the block lists. At most
``MAX_COUNT`` announcements, together at most ``MAX_BYTES`` as compact JSON in UTF-8,
because every app downloads them: a change beyond either answers 413 ``M_TOO_LARGE``
and changes nothing. An operator whose answer got lost presses the button again: the same
words within ``AGAIN_MS`` are the announcement that is there already, or every user would
see it twice. The governance log records ``announcement.publish``, ``.update`` and
``.delete`` with the id; titles and bodies go to no log. Error messages never repeat what
the caller sent.
"""

from __future__ import annotations

import json
import re
import secrets
from collections.abc import Awaitable, Callable, Sequence
from dataclasses import dataclass, replace
from typing import TYPE_CHECKING, Any, TypeVar

from synapse.module_api.errors import Codes, SynapseError
from twisted.internet.defer import DeferredLock

from usir_synapse.common.router import Access, Call, Group
from usir_synapse.governance.admin import OWNER, actor, check_version, invalid
from usir_synapse.governance.texts import can_store
from usir_synapse.governance.turns import turn

if TYPE_CHECKING:
    from usir_synapse.common.migrations import DatabaseRunner
    from usir_synapse.common.router import Router
    from usir_synapse.governance.actions import ActionLog

MAX_COUNT = 10
MAX_BYTES = 65_536
AGAIN_MS = 10 * 60 * 1000
TITLE_MAX = 200
BODY_MAX = 10_000
#: A request body may write every character as JSON's \u escapes: 12 bytes for a
#: character outside the BMP, so a full title and body take about 123 000 bytes.
REQUEST_MAX_BYTES = 131_072
#: 16 random bytes, unpadded base64url.
ID_RE = re.compile(r"[A-Za-z0-9_-]{22}")
#: ``lang`` of contracts/events/defs.schema.json (BCP 47).
LANG_RE = re.compile(r"[A-Za-z]{2,3}(-[A-Za-z0-9]{2,8})*")
LANG_MAX = 35

T = TypeVar("T")


@dataclass(frozen=True)
class Announcement:
    id: str
    ts: int
    body: str
    title: str | None = None
    lang: str | None = None

    def as_json(self) -> dict[str, Any]:
        """The entry of server_info and of the admin API: a new dict each time."""
        entry: dict[str, Any] = {"id": self.id, "ts": self.ts}
        if self.title is not None:
            entry["title"] = self.title
        entry["body"] = self.body
        if self.lang is not None:
            entry["lang"] = self.lang
        return entry


def newest_first(items: Sequence[Announcement]) -> list[Announcement]:
    return sorted(items, key=lambda a: (-a.ts, a.id))


def size_of(items: Sequence[Announcement]) -> int:
    """The list as server_info carries it, as compact JSON in UTF-8, in bytes."""
    text = json.dumps(
        [a.as_json() for a in newest_first(items)], ensure_ascii=False, separators=(",", ":")
    )
    return len(text.encode("utf-8"))


def fits(items: Sequence[Announcement]) -> bool:
    return len(items) <= MAX_COUNT and size_of(items) <= MAX_BYTES


def new_id() -> str:
    return secrets.token_urlsafe(16)


class AnnouncementsFull(Exception):
    """The change would go past MAX_COUNT or MAX_BYTES."""


class Announcements:
    """The announcements: kept in ``usir_governance_announcements`` and in memory.

    Changes run one at a time (this process is the only writer), so that two
    announcements published together cannot both fit by the limits read before either.
    """

    def __init__(self, db: DatabaseRunner | None, make_id: Callable[[], str] = new_id) -> None:
        self._db = db
        self._make_id = make_id
        self._items: tuple[Announcement, ...] = ()
        #: Counts changes, so that a load which began before one does not undo it.
        self._changes = 0
        self._writing = DeferredLock()

    async def _one_at_a_time(self, change: Callable[[], Awaitable[T]]) -> T:
        async with turn(self._writing):
            return await change()

    def published(self) -> list[dict[str, Any]]:
        """The provider of ``server_info.announcements``: from memory, new objects."""
        return [a.as_json() for a in self._items]

    async def load(self) -> None:
        if self._db is None:
            return
        changes = self._changes
        items = await self.list()
        if changes == self._changes:  # otherwise the change loads again
            self._items = tuple(items)

    async def list(self) -> list[Announcement]:
        """All announcements, newest first."""
        if self._db is None:
            return []
        return await self._db.run_db_interaction("usir_governance_announcements_list", _list_txn)

    async def publish(
        self,
        body: str,
        title: str | None,
        lang: str | None,
        now_ms: int,
        *,
        along: DatabaseRunner | None = None,
    ) -> Announcement:
        """Raises AnnouncementsFull when the list would be too large. ``along``: what logs
        the change with it (``ActionLog.along``), as for ``update`` and ``delete``; it gets
        the announcement, and whether it is a new one."""
        if self._db is None:
            raise RuntimeError("no database")
        db = along or self._db
        made = Announcement(self._make_id(), now_ms, body, title, lang)

        async def change() -> Announcement:
            published, _new = await db.run_db_interaction(
                "usir_governance_announcements_publish", _publish_txn, made
            )
            await self._changed()
            return published

        return await self._one_at_a_time(change)

    async def update(
        self,
        announcement_id: str,
        body: str,
        title: str | None,
        lang: str | None,
        now_ms: int,
        *,
        along: DatabaseRunner | None = None,
    ) -> Announcement | None:
        """None for an id that is not there; AnnouncementsFull when too large."""
        if self._db is None:
            return None
        db = along or self._db
        changed = Announcement(announcement_id, now_ms, body, title, lang)

        async def change() -> bool:
            found = await db.run_db_interaction(
                "usir_governance_announcements_update", _update_txn, changed
            )
            if found:
                await self._changed()
            return found

        return changed if await self._one_at_a_time(change) else None

    async def delete(self, announcement_id: str, *, along: DatabaseRunner | None = None) -> bool:
        if self._db is None:
            return False
        db = along or self._db

        async def change() -> bool:
            deleted = await db.run_db_interaction(
                "usir_governance_announcements_delete", _delete_txn, announcement_id
            )
            if deleted:
                await self._changed()
            return deleted

        return await self._one_at_a_time(change)

    async def _changed(self) -> None:
        self._changes += 1
        await self.load()


def _rows_txn(txn: Any) -> list[Announcement]:
    txn.execute("SELECT id, ts, title, body, lang FROM usir_governance_announcements")
    rows = [
        Announcement(str(row[0]), int(row[1]), str(row[3]), row[2], row[4])
        for row in txn.fetchall()
    ]
    return newest_first(rows)


def _list_txn(txn: Any) -> list[Announcement]:
    return _rows_txn(txn)


def _publish_txn(txn: Any, made: Announcement) -> tuple[Announcement, bool]:
    rows = _rows_txn(txn)
    for row in rows:
        if replace(made, id=row.id, ts=row.ts) == row and abs(made.ts - row.ts) < AGAIN_MS:
            return row, False
    if not fits([*rows, made]):
        raise AnnouncementsFull
    txn.execute(
        "INSERT INTO usir_governance_announcements (id, ts, title, body, lang)"
        " VALUES (?, ?, ?, ?, ?)",
        (made.id, made.ts, made.title, made.body, made.lang),
    )
    return made, True


def _update_txn(txn: Any, changed: Announcement) -> bool:
    rows = _rows_txn(txn)
    if not any(row.id == changed.id for row in rows):
        return False
    if not fits([changed if row.id == changed.id else row for row in rows]):
        raise AnnouncementsFull
    txn.execute(
        "UPDATE usir_governance_announcements SET ts = ?, title = ?, body = ?, lang = ?"
        " WHERE id = ?",
        (changed.ts, changed.title, changed.body, changed.lang, changed.id),
    )
    return True


def _delete_txn(txn: Any, announcement_id: str) -> bool:
    txn.execute("DELETE FROM usir_governance_announcements WHERE id = ?", (announcement_id,))
    return bool(txn.rowcount)


def too_large() -> SynapseError:
    return SynapseError(
        413,
        f"at most {MAX_COUNT} announcements, together at most {MAX_BYTES} bytes",
        Codes.TOO_LARGE,
    )


def _text(body: dict[str, Any], name: str, longest: int) -> str | None:
    """An optional text field of 1 to ``longest`` characters (code points, as JSON
    Schema's maxLength counts them), not only white space, kept as it was sent."""
    value = body.get(name)
    if value is None:
        return None
    if not can_store(value, longest) or not value.strip():
        raise invalid(name)
    return value


def fields_of(call: Call) -> tuple[str, str | None, str | None]:
    """The body of a publish or an update: ``{"v": 1, "body": ..., "title"?, "lang"?}``."""
    body = call.json(max_bytes=REQUEST_MAX_BYTES)
    check_version(body)
    text = _text(body, "body", BODY_MAX)
    if text is None:
        raise SynapseError(400, "body is missing", Codes.MISSING_PARAM)
    title = _text(body, "title", TITLE_MAX)
    lang = _text(body, "lang", LANG_MAX)
    if lang is not None and LANG_RE.fullmatch(lang) is None:
        raise invalid("lang")
    return text, title, lang


class AnnouncementsAdmin:
    def __init__(
        self, announcements: Announcements, log: ActionLog, clock_ms: Callable[[], int]
    ) -> None:
        self._announcements = announcements
        self._log = log
        self._clock_ms = clock_ms

    def register(self, router: Router) -> None:
        for method, path, handler in (
            ("GET", "/announcements", self.list),
            ("POST", "/announcements", self.publish),
            ("PUT", "/announcements/{announcement_id}", self.update),
            ("DELETE", "/announcements/{announcement_id}", self.delete),
        ):
            router.add(Group.ADMIN, method, path, handler, access=Access.ADMIN, owner=OWNER)

    @staticmethod
    def _id(call: Call) -> str:
        announcement_id = call.params["announcement_id"]
        if ID_RE.fullmatch(announcement_id) is None:
            raise invalid("announcement_id")
        return announcement_id

    async def list(self, call: Call) -> tuple[int, dict[str, Any]]:
        items = await self._announcements.list()
        return 200, {"v": 1, "items": [item.as_json() for item in items]}

    async def publish(self, call: Call) -> tuple[int, dict[str, Any]]:
        who = actor(call)
        text, title, lang = fields_of(call)
        log = self._log.along(
            who, lambda done: [("announcement.publish", done[0].id, None)] if done[1] else []
        )
        try:
            made = await self._announcements.publish(text, title, lang, self._clock_ms(), along=log)
        except AnnouncementsFull:
            raise too_large() from None
        return 200, {"v": 1, "announcement": made.as_json()}

    async def update(self, call: Call) -> tuple[int, dict[str, Any]]:
        who = actor(call)
        announcement_id = self._id(call)
        text, title, lang = fields_of(call)
        entry = ("announcement.update", announcement_id, None)
        log = self._log.along(who, lambda found: [entry] if found else [])
        try:
            changed = await self._announcements.update(
                announcement_id, text, title, lang, self._clock_ms(), along=log
            )
        except AnnouncementsFull:
            raise too_large() from None
        if changed is None:
            raise SynapseError(404, "no such announcement", Codes.NOT_FOUND)
        return 200, {"v": 1, "announcement": changed.as_json()}

    async def delete(self, call: Call) -> tuple[int, dict[str, Any]]:
        who = actor(call)
        announcement_id = self._id(call)
        entry = ("announcement.delete", announcement_id, None)
        log = self._log.along(who, lambda deleted: [entry] if deleted else [])
        if not await self._announcements.delete(announcement_id, along=log):
            raise SynapseError(404, "no such announcement", Codes.NOT_FOUND)
        return 200, {"v": 1}
