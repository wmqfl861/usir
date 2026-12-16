# SPDX-License-Identifier: AGPL-3.0-only
"""After a block: this server's users leave what they share with blocked servers (AC8)
and the rooms of blocked communities (R10-07).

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

Communities created here keep their members; what members from a blocked server send
is not shown here anyway. Invites held from before the block are left alone: Synapse
does not know who created a room it only has an invite to, and accepting one is checked
by the guards.

The sweep runs in the background after an entry is added to either list and once a
day. It is safe to run again: the pages are offsets, so a room created meanwhile can be
seen twice, or missed until the next run. A request while it runs makes it go round once
more. It logs counts only, never rooms or accounts. Users who left are not brought back
when the entry is removed.
"""

from __future__ import annotations

import logging
from collections.abc import Awaitable, Callable
from dataclasses import dataclass
from typing import Protocol

from usir_synapse.common.service import RoomPage
from usir_synapse.governance.guard import server_of

logger = logging.getLogger(__name__)

TASK = "governance_sweep"
PAGE_SIZE = 100


class RoomAdmin(Protocol):
    async def list_rooms(self, start: int = 0, limit: int = 100) -> RoomPage: ...

    async def room_members(self, room_id: str) -> list[str]: ...


class CommunityRooms(Protocol):
    """``BlockedCommunities`` as the sweep sees it."""

    def has_entries(self) -> bool: ...

    async def blocks_now(self, room_id: str) -> bool: ...


@dataclass
class SweepResult:
    rooms: int = 0
    left: int = 0
    failed: int = 0


class Sweep:
    def __init__(
        self,
        admin: RoomAdmin,
        leave: Callable[[str, str], Awaitable[object]],
        is_mine: Callable[[str], bool],
        is_blocked: Callable[[str], bool],
        has_entries: Callable[[], bool],
        service_user_id: str,
        communities: CommunityRooms | None = None,
    ) -> None:
        self._admin = admin
        self._leave = leave
        self._is_mine = is_mine
        self._is_blocked = is_blocked
        self._has_entries = has_entries
        self._service_user_id = service_user_id
        self._communities = communities
        self._running = False
        self._again = False

    async def run(self) -> SweepResult | None:
        """One sweep, or None when one is already running (it then goes round again)."""
        if self._running:
            self._again = True
            return None
        self._running = True
        total = SweepResult()
        try:
            while True:
                self._again = False
                result = await self._sweep()
                total.rooms += result.rooms
                total.left += result.left
                total.failed += result.failed
                if not self._again:
                    break
        finally:
            self._running = False
        if total.left or total.failed:
            logger.info(
                "block sweep: left %d rooms, %d could not be left", total.left, total.failed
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
                if communities is not None and await communities.blocks_now(room.room_id):
                    await self._leave_all(room.room_id, None, result)
                elif servers and room.creator:
                    await self._room(room.room_id, room.creator, result)
            start = page.next_start
        return result

    async def _room(self, room_id: str, creator: str, result: SweepResult) -> None:
        if self._is_blocked(server_of(creator)):
            members = await self._admin.room_members(room_id)
        elif self._is_mine(creator) and creator != self._service_user_id:
            members = await self._admin.room_members(room_id)
            if not any(self._is_blocked(server_of(m)) for m in members):
                return
        else:
            return
        await self._leave_all(room_id, members, result)

    async def _leave_all(
        self, room_id: str, members: list[str] | None, result: SweepResult
    ) -> None:
        """This server's members leave; ``members`` are asked for when not given."""
        if members is None:
            members = await self._admin.room_members(room_id)
        for user_id in members:
            if not self._is_mine(user_id):
                continue
            try:
                await self._leave(user_id, room_id)
            except Exception as e:  # one room that cannot be left must not stop the rest
                result.failed += 1
                logger.warning("could not leave a room after a block (%s)", type(e).__name__)
            else:
                result.left += 1
