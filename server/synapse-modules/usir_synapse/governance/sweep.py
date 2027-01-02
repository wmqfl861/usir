# SPDX-License-Identifier: AGPL-3.0-only
"""After a block: what this server and a blocked one still share is taken apart (AC8), and
this server's users leave the rooms of blocked communities (R10-07).

Blocking keeps new joins, invites and events out (``guard``, ``blocked_communities``),
but memberships from before the block stay (docs/adr/0004-server-blocking.md). The
sweep goes through every room this server knows, a page at a time through the local
admin API, and has this server's members leave

- every room of a blocked community: the space and the rooms that belong to it, as
  ``blocked_communities`` recognises them;
- every room created on a blocked server: the spaces and channels of its communities,
  and private chats one of its users started;
- private chats started here with a user of a blocked server. Accounts other than the
  service account can only create private chat rooms (technical plan, "建房和房间的
  类别"), so a room created by such an account that has a member of a blocked server
  is one of these.

In the communities created here, by the service account, it is the other way round: this
server's members stay and the blocked server's users are removed (``removals``). In
communities of a third server both stay, neither of them is this server's to remove.

The events say that a block is the reason, and whether of the server or of the community
(``causes``), so the app can tell the user.

Who created a room is what its create event says. Synapse's list has a creator too, but
that is no evidence: Synapse writes it down when a server answers a join, before it checks
the answer, and never corrects it. So a server that lets a join fail can put any name
there, for a room it has nothing to do with. Invites held from before the block are left
alone: nobody here knows who created a room this server only has an invite to, and
accepting one is checked by the guards.

The sweep runs in the background after an entry is added to either list and once a
day. It is safe to run again: the pages are offsets, so a room created meanwhile can be
seen twice, or missed until the next run. A request while it runs makes it go round once
more. One that did not get everywhere is made up for before the day is over: where
something failed it runs again after ``TICK_MS``, and then twice as long each time; and
since a restart may have cut one off, which nobody has written down, it also runs
``TICK_MS`` after every start. It logs counts only, never rooms or accounts. Users who
left or were removed are not brought back when the entry is removed; so it looks again
before each of them, and those who are still there when an operator takes a mistake back
stay.
"""

from __future__ import annotations

import functools
import logging
from collections.abc import Awaitable, Callable
from dataclasses import dataclass
from typing import Protocol

from usir_synapse.common.error_codes import (
    USIR_GOVERNANCE_COMMUNITY_BLOCKED,
    USIR_GOVERNANCE_SERVER_BLOCKED,
)
from usir_synapse.common.service import RoomPage
from usir_synapse.governance.guard import server_of
from usir_synapse.governance.removals import Removals

logger = logging.getLogger(__name__)

TASK = "governance_sweep"
PAGE_SIZE = 100
#: How often it is looked whether a sweep is due.
TICK_MS = 10 * 60 * 1000
EVERY_MS = 24 * 60 * 60 * 1000


class RoomAdmin(Protocol):
    async def list_rooms(self, start: int = 0, limit: int = 100) -> RoomPage: ...

    async def room_members(self, room_id: str) -> list[str]: ...


class CommunityRooms(Protocol):
    """``BlockedCommunities`` as the sweep sees it."""

    def has_entries(self) -> bool: ...

    async def check(self, room_id: str) -> bool: ...


@dataclass
class SweepResult:
    rooms: int = 0
    #: How often one of this server's users left a room.
    left: int = 0
    #: How often a blocked server's user was removed from a community of this server.
    removed: int = 0
    failed: int = 0

    def add(self, other: SweepResult) -> None:
        self.rooms += other.rooms
        self.left += other.left
        self.removed += other.removed
        self.failed += other.failed


class Sweep:
    def __init__(
        self,
        admin: RoomAdmin,
        creator_of: Callable[[str], Awaitable[str | None]],
        leave: Callable[[str, str, str], Awaitable[object]],
        is_mine: Callable[[str], bool],
        is_blocked: Callable[[str], bool],
        has_entries: Callable[[], bool],
        service_user_id: str,
        clock_ms: Callable[[], int],
        communities: CommunityRooms | None = None,
        removals: Removals | None = None,
    ) -> None:
        self._admin = admin
        self._creator_of = creator_of
        self._leave = leave
        self._is_mine = is_mine
        self._is_blocked = is_blocked
        self._has_entries = has_entries
        self._service_user_id = service_user_id
        self._clock_ms = clock_ms
        self._communities = communities
        self._removals = removals
        self._running = False
        self._again = False
        #: When the next one is due; how many in a row did not get everywhere.
        self._due_ts = 0
        self._short = 0

    async def run(self) -> SweepResult | None:
        """One sweep, or None when one is already running (it then goes round again)."""
        self._short = 0
        if self._running:
            self._again = True
            return None
        return await self._run()

    async def run_if_due(self) -> None:
        """Every ``TICK_MS``."""
        if not self._running and self._clock_ms() >= self._due_ts:
            await self._run()

    async def _run(self) -> SweepResult:
        self._running = True
        total, everywhere = SweepResult(), False
        try:
            while True:
                self._again = False
                result = await self._sweep()
                total.add(result)
                if not self._again:
                    break
            everywhere = result.failed == 0
        finally:
            self._running = False
            wait_ms = EVERY_MS if everywhere else min(TICK_MS << self._short, EVERY_MS)
            self._short = 0 if everywhere else self._short + 1
            self._due_ts = self._clock_ms() + wait_ms
        if total.left or total.removed or total.failed:
            logger.info(
                "block sweep: left %d rooms, removed %d members of communities here, %d failures",
                total.left,
                total.removed,
                total.failed,
            )
        return total

    async def _sweep(self) -> SweepResult:
        result = SweepResult()
        servers = self._has_entries()
        communities = self._communities
        if communities is not None and not communities.has_entries():
            communities = None
        if not servers and communities is None:
            return result
        start: int | None = 0
        while start is not None:
            page = await self._admin.list_rooms(start=start, limit=PAGE_SIZE)
            for room in page.rooms:
                result.rooms += 1
                if room.joined_local_members <= 0:
                    continue
                try:
                    await self._room(room.room_id, servers, communities, result)
                except Exception as e:  # deleted since it was listed, for one
                    result.failed += 1
                    logger.warning("could not look at a room after a block (%s)", type(e).__name__)
            start = page.next_start
        return result

    async def _room(
        self,
        room_id: str,
        servers: bool,
        communities: CommunityRooms | None,
        result: SweepResult,
    ) -> None:
        """One room that this server's users are in; ``servers``: servers are blocked,
        ``communities``: so are communities."""
        creator = await self._creator_of(room_id)
        if creator == self._service_user_id:
            if servers and self._removals is not None:
                removals = await self._removals.run(room_id)
                result.removed += removals.removed
                result.failed += removals.failed
            return
        if communities is not None and await communities.check(room_id):
            members = await self._admin.room_members(room_id)
            await self._leave_all(
                room_id,
                members,
                USIR_GOVERNANCE_COMMUNITY_BLOCKED,
                functools.partial(communities.check, room_id),
                result,
            )
            return
        if not servers or creator is None:
            return
        if self._is_mine(creator):
            others = members = await self._admin.room_members(room_id)
        elif self._is_blocked(server_of(creator)):
            others, members = [creator], await self._admin.room_members(room_id)
        else:
            return

        async def blocked() -> bool:
            return any(self._is_blocked(server_of(user_id)) for user_id in others)

        await self._leave_all(room_id, members, USIR_GOVERNANCE_SERVER_BLOCKED, blocked, result)

    async def _leave_all(
        self,
        room_id: str,
        members: list[str],
        errcode: str,
        blocked: Callable[[], Awaitable[bool]],
        result: SweepResult,
    ) -> None:
        """This server's members leave, as long as it is ``blocked``; ``errcode`` says why in
        the event."""
        for user_id in members:
            if not self._is_mine(user_id):
                continue
            if not await blocked():
                return
            try:
                await self._leave(user_id, room_id, errcode)
            except Exception as e:  # one room that cannot be left must not stop the rest
                result.failed += 1
                logger.warning("could not leave a room after a block (%s)", type(e).__name__)
            else:
                result.left += 1
