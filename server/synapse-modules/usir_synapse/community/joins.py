# SPDX-License-Identifier: AGPL-3.0-only
"""How many people a community takes, and how many communities an account is in.

Two of the usage limits (docs/adr/0005-usage-limits.md), both answered with 403
``USIR_COMMUNITY_LIMIT_EXCEEDED``:

- ``community.max_members`` (``limit``: ``members``): the joined members of a community
  of this server, without the service account.
- ``community.max_joined`` (``joined_communities``): the communities, of this server and
  of others, that an account of this server is in at the same time. New accounts of the
  key identity get the low tier of it (``ctx.usage.scale``).

Layer 1 refuses what this server's users are about to do: join a community's space
(``check_join``), invite someone into a full community (``check_room``), create a
community, whose owner is in it too (``check_create``). About the rest Synapse asks no
module, so it is undone right after it happened (``member_event``):

- someone from another server joined a full community of this server: the service
  account removes them from the space;
- an account joined a community on another server through that server, as Synapse does
  while this one has nobody in the space, or not its full state yet. The account leaves
  it again;
- joins at the same moment that only together pass a limit: the later ones.

The leave event that undoes a join names the limit in ``org.usir.cause`` (``error``), so
that the app can say why. Lowering a limit removes nobody, it only stops new joins, and
the owner is always let into the community they create.

``usir_community_joined`` holds the communities of this server's accounts, kept from the
member events of the spaces. The rows can be off after a crash between an event and its
row, and when another server's community went away unnoticed. So a full reconciler pass
corrects the rows of its community (``sync``), and an account at its limit has its rows
checked against the rooms before it is refused.
"""

from __future__ import annotations

import logging
from collections import deque
from collections.abc import Awaitable, Callable, Iterable, Mapping
from dataclasses import dataclass
from typing import Any

from usir_synapse.common.error_codes import USIR_COMMUNITY_LIMIT_EXCEEDED
from usir_synapse.common.errors import UsirError
from usir_synapse.common.rooms import RoomKind
from usir_synapse.common.usage import Usage
from usir_synapse.community import events as ev
from usir_synapse.community.matrix import ActionFailed, Rooms
from usir_synapse.community.remote import classify_copy
from usir_synapse.community.store import Store

logger = logging.getLogger(__name__)

MEMBER = "m.room.member"
#: Undoing a join is tried this often, the first time again after ``RETRY_MS``, then
#: after twice as long each time.
UNDO_TRIES = 6
RETRY_MS = 2_000

State = Mapping[tuple[str, str], Any]
#: The event of a room in the client format, None when the room has no such event.
EventLookup = Callable[[str, str], Awaitable[Mapping[str, Any] | None]]
Later = Callable[[str, int, Callable[[], Awaitable[None]]], None]


@dataclass(frozen=True)
class Exceeded:
    """A limit that a join would exceed, or did."""

    #: ``members`` or ``joined_communities``.
    limit: str
    max: int

    def error(self) -> UsirError:
        return UsirError(
            USIR_COMMUNITY_LIMIT_EXCEEDED, f"limit of {self.limit}", limit=self.limit, max=self.max
        )

    def fields(self) -> dict[str, Any]:
        """``error`` in ``org.usir.cause`` of the event that undoes a join."""
        return {"errcode": USIR_COMMUNITY_LIMIT_EXCEEDED, "limit": self.limit, "max": self.max}


@dataclass(frozen=True)
class _Change:
    """A member event, once stored, that concerns the rows or a limit."""

    user_id: str
    room_id: str
    event_id: str
    #: The state event it replaced, if any.
    replaced: str | None
    joined: bool
    #: Of a community of this server.
    here: bool
    #: The community had more members than it may with this join.
    full: bool
    #: The owner of the community: no limit applies.
    owner: bool


def is_in(member: Any) -> bool:
    return member is not None and member.content.get("membership") == "join"


def _owner(state: State) -> str | None:
    settings = state.get((ev.SETTINGS, ""))
    try:
        return ev.parse_settings(settings.content).owner if settings is not None else None
    except ev.InvalidContent:
        return None


class JoinLimits:
    def __init__(
        self,
        rooms: Rooms,
        store: Store,
        usage: Usage,
        lookup: EventLookup,
        *,
        service_user_id: str,
        max_members: Callable[[], int],
        max_joined: Callable[[], int],
        later: Later,
        recheck: Callable[[str, str], None],
    ) -> None:
        """``recheck(space_id, user_id)``: have the reconciler look at a member again."""
        self._rooms = rooms
        self._store = store
        self._usage = usage
        self._lookup = lookup
        self._service = service_user_id
        self._max_members = max_members
        self._max_joined = max_joined
        self._later = later
        self._recheck = recheck
        self._changes: deque[_Change] = deque()
        self._working = False

    def is_remote_space(self, room_id: str, state: State) -> bool:
        """The space of a community on another server."""
        room = classify_copy(room_id, state, self._rooms.server_name)
        return room is not None and room.kind is RoomKind.SPACE

    # -- layer 1 --------------------------------------------------------------

    async def check_join(self, user_id: str, space_id: str, state: State, *, here: bool) -> None:
        """An account of this server joins a community's space, one of this server
        (``here``) or of another."""
        if is_in(state.get((MEMBER, user_id))):
            return  # a new display name or picture
        if here:
            if _owner(state) == user_id:
                return
            self.check_room(state)
        exceeded = await self._at_limit(user_id, space_id)
        if exceeded is not None:
            raise exceeded.error()

    def check_room(self, state: State) -> None:
        """Someone is to join, or be invited to, a community of this server."""
        members = sum(
            1
            for (t, user), e in state.items()
            if t == MEMBER and user != self._service and is_in(e)
        )
        if members >= (most := self._max_members()):
            raise Exceeded("members", most).error()

    async def check_create(self, owner: str) -> None:
        exceeded = await self._at_limit(owner, None)
        if exceeded is not None:
            raise exceeded.error()

    async def _at_limit(self, user_id: str, space_id: str | None) -> Exceeded | None:
        """The limit, if the account is in as many communities other than ``space_id`` as
        it may be. Rows that are out of date are dropped on the way."""
        most = await self._usage.scale(user_id, self._max_joined())
        others = [s for s in await self._store.joined_spaces(user_id) if s != space_id]
        count = len(others)
        for other in others:
            if count < most:
                break
            if not await self._is_in(other, user_id):
                await self._store.remove_joined(user_id, other)
                count -= 1
        return Exceeded("joined_communities", most) if count >= most else None

    async def _is_in(self, room_id: str, user_id: str) -> bool:
        found = await self._rooms.state(room_id, [(MEMBER, user_id)])
        return is_in(found.get((MEMBER, user_id)))

    # -- after the event ------------------------------------------------------

    def member_event(self, event: Any, state: State, *, here: bool) -> None:
        """A member event, once stored: of a community's space of this server (``here``),
        or of a room that is not of a community of this server. ``state``: the room's
        current state."""
        user_id = event.get_state_key() or ""
        membership = event.content.get("membership")
        mine = self._rooms.is_mine(user_id)
        if user_id == self._service or not (here or mine):
            return
        joined = membership == "join"
        full = owner = False
        if joined and here:
            owner = _owner(state) == user_id
            full = not owner and self._position(event, state) > self._max_members()
            if not (mine or full):
                return
        elif joined:
            if not self.is_remote_space(event.room_id, state):
                return
        elif membership not in ("leave", "ban") or not mine:
            return
        replaced = event.unsigned.get("replaces_state")
        self._changes.append(
            _Change(
                user_id=user_id,
                room_id=event.room_id,
                event_id=event.event_id,
                replaced=replaced if isinstance(replaced, str) else None,
                joined=joined,
                here=here,
                full=full,
                owner=owner,
            )
        )
        if not self._working:
            self._later("community_joins", 0, self._work)

    def _position(self, event: Any, state: State) -> int:
        """Which member of the space the one who joined is, by the order in which this
        server stored the joins: another server can make up times and depths."""
        order = event.internal_metadata.stream_ordering or 0
        before = sum(
            1
            for (t, user), e in state.items()
            if t == MEMBER
            and user not in (self._service, event.get_state_key())
            and is_in(e)
            and (e.internal_metadata.stream_ordering or 0) < order
        )
        return before + 1

    async def _work(self) -> None:
        """Take the changes one after another, in the order of their events."""
        if self._working:
            return
        self._working = True
        try:
            while self._changes:
                change = self._changes.popleft()
                try:
                    await self._take(change)
                except Exception:
                    logger.exception("could not follow a membership change of a community")
        finally:
            self._working = False

    async def _take(self, change: _Change) -> None:
        if not change.joined:
            await self._store.remove_joined(change.user_id, change.room_id)
            return
        mine = self._rooms.is_mine(change.user_id)
        new = mine and await self._store.add_joined(change.user_id, change.room_id)
        exceeded = None
        if change.full:
            exceeded = Exceeded("members", self._max_members())
        elif new and not change.owner:
            exceeded = await self._at_limit(change.user_id, change.room_id)
        if exceeded is not None and not await self._was_in(change):
            await self._undo(change, exceeded, 1)

    async def _was_in(self, change: _Change) -> bool:
        """Whether the event replaced a join: a new display name or picture."""
        if change.replaced is None:
            return False
        before = await self._lookup(change.room_id, change.replaced)
        content = before.get("content") if before is not None else None
        return isinstance(content, Mapping) and content.get("membership") == "join"

    async def _undo(self, change: _Change, exceeded: Exceeded, attempt: int) -> None:
        user_id, space_id = change.user_id, change.room_id
        sender, action = (self._service, "kick") if change.here else (user_id, "leave")
        content = {ev.CAUSE_FIELD: ev.cause(change.event_id, exceeded.fields())}
        try:
            await self._rooms.set_membership(sender, user_id, space_id, action, content)
        except ActionFailed as e:
            if await self._is_in(space_id, user_id):
                if attempt >= UNDO_TRIES:
                    logger.warning("a join over the limit of %s stays: %s", exceeded.limit, e)
                    return

                async def again() -> None:
                    await self._undo(change, exceeded, attempt + 1)

                delay = RETRY_MS * 2 ** (attempt - 1)
                self._later(f"community_undo_{change.event_id}", delay, again)
                return
            # Left by itself meanwhile.
        logger.info("undid a join over the limit of %s", exceeded.limit)
        if change.here:
            # A pass that ran in between may have let the member into the channels.
            self._recheck(space_id, user_id)

    # -- the rows -------------------------------------------------------------

    async def sync(self, space_id: str, members: Iterable[str]) -> None:
        """A full pass read the members of a community of this server."""
        mine = {u for u in members if u != self._service and self._rooms.is_mine(u)}
        for user_id in await self._store.sync_joined(space_id, mine):
            if not await self._is_in(space_id, user_id):  # not joined since the pass read them
                await self._store.remove_joined(user_id, space_id)
