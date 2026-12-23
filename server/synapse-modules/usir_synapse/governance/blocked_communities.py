# SPDX-License-Identifier: AGPL-3.0-only
"""Blocking communities created on other servers (admin-governance.yaml, R10-07).

The list is kept in ``usir_governance_blocked_communities`` and in memory, loaded at
start, re-read every minute and right after each change. A room belongs to a blocked
community when

- it is the community's space, or a room the space lists as a child (``m.space.child``
  with ``via``): both known from memory, the space's children are read with the list;
- or it names the space: its channel marker (``org.usir.channel``, which invites from
  other servers carry in their stripped state) or its ``m.space.parent`` with ``via``,
  or WP2's room classes for this server's copies of other servers' communities
  (``ctx.rooms.classify(remote=True)``). These need the room's state.

This server's users

- cannot join such rooms (``user_may_join_room``); when the room could not be checked
  before the join, because this server had none of its state, they leave right after;
- cannot invite into them, and invites into them from other servers are refused
  (``user_may_invite``, ``federated_user_may_invite``), all with
  ``USIR_GOVERNANCE_COMMUNITY_BLOCKED``;
- leave the ones they are in: the sweep (``sweep``) after a block and once a day.

The leave events say that a block is the reason (``causes``).

Directory search through this server leaves the community out: the forwarder asks
``ctx.policy.community_blocked``. A community created on this server cannot be blocked
(``USIR_GOVERNANCE_IS_LOCAL``): it is closed instead. Copies of the community on other
servers are not affected, and members who left are not brought back when the block is
lifted.

What this cannot stop: the community's server decides what its rooms say about
themselves, so a room that neither the space lists nor names the space is not
recognised (it is not part of the community in the app either); a knock can still be
sent, since Synapse has no callback for it, only the join after it is refused. To keep
everything of that server out, block the server. Logs carry no rooms or accounts.
"""

from __future__ import annotations

import base64
import binascii
import logging
from collections.abc import Callable, Container, Iterable, Mapping
from dataclasses import dataclass
from typing import TYPE_CHECKING, Any, Protocol

from synapse.module_api.errors import Codes, SynapseError

from usir_synapse.common.error_codes import (
    USIR_GOVERNANCE_COMMUNITY_BLOCKED,
    USIR_GOVERNANCE_IS_LOCAL,
)
from usir_synapse.common.errors import UsirError, callback_rejection
from usir_synapse.common.rooms import RoomClass, RoomKind
from usir_synapse.common.router import Access, Call, Group
from usir_synapse.governance.admin import OWNER, actor, invalid, note_of
from usir_synapse.governance.causes import leave
from usir_synapse.governance.communities import SPACE_TYPE, valid_room_id
from usir_synapse.governance.guard import CREATE, MEMBER, NOT_SPAM, server_of
from usir_synapse.governance.texts import to_store
from usir_synapse.governance.turns import FirstRead

if TYPE_CHECKING:
    from synapse.module_api import ModuleApi

    from usir_synapse.common.migrations import DatabaseRunner
    from usir_synapse.common.router import Router
    from usir_synapse.common.tasks import Tasks
    from usir_synapse.governance.actions import ActionLog

logger = logging.getLogger(__name__)

SPACE_CHILD = "m.space.child"
SPACE_PARENT = "m.space.parent"
#: WP2's channel marker, contracts/events/community/org.usir.channel.schema.json.
CHANNEL_MARKER = "org.usir.channel"
NAME = "m.room.name"
#: ``BlockedCommunity.name`` in admin-governance.yaml.
NAME_MAX = 64
PAGE_SIZE = 50
CURSOR_MAX = 400
REFUSED = callback_rejection(USIR_GOVERNANCE_COMMUNITY_BLOCKED)
JOINS_TASK = "governance_community_join_checks"


class StateReader(Protocol):
    async def get_room_state(
        self, room_id: str, event_filter: Iterable[tuple[str, str | None]] | None = None
    ) -> Mapping[tuple[str, str], Any]: ...


class RoomClassifier(Protocol):
    async def classify(self, room_id: str, *, remote: bool = False) -> RoomClass: ...


def linked(content: Any) -> bool:
    """Whether an ``m.space.child`` or ``m.space.parent`` is in place: servers in ``via``."""
    if not isinstance(content, Mapping):
        return False
    via = content.get("via")
    return isinstance(via, list | tuple) and len(via) > 0


def names_space(state: Iterable[tuple[Any, Any, Any]], spaces: Container[str]) -> bool:
    """Whether (type, state key, content) state of a room names one of ``spaces`` as its
    own: its channel marker, or an ``m.space.parent`` with ``via``. The types are
    checked first, so that odd values from other servers cannot raise."""
    for event_type, state_key, content in state:
        if event_type == CHANNEL_MARKER and state_key == "" and isinstance(content, Mapping):
            space_id = content.get("space_id")
            if isinstance(space_id, str) and space_id in spaces:
                return True
        elif (
            event_type == SPACE_PARENT
            and isinstance(state_key, str)
            and state_key in spaces
            and linked(content)
        ):
            return True
    return False


@dataclass(frozen=True)
class BlockedCommunity:
    """One entry, as ``BlockedCommunity`` in admin-governance.yaml."""

    space_id: str
    #: The server the community was created on, when this server had its create event.
    server_name: str | None
    #: The community's name when it was blocked, if this server had it.
    name: str | None
    note: str | None
    blocked_ts: int

    def body(self) -> dict[str, Any]:
        body: dict[str, Any] = {"space_id": self.space_id, "blocked_ts": self.blocked_ts}
        for key in ("server_name", "name", "note"):
            value = getattr(self, key)
            if value is not None:
                body[key] = value
        return body


class BlockedCommunities:
    """The list, and which rooms belong to the communities on it.

    Changes go to the database first and then to memory, so they take effect at once.
    """

    def __init__(
        self, db: DatabaseRunner | None, state: StateReader, rooms: RoomClassifier
    ) -> None:
        self._db = db
        self._state = state
        self._rooms = rooms
        self._spaces: frozenset[str] = frozenset()
        #: Rooms the blocked spaces list as children, to the space.
        self._children: dict[str, str] = {}
        #: Counts changes, so that a load which began before one does not undo it.
        self._changes = 0
        self._first = FirstRead(self.load)

    async def ready(self) -> None:
        """Returns once the list has been read, see ``FirstRead``."""
        await self._first.wait()

    @property
    def is_read(self) -> bool:
        return self._first.done

    def has_entries(self) -> bool:
        return bool(self._spaces)

    def is_blocked(self, space_id: str) -> bool:
        return space_id in self._spaces

    def blocks(self, room_id: str) -> bool:
        """From memory: a blocked space, or a room one of them lists."""
        return room_id in self._spaces or room_id in self._children

    async def blocks_now(self, room_id: str) -> bool:
        """Also from what the room says of itself and from WP2's room classes; for
        joins, invites and the sweep, which can wait for the room's state."""
        await self.ready()
        if not self._spaces:
            return False
        if self.blocks(room_id):
            return True
        try:
            kind = await self._rooms.classify(room_id, remote=True)
            if kind.space_id is not None and kind.space_id in self._spaces:
                return True
            state = await self._state.get_room_state(
                room_id, [(CHANNEL_MARKER, ""), (SPACE_PARENT, None)]
            )
        except Exception as e:  # Synapse answers 500 when a callback raises
            logger.warning(
                "could not read a room for the blocked communities (%s)", type(e).__name__
            )
            return False
        return self.names_blocked_space(
            (key[0], key[1], getattr(event, "content", None)) for key, event in state.items()
        )

    def names_blocked_space(self, state: Iterable[tuple[Any, Any, Any]]) -> bool:
        """Whether (type, state key, content) state names a blocked space as its own."""
        return names_space(state, self._spaces)

    def invite_names_blocked_space(self, event: Any) -> bool:
        """The stripped state another server sent with its invite. Synapse has not
        checked it yet; a server can only make its own invites fail with it.

        Synapse's events keep ``unsigned`` in a type of their own (written in Rust),
        which has ``get`` but is no Mapping."""
        get = getattr(getattr(event, "unsigned", None), "get", None)
        stripped = get("invite_room_state") if callable(get) else None
        if not isinstance(stripped, list | tuple):
            return False
        return self.names_blocked_space(
            (entry.get("type"), entry.get("state_key"), entry.get("content"))
            for entry in stripped
            if isinstance(entry, Mapping)
        )

    async def load(self) -> None:
        if self._db is None:
            self._first.done = True
            return
        changes = self._changes
        spaces = frozenset(
            await self._db.run_db_interaction("usir_governance_blocked_community_ids", _ids_txn)
        )
        if changes != self._changes:
            return  # a change came in meanwhile and loads again
        self._spaces = spaces
        children: dict[str, str] = {}
        for space_id in sorted(spaces):
            for room_id in await self._children_of(space_id):
                children.setdefault(room_id, space_id)
        if changes == self._changes:
            self._children = children
            self._first.done = True

    async def _children_of(self, space_id: str) -> list[str]:
        try:
            state = await self._state.get_room_state(space_id, [(SPACE_CHILD, None)])
        except Exception as e:  # one unreadable space must not stop the rest
            logger.warning("could not read the rooms of a blocked community (%s)", type(e).__name__)
            return []
        return [
            key[1]
            for key, event in state.items()
            if key[0] == SPACE_CHILD
            and valid_room_id(key[1])
            and linked(getattr(event, "content", None))
        ]

    async def page(self, after: tuple[int, str] | None, limit: int) -> list[BlockedCommunity]:
        """Newest first, after the cursor's position."""
        if self._db is None:
            return []
        return await self._db.run_db_interaction(
            "usir_governance_blocked_community_page", _page_txn, after, limit
        )

    async def put(
        self,
        space_id: str,
        server_name: str | None,
        name: str | None,
        note: str | None,
        now_ms: int,
    ) -> tuple[BlockedCommunity, bool]:
        """Adds the entry, or changes only its note; True when it is new."""
        if self._db is None:
            raise RuntimeError("no database")
        result = await self._db.run_db_interaction(
            "usir_governance_blocked_community_put",
            _put_txn,
            BlockedCommunity(space_id, server_name, name, note, now_ms),
        )
        self._changes += 1
        await self.load()
        return result

    async def delete(self, space_id: str) -> bool:
        if self._db is None:
            return False
        deleted = await self._db.run_db_interaction(
            "usir_governance_blocked_community_delete", _delete_txn, space_id
        )
        self._changes += 1
        await self.load()
        return deleted


_SELECT = (
    "SELECT space_id, server_name, name, note, blocked_ts FROM usir_governance_blocked_communities"
)


def _row(values: tuple[Any, ...]) -> BlockedCommunity:
    space_id, server_name, name, note, blocked_ts = values
    return BlockedCommunity(str(space_id), server_name, name, note, int(blocked_ts))


def _ids_txn(txn: Any) -> list[str]:
    txn.execute("SELECT space_id FROM usir_governance_blocked_communities")
    return [str(space_id) for (space_id,) in txn.fetchall()]


def _page_txn(txn: Any, after: tuple[int, str] | None, limit: int) -> list[BlockedCommunity]:
    if after is None:
        txn.execute(_SELECT + " ORDER BY blocked_ts DESC, space_id DESC LIMIT ?", (limit,))
    else:
        blocked_ts, space_id = after
        txn.execute(
            _SELECT + " WHERE blocked_ts < ? OR (blocked_ts = ? AND space_id < ?)"
            " ORDER BY blocked_ts DESC, space_id DESC LIMIT ?",
            (blocked_ts, blocked_ts, space_id, limit),
        )
    return [_row(values) for values in txn.fetchall()]


def _put_txn(txn: Any, row: BlockedCommunity) -> tuple[BlockedCommunity, bool]:
    # ON CONFLICT: as in ``servers``.
    txn.execute(
        "INSERT INTO usir_governance_blocked_communities"
        " (space_id, server_name, name, note, blocked_ts) VALUES (?, ?, ?, ?, ?)"
        " ON CONFLICT DO NOTHING",
        (row.space_id, row.server_name, row.name, row.note, row.blocked_ts),
    )
    if txn.rowcount == 1:
        return row, True
    txn.execute(
        "UPDATE usir_governance_blocked_communities SET note = ? WHERE space_id = ?",
        (row.note, row.space_id),
    )
    txn.execute(_SELECT + " WHERE space_id = ?", (row.space_id,))
    return _row(txn.fetchone()), False


def _delete_txn(txn: Any, space_id: str) -> bool:
    txn.execute("DELETE FROM usir_governance_blocked_communities WHERE space_id = ?", (space_id,))
    return bool(txn.rowcount)


def encode_cursor(row: BlockedCommunity) -> str:
    raw = f"{row.blocked_ts}|{row.space_id}".encode()
    return base64.urlsafe_b64encode(raw).decode("ascii").rstrip("=")


def decode_cursor(cursor: str) -> tuple[int, str]:
    if len(cursor) > CURSOR_MAX:
        raise invalid("cursor")
    try:
        raw = base64.urlsafe_b64decode(cursor + "=" * (-len(cursor) % 4)).decode("utf-8")
    except (binascii.Error, ValueError):
        raise invalid("cursor") from None
    blocked_ts, _, space_id = raw.partition("|")
    if not blocked_ts.isdigit() or not blocked_ts.isascii() or not valid_room_id(space_id):
        raise invalid("cursor")
    return int(blocked_ts), space_id


# ---- Synapse's callbacks --------------------------------------------------------------


class CommunityGuard:
    def __init__(self, api: ModuleApi, blocked: BlockedCommunities, tasks: Tasks) -> None:
        self._api = api
        self._blocked = blocked
        self._tasks = tasks
        self._joins: set[tuple[str, str]] = set()

    def register(self) -> None:
        self._api.register_spam_checker_callbacks(
            user_may_invite=self.user_may_invite,
            federated_user_may_invite=self.federated_user_may_invite,
            user_may_join_room=self.user_may_join_room,
        )
        self._api.register_third_party_rules_callbacks(on_new_event=self.on_new_event)

    async def user_may_invite(self, inviter: str, invitee: str, room_id: str) -> Any:
        return REFUSED if await self._blocked.blocks_now(room_id) else NOT_SPAM

    async def federated_user_may_invite(self, event: Any) -> Any:
        await self._blocked.ready()
        if not self._blocked.has_entries():
            return NOT_SPAM
        if self._blocked.invite_names_blocked_space(event):
            return REFUSED
        return REFUSED if await self._blocked.blocks_now(str(event.room_id)) else NOT_SPAM

    async def user_may_join_room(self, user_id: str, room_id: str, is_invited: bool) -> Any:
        return REFUSED if await self._blocked.blocks_now(room_id) else NOT_SPAM

    async def on_new_event(self, event: Any, *args: Any) -> None:
        """A local account joined a room it may not have been checked for beforehand."""
        if self._blocked.is_read and not self._blocked.has_entries():
            return
        if event.type != MEMBER or event.content.get("membership") != "join":
            return
        user_id = event.state_key
        if not isinstance(user_id, str) or not self._api.is_mine(user_id):
            return
        self._joins.add((user_id, str(event.room_id)))
        # One task for all joins: task names end up in Synapse's metrics labels.
        self._tasks.later(JOINS_TASK, 0, self._recheck_joins)

    async def _recheck_joins(self) -> None:
        while self._joins:
            user_id, room_id = self._joins.pop()
            try:
                if not await self._blocked.blocks_now(room_id):
                    continue
                await leave(self._api, user_id, room_id, USIR_GOVERNANCE_COMMUNITY_BLOCKED)
                logger.info("left a room of a blocked community")
            except Exception:
                logger.exception("could not check a join against the blocked communities")


# ---- The admin API ---------------------------------------------------------------------


def name_of(event: Any) -> str | None:
    content = getattr(event, "content", None)
    name = content.get("name") if isinstance(content, Mapping) else None
    if not isinstance(name, str) or not name.strip():
        return None
    return to_store(name[:NAME_MAX])


class BlockedCommunitiesAdmin:
    """``GET /blocked_communities``, ``PUT`` and ``DELETE /blocked_communities/{space_id}``."""

    def __init__(
        self,
        api: ModuleApi,
        rooms: RoomClassifier,
        blocked: BlockedCommunities,
        log: ActionLog,
        clock_ms: Callable[[], int],
        on_blocked: Callable[[str], None] | None = None,
    ) -> None:
        self._api = api
        self._rooms = rooms
        self._blocked = blocked
        self._log = log
        self._clock_ms = clock_ms
        self._on_blocked = on_blocked

    def register(self, router: Router) -> None:
        for method, path, handler in (
            ("GET", "/blocked_communities", self.list),
            ("PUT", "/blocked_communities/{space_id}", self.put),
            ("DELETE", "/blocked_communities/{space_id}", self.delete),
        ):
            router.add(Group.ADMIN, method, path, handler, access=Access.ADMIN, owner=OWNER)

    def _space_id(self, call: Call) -> str:
        space_id = call.params["space_id"]
        if not valid_room_id(space_id):
            raise invalid("space_id")
        return space_id

    async def list(self, call: Call) -> tuple[int, dict[str, Any]]:
        cursor = call.query("cursor")
        after = None if cursor is None else decode_cursor(cursor)
        rows = await self._blocked.page(after, PAGE_SIZE + 1)
        answer: dict[str, Any] = {"v": 1, "items": [row.body() for row in rows[:PAGE_SIZE]]}
        if len(rows) > PAGE_SIZE:
            answer["next_cursor"] = encode_cursor(rows[PAGE_SIZE - 1])
        return 200, answer

    async def put(self, call: Call) -> tuple[int, dict[str, Any]]:
        who = actor(call)
        space_id = self._space_id(call)
        note = note_of(call)
        server_name, name = await self._describe(space_id)
        community, added = await self._blocked.put(
            space_id, server_name, name, note, self._clock_ms()
        )
        await self._log.record(
            who, "community.block" if added else "community.note", space_id, note
        )
        if added and self._on_blocked is not None:
            self._on_blocked(space_id)
        return 200, {"v": 1, "community": community.body()}

    async def _describe(self, space_id: str) -> tuple[str | None, str | None]:
        """The server the space was created on and its name, when this server has them.
        A space this server does not have can be blocked ahead of time."""
        kind = await self._rooms.classify(space_id)
        if kind.kind is RoomKind.SPACE or kind.is_channel:
            raise UsirError(USIR_GOVERNANCE_IS_LOCAL)
        state = await self._api.get_room_state(space_id, [(CREATE, ""), (NAME, "")])
        create = state.get((CREATE, ""))
        if create is None:
            return None, None
        creator = str(create.sender)
        if self._api.is_mine(creator):
            raise UsirError(USIR_GOVERNANCE_IS_LOCAL)
        # Synapse's event content is an immutable mapping, not a dict.
        content = create.content if isinstance(create.content, Mapping) else {}
        if content.get("type") != SPACE_TYPE:
            raise SynapseError(400, "space_id is not a space", Codes.INVALID_PARAM)
        return server_of(creator) or None, name_of(state.get((NAME, "")))

    async def delete(self, call: Call) -> tuple[int, dict[str, Any]]:
        who = actor(call)
        space_id = self._space_id(call)
        if not await self._blocked.delete(space_id):
            raise SynapseError(404, "not blocked", Codes.NOT_FOUND)
        await self._log.record(who, "community.unblock", space_id, None)
        return 200, {"v": 1}
