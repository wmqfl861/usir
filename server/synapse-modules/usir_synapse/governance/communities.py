# SPDX-License-Identifier: AGPL-3.0-only
"""Closing a community created on this server (admin-governance.yaml, ``closeCommunity``).

The end of a community cannot be undone and takes it from everybody in it. So that an
operator's slip, or somebody who got hold of their session, cannot do that on the spot,
it comes in two steps:

- ``POST /communities/{space_id}/closure`` freezes the community at once
  (``hooks.freeze_community``): nobody can write, join or change anything in it any more,
  and the directory delists it. It stays like that for ``governance.closure_days``;
  ``GET /closing_communities`` lists those that do, and ``DELETE`` of the closure takes it
  back (``hooks.unfreeze_community``), with every member, message and setting in place.
- When the days are over it is dissolved like by its owner (``hooks.close_community``):
  WP2's reconciler removes the members and stops rebuilding it, the channels are deleted
  minutes later, the space some days later.

What is to become of a community is written to ``usir_governance_closures`` first and then
done. ``run`` sees to it every minute: it keeps those communities frozen, ends the ones
whose time has come, and makes up for what an error or a restart cut short. A row goes
only once the community's space shows that it is done.

A server that went back to a backup may have closures in there that were taken back since.
So their days count anew from the restore (``after-restore.sql`` of the deployment), and
``run`` first has WP2 ask the other servers in the community what happened meanwhile
(``hooks.recover_community``): if the space says then that the closing was taken back, it
was. If nobody else is in there, or nobody answers, it is up to the operators to do so again.

Everybody in the community sees that it is being closed and until when, from the state of
its space. Why is for its owner, who asks with ``GET
/_usir/client/v1/communities/{space_id}/closure`` (client-governance.yaml): the operator can
name the rule that was broken and write them a few words (``Told``). The note is for the
operators alone.

Which rooms are this server's communities comes from ``ctx.rooms`` (WP2's classifier
answers for the spaces its reconciler keeps). A space this server knows that was created
by an account of another server answers ``USIR_GOVERNANCE_NOT_LOCAL``: it can only be
blocked here. Anything else, a channel, a private chat or a room this server does not
know, is ``USIR_COMMUNITY_NOT_FOUND``. Closing a community and taking it back go to the
governance log. Our log carries no community here.
"""

from __future__ import annotations

import base64
import binascii
import logging
import re
from collections.abc import Callable, Mapping
from dataclasses import dataclass, replace
from typing import TYPE_CHECKING, Any

from synapse.module_api.errors import Codes, SynapseError
from twisted.internet.defer import DeferredLock

from usir_synapse.common.constants import NAMESPACE
from usir_synapse.common.error_codes import (
    USIR_COMMUNITY_DISSOLVED,
    USIR_COMMUNITY_NOT_FOUND,
    USIR_GOVERNANCE_NOT_LOCAL,
)
from usir_synapse.common.errors import UsirError
from usir_synapse.common.rooms import RoomKind
from usir_synapse.common.router import Access, Call, Group
from usir_synapse.governance.admin import OWNER, actor, invalid
from usir_synapse.governance.guard import CREATE, server_of
from usir_synapse.governance.texts import to_store
from usir_synapse.governance.told import NOTHING, Told, note_and_told
from usir_synapse.governance.turns import turn

if TYPE_CHECKING:
    from synapse.module_api import ModuleApi

    from usir_synapse.common.hooks import Hooks
    from usir_synapse.common.migrations import DatabaseRunner
    from usir_synapse.common.rooms import RoomKinds
    from usir_synapse.common.router import Router
    from usir_synapse.common.tunables import Tunables
    from usir_synapse.governance.actions import ActionLog, Entry

logger = logging.getLogger(__name__)

#: ``RoomId`` of contracts/http/common.yaml.
ROOM_ID_RE = re.compile(r"![A-Za-z0-9._~+/=:-]+")
SPACE_TYPE = "m.space"
NAME = "m.room.name"
#: ``name`` of a community in admin-governance.yaml.
NAME_MAX = 64
#: What WP2 keeps in a space, contracts/events/community/: its settings, and two markers.
SETTINGS = f"{NAMESPACE}.community"
FROZEN = f"{NAMESPACE}.community.frozen"
DISSOLVED = f"{NAMESPACE}.community.dissolved"

CLOSURE_DAYS = "governance.closure_days"
CLOSURE_MIN_DAYS = 3
DAY_MS = 86_400_000
TASK = "governance_closures"
TASK_INTERVAL_MS = 60_000
PAGE_SIZE = 50
CURSOR_MAX = 400

CLOSING = "closing"
REOPENING = "reopening"
DISSOLVING = "dissolving"


def define_tunables(tunables: Tunables) -> None:
    tunables.define(
        CLOSURE_DAYS,
        7,
        doc=(
            "运营者关闭社群以后，过多少天才真的解散，单位为天。这几天里谁也不能在里面做什么，"
            "但是可以撤销关闭；在关闭时定下，之后修改只影响新关闭的"
        ),
        minimum=CLOSURE_MIN_DAYS,
        maximum=90,
    )


def valid_room_id(room_id: str) -> bool:
    return len(room_id) <= 255 and ROOM_ID_RE.fullmatch(room_id) is not None


def name_of(event: Any) -> str | None:
    """The name in an ``m.room.name`` event, as the database can keep it."""
    content = getattr(event, "content", None)
    name = content.get("name") if isinstance(content, Mapping) else None
    if not isinstance(name, str) or not name.strip():
        return None
    return to_store(name[:NAME_MAX])


def is_frozen(marker: Any) -> bool:
    """Whether a space is frozen, by its event ``FROZEN``. It has none if it never was."""
    return getattr(marker, "content", {}).get("frozen") is True


def encode_cursor(ts: int, space_id: str) -> str:
    """The place of a community in a list that is ordered by a time."""
    raw = f"{ts}|{space_id}".encode()
    return base64.urlsafe_b64encode(raw).decode("ascii").rstrip("=")


def decode_cursor(cursor: str) -> tuple[int, str]:
    if len(cursor) > CURSOR_MAX:
        raise invalid("cursor")
    try:
        raw = base64.urlsafe_b64decode(cursor + "=" * (-len(cursor) % 4)).decode("utf-8")
    except (binascii.Error, ValueError):
        raise invalid("cursor") from None
    ts, _, space_id = raw.partition("|")
    if not ts.isdigit() or not ts.isascii() or not valid_room_id(space_id):
        raise invalid("cursor")
    return int(ts), space_id


@dataclass(frozen=True)
class Closure:
    """A row of ``usir_governance_closures``; the body is ``ClosingCommunity`` in
    admin-governance.yaml."""

    space_id: str
    state: str
    name: str | None
    note: str | None
    closed_ts: int
    dissolves_ts: int
    told: Told = NOTHING

    def body(self) -> dict[str, Any]:
        body: dict[str, Any] = {
            "space_id": self.space_id,
            "closed_ts": self.closed_ts,
            "dissolves_ts": self.dissolves_ts,
        }
        for key in ("name", "note"):
            value = getattr(self, key)
            if value is not None:
                body[key] = value
        if self.told != NOTHING:
            body["told"] = self.told.body()
        return body

    def for_owner(self) -> dict[str, Any]:
        """``CommunityClosure`` of client-governance.yaml: what the owner may know."""
        times = {"closed_ts": self.closed_ts, "dissolves_ts": self.dissolves_ts}
        return times | self.told.body()


class Closures:
    def __init__(self, db: DatabaseRunner) -> None:
        self._db = db

    async def close(
        self, closure: Closure, *, along: DatabaseRunner | None = None
    ) -> tuple[Closure, Closure | None]:
        """What is on the list now, and what was: a community that is being closed already
        keeps its times, and only what is written about it changes. ``along``: what logs the
        change with it (``ActionLog.along``), as for ``write`` and ``reopen``."""
        return await (along or self._db).run_db_interaction(
            "usir_governance_close", _close_txn, closure
        )

    async def write(
        self, space_id: str, note: str | None, told: Told, *, along: DatabaseRunner | None = None
    ) -> tuple[Closure, Closure] | None:
        """How it is after and before only what is written about it has changed. None when it
        is not being closed: this never closes anything."""
        return await (along or self._db).run_db_interaction(
            "usir_governance_closure_write", _write_txn, space_id, note, told
        )

    async def get(self, space_id: str) -> Closure | None:
        return await self._db.run_db_interaction("usir_governance_closure_get", _get, space_id)

    async def reopen(
        self, space_id: str, now: int, *, along: DatabaseRunner | None = None
    ) -> Closure | None:
        """None when it is not being closed, or its time has come."""
        return await (along or self._db).run_db_interaction(
            "usir_governance_reopen", _reopen_txn, space_id, now
        )

    async def due(self, space_id: str, now: int) -> Closure | None:
        """The row, which says from now on that the community is being dissolved if its time
        has come: nobody takes that back any more."""
        return await self._db.run_db_interaction(
            "usir_governance_closure_due", _due_txn, space_id, now
        )

    async def done(self, closure: Closure) -> None:
        """Forget it, unless it has become another one meanwhile."""
        await self._db.run_db_interaction("usir_governance_closure_done", _done_txn, closure)

    async def space_ids(self) -> list[str]:
        return await self._db.run_db_interaction("usir_governance_closure_ids", _ids_txn)

    async def page(self, after: tuple[int, str] | None, limit: int) -> list[Closure]:
        """Those that can be taken back, the next to be dissolved first."""
        return await self._db.run_db_interaction(
            "usir_governance_closure_page", _page_txn, after, limit
        )


_SELECT = (
    "SELECT space_id, state, name, note, closed_ts, dissolves_ts, told_reason, told_message"
    " FROM usir_governance_closures"
)


def _row(values: Any) -> Closure:
    space_id, state, name, note, closed_ts, dissolves_ts, *told = values
    return Closure(space_id, state, name, note, int(closed_ts), int(dissolves_ts), Told(*told))


def _get(txn: Any, space_id: str) -> Closure | None:
    txn.execute(_SELECT + " WHERE space_id = ?", (space_id,))
    values = txn.fetchone()
    return None if values is None else _row(values)


def _close_txn(txn: Any, new: Closure) -> tuple[Closure, Closure | None]:
    # ON CONFLICT: as in ``servers``.
    txn.execute(
        "INSERT INTO usir_governance_closures"
        " (space_id, state, name, note, closed_ts, dissolves_ts, told_reason, told_message)"
        " VALUES (?, ?, ?, ?, ?, ?, ?, ?)"
        " ON CONFLICT (space_id) DO UPDATE SET state = excluded.state, name = excluded.name,"
        " note = excluded.note, closed_ts = excluded.closed_ts,"
        " dissolves_ts = excluded.dissolves_ts, told_reason = excluded.told_reason,"
        " told_message = excluded.told_message"
        " WHERE usir_governance_closures.state = ?",
        (
            new.space_id,
            new.state,
            new.name,
            new.note,
            new.closed_ts,
            new.dissolves_ts,
            new.told.reason,
            new.told.message,
            REOPENING,
        ),
    )
    if txn.rowcount == 1:
        return new, None
    before = _get(txn, new.space_id)
    assert before is not None  # noqa: S101 - it was in the way of the new one
    return _write(txn, before, new.note, new.told), before


def _write_txn(
    txn: Any, space_id: str, note: str | None, told: Told
) -> tuple[Closure, Closure] | None:
    before = _get(txn, space_id)
    if before is None or before.state != CLOSING:
        return None
    return _write(txn, before, note, told), before


def _write(txn: Any, before: Closure, note: str | None, told: Told) -> Closure:
    txn.execute(
        "UPDATE usir_governance_closures SET note = ?, told_reason = ?, told_message = ?"
        " WHERE space_id = ?",
        (note, told.reason, told.message, before.space_id),
    )
    return replace(before, note=note, told=told)


def _what_changed(done: tuple[Closure, Closure | None] | None) -> list[Entry]:
    """What the log gets of ``Closures.close`` and ``write``."""
    if done is None:
        return []
    closure, before = done
    space_id, note, told = closure.space_id, closure.note, closure.told
    entries: list[Entry] = []
    if before is None:
        entries.append(("community.close", space_id, note))
        before = replace(closure, told=NOTHING)
    if note != before.note:
        entries.append(("community.note", space_id, note))
    if told != before.told:
        entries.append(("community.tell", space_id, told.for_the_log()))
    return entries


def _reopen_txn(txn: Any, space_id: str, now: int) -> Closure | None:
    txn.execute(
        "UPDATE usir_governance_closures SET state = ?"
        " WHERE space_id = ? AND state <> ? AND dissolves_ts > ?",
        (REOPENING, space_id, DISSOLVING, now),
    )
    return _get(txn, space_id) if txn.rowcount == 1 else None


def _due_txn(txn: Any, space_id: str, now: int) -> Closure | None:
    txn.execute(
        "UPDATE usir_governance_closures SET state = ?"
        " WHERE space_id = ? AND state = ? AND dissolves_ts <= ?",
        (DISSOLVING, space_id, CLOSING, now),
    )
    return _get(txn, space_id)


def _done_txn(txn: Any, closure: Closure) -> None:
    txn.execute(
        "DELETE FROM usir_governance_closures WHERE space_id = ? AND state = ? AND closed_ts = ?",
        (closure.space_id, closure.state, closure.closed_ts),
    )


def _ids_txn(txn: Any) -> list[str]:
    txn.execute("SELECT space_id FROM usir_governance_closures ORDER BY dissolves_ts, space_id")
    return [space_id for (space_id,) in txn.fetchall()]


def _page_txn(txn: Any, after: tuple[int, str] | None, limit: int) -> list[Closure]:
    sql, values = _SELECT + " WHERE state = ?", [CLOSING]
    if after is not None:
        dissolves_ts, space_id = after
        sql += " AND (dissolves_ts > ? OR (dissolves_ts = ? AND space_id > ?))"
        values += [dissolves_ts, dissolves_ts, space_id]
    txn.execute(sql + " ORDER BY dissolves_ts, space_id LIMIT ?", (*values, limit))
    return [_row(row) for row in txn.fetchall()]


class CommunitiesAdmin:
    def __init__(
        self,
        api: ModuleApi,
        rooms: RoomKinds,
        hooks: Hooks,
        tunables: Tunables,
        log: ActionLog,
        clock_ms: Callable[[], int],
    ) -> None:
        self._api = api
        self._rooms = rooms
        self._hooks = hooks
        self._tunables = tunables
        self._log = log
        self._clock_ms = clock_ms
        self.closures = Closures(api)
        #: A community is not frozen again by a round that read of its closure before an
        #: operator took it back.
        self._lock = DeferredLock()

    def register(self, router: Router) -> None:
        closure = "/communities/{space_id}/closure"
        for method, path, handler in (
            ("POST", closure, self.close),
            ("PUT", closure, self.write),
            ("DELETE", closure, self.reopen),
            ("GET", "/closing_communities", self.list),
        ):
            router.add(Group.ADMIN, method, path, handler, access=Access.ADMIN, owner=OWNER)
        router.add(Group.CLIENT, "GET", closure, self.for_owner, access=Access.USER, owner=OWNER)

    @staticmethod
    def _space_id(call: Call) -> str:
        space_id = call.params["space_id"]
        if not valid_room_id(space_id):
            raise invalid("space_id")
        return space_id

    async def close(self, call: Call) -> tuple[int, dict[str, Any]]:
        who = actor(call)
        space_id = self._space_id(call)
        note, told = note_and_told(call)
        kind = await self._rooms.classify(space_id)
        if kind.kind is not RoomKind.SPACE:
            if await self._space_of_another_server(space_id):
                raise UsirError(USIR_GOVERNANCE_NOT_LOCAL)
            raise UsirError(USIR_COMMUNITY_NOT_FOUND)
        state = await self._api.get_room_state(space_id, [(NAME, ""), (DISSOLVED, "")])
        if (DISSOLVED, "") in state:
            raise UsirError(USIR_COMMUNITY_DISSOLVED, "the community is dissolved")
        async with turn(self._lock):
            now = self._clock_ms()
            days = int(self._tunables.get(CLOSURE_DAYS))
            name = name_of(state.get((NAME, "")))
            closure, _before = await self.closures.close(
                Closure(space_id, CLOSING, name, note, now, now + days * DAY_MS, told),
                along=self._log.along(who, _what_changed),
            )
            if not await self._see_to(closure):
                raise UsirError(USIR_COMMUNITY_DISSOLVED, "the community is dissolved")
        return 200, {"v": 1, "community": closure.body()}

    async def write(self, call: Call) -> tuple[int, dict[str, Any]]:
        """``updateCommunityClosure``."""
        who = actor(call)
        space_id = self._space_id(call)
        written = await self.closures.write(
            space_id, *note_and_told(call), along=self._log.along(who, _what_changed)
        )
        if written is None:
            raise SynapseError(404, "not being closed", Codes.NOT_FOUND)
        closure, _before = written
        return 200, {"v": 1, "community": closure.body()}

    async def for_owner(self, call: Call) -> tuple[int, dict[str, Any]]:
        """``getCommunityClosure`` of client-governance.yaml."""
        space_id = self._space_id(call)
        closure = await self.closures.get(space_id)
        if closure is not None and closure.state != REOPENING:
            state = await self._api.get_room_state(space_id, [(SETTINGS, "")])
            content = getattr(state.get((SETTINGS, "")), "content", {})
            if content.get("owner") == call.user_id:
                return 200, {"v": 1, "closure": closure.for_owner()}
        # One answer for all: it does not say whether the operators are closing it.
        raise SynapseError(404, "no community of yours that is being closed", Codes.NOT_FOUND)

    async def reopen(self, call: Call) -> tuple[int, dict[str, Any]]:
        who = actor(call)
        space_id = self._space_id(call)
        entry = ("community.reopen", space_id, None)
        log = self._log.along(who, lambda closure: [] if closure is None else [entry])
        async with turn(self._lock):
            closure = await self.closures.reopen(space_id, self._clock_ms(), along=log)
            if closure is None:
                raise SynapseError(404, "not being closed", Codes.NOT_FOUND)
            if not await self._see_to(closure):
                raise UsirError(USIR_COMMUNITY_DISSOLVED, "the community is dissolved")
        return 200, {"v": 1}

    async def list(self, call: Call) -> tuple[int, dict[str, Any]]:
        cursor = call.query("cursor")
        after = None if cursor is None else decode_cursor(cursor)
        rows = await self.closures.page(after, PAGE_SIZE + 1)
        answer: dict[str, Any] = {"v": 1, "items": [row.body() for row in rows[:PAGE_SIZE]]}
        if len(rows) > PAGE_SIZE:
            last = rows[PAGE_SIZE - 1]
            answer["next_cursor"] = encode_cursor(last.dissolves_ts, last.space_id)
        return 200, answer

    async def run(self) -> None:
        """Every ``TASK_INTERVAL_MS``."""
        for space_id in await self.closures.space_ids():
            try:
                # That can take a minute: the operators need not wait for it.
                await self._hooks.recover_community(space_id)
            except Exception as e:
                logger.warning("a community is not back from a restore yet: %s", type(e).__name__)
                continue
            async with turn(self._lock):
                closure = await self.closures.due(space_id, self._clock_ms())
                if closure is not None:
                    await self._see_to(closure, asked=False)

    async def _see_to(self, closure: Closure, *, asked: bool = True) -> bool:
        """Have the community be as its closure says, and forget the closure once there is
        nothing left to do about it. False if the community is dissolved, by its owner or
        because of this. What does not work now is up to the next round. ``asked``: an
        operator wants that now, whatever happened before."""
        space_id = closure.space_id
        try:
            if not asked and await self._taken_back(closure):
                logger.info("a closing was taken back since the backup that was restored")
                await self.closures.done(closure)
                return True
            if closure.state == CLOSING:
                await self._hooks.freeze_community(space_id, closure.dissolves_ts)
            elif closure.state == REOPENING:
                await self._hooks.unfreeze_community(space_id)
            else:
                await self._hooks.close_community(space_id)
            # The hooks do nothing about a community that WP2 does not know, which is every
            # one of them if its part did not start: only what the space says counts.
            keys = [(CREATE, ""), (DISSOLVED, ""), (FROZEN, "")]
            state = await self._api.get_room_state(space_id, keys)
        except Exception as e:
            logger.warning("%s a community did not work: %s", closure.state, type(e).__name__)
            return True
        over = (CREATE, "") not in state or (DISSOLVED, "") in state
        if over or (closure.state == REOPENING and not is_frozen(state.get((FROZEN, "")))):
            await self.closures.done(closure)
        return not over

    async def _taken_back(self, closure: Closure) -> bool:
        """Whether an operator took this closing back before. The closure went with that, so
        it is from a backup, and what the space says about it is from another server."""
        if closure.state != CLOSING:
            return False
        state = await self._api.get_room_state(closure.space_id, [(FROZEN, "")])
        marker = state.get((FROZEN, ""))
        if marker is None or is_frozen(marker):
            return False
        return bool(marker.origin_server_ts > closure.closed_ts)

    async def _space_of_another_server(self, room_id: str) -> bool:
        """A space this server has, created by an account of another server."""
        state = await self._api.get_room_state(room_id, [(CREATE, "")])
        create = state.get((CREATE, ""))
        if create is None:
            return False
        # Synapse's event content is an immutable mapping, not a dict.
        content = create.content if isinstance(create.content, Mapping) else {}
        creator = server_of(str(create.sender))
        return content.get("type") == SPACE_TYPE and creator != self._api.server_name
