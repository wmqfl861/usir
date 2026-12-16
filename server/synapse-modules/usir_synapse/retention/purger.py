# SPDX-License-Identifier: AGPL-3.0-only
"""The purge round: every room this server holds, through the local admin API.

For each room listed by ``GET /_synapse/admin/v1/rooms``, one after another:

- A room of another server's community (the space or a channel) whose community was
  dissolved, or in which no member of this server is joined any more: the whole copy
  is deleted (``DELETE /_synapse/admin/v2/rooms``, with purge). Its announcements and
  group files go too; ``media`` releases the files once the space is gone.
- Otherwise, when the room's messages are purged by time (``policy``): history before
  ``now - keep`` is purged (``POST /_synapse/admin/v1/purge_history``) together with the
  messages of this server's own users (``delete_local_events``).

Synapse picks the cut by the time this server received the events, like its own
retention jobs, and keeps the last event before the cut and all room state (a
limitation the requirements state). Events backfilled from other servers lie before
the cut by their place in the room, so they go as well. Purges are tasks in Synapse;
the round waits for each before the next, so that one round never loads Synapse with
more than one purge at a time, and records how long it took.

The log has numbers only: no rooms, no accounts.
"""

from __future__ import annotations

import logging
from collections.abc import Awaitable, Callable
from dataclasses import dataclass
from typing import Any, Protocol

from usir_synapse.common.service import AdminApiError, RoomSummary
from usir_synapse.retention.policy import COMMUNITY_KINDS
from usir_synapse.retention.rooms import RoomPolicies

logger = logging.getLogger(__name__)

PAGE = 500
DISSOLVED = "org.usir.community.dissolved"
#: A room whose purge or deletion takes this long counts as heavy in the round's log.
HEAVY_MS = 1000
#: Waits between status checks of a purge or a deletion, growing to the last one.
POLL_S = (0.1, 0.2, 0.5, 1.0, 2.0)
DONE = frozenset({"complete", "failed"})


class _Admin(Protocol):
    async def list_rooms(self, start: int = 0, limit: int = 100) -> Any: ...

    async def purge_history(
        self, room_id: str, before_ts: int, *, delete_local_events: bool = True
    ) -> str: ...

    async def purge_status(self, purge_id: str) -> str: ...

    async def delete_room(
        self, room_id: str, *, block: bool = False, purge: bool = True
    ) -> str: ...

    async def delete_status(self, delete_id: str) -> str: ...


class _Api(Protocol):
    server_name: str

    async def get_room_state(self, room_id: str, event_filter: Any = None) -> Any: ...


@dataclass
class RoundStats:
    rooms: int = 0
    #: Purged up to the cut.
    purged: int = 0
    #: Nothing older than the cut.
    empty: int = 0
    #: Not purged by time (announcements, group files, spaces).
    kept: int = 0
    #: Copies of other servers' communities deleted.
    deleted: int = 0
    failed: int = 0
    took_ms: int = 0
    slowest_ms: int = 0
    #: Rooms that took at least HEAVY_MS (a first purge of a big room), and how long
    #: they took together.
    heavy: int = 0
    heavy_ms: int = 0


def server_of(user_id: str) -> str:
    return user_id.split(":", 1)[1] if ":" in user_id else ""


class Purger:
    def __init__(
        self,
        api: _Api,
        admin: _Admin,
        policies: RoomPolicies,
        *,
        clock_ms: Callable[[], int],
        sleep: Callable[[float], Awaitable[None]],
        timeout_s: Callable[[], int],
    ) -> None:
        self._api = api
        self._admin = admin
        self._policies = policies
        self._clock_ms = clock_ms
        self._sleep = sleep
        self._timeout_s = timeout_s
        self._server = api.server_name

    async def round(self) -> RoundStats:
        stats = RoundStats()
        started = self._clock_ms()
        dissolved: dict[str, bool] = {}
        start: int | None = 0
        seen: set[str] = set()
        while start is not None:
            page = await self._admin.list_rooms(start, PAGE)
            for summary in page.rooms:
                # Pages are offsets: a deletion shifts the later ones, so a room may
                # come twice. It is only handled once.
                if summary.room_id in seen:
                    continue
                seen.add(summary.room_id)
                stats.rooms += 1
                began = self._clock_ms()
                try:
                    await self._room(summary, stats, dissolved)
                except Exception:
                    stats.failed += 1
                    logger.exception("retention failed for a room")
                took = self._clock_ms() - began
                stats.slowest_ms = max(stats.slowest_ms, took)
                if took >= HEAVY_MS:
                    stats.heavy += 1
                    stats.heavy_ms += took
            start = page.next_start
        stats.took_ms = self._clock_ms() - started
        return stats

    async def _room(
        self, summary: RoomSummary, stats: RoundStats, dissolved: dict[str, bool]
    ) -> None:
        room, keep = await self._policies.keep_ms(summary.room_id)
        foreign = summary.creator != "" and server_of(summary.creator) != self._server
        if (
            room.kind in COMMUNITY_KINDS
            and foreign
            and room.space_id is not None
            and (
                summary.joined_local_members == 0
                or await self._is_dissolved(room.space_id, dissolved)
            )
        ):
            await self._delete_copy(summary.room_id, stats)
            return
        if keep is None:
            stats.kept += 1
            return
        before = self._clock_ms() - keep
        try:
            purge_id = await self._admin.purge_history(
                summary.room_id, before, delete_local_events=True
            )
        except AdminApiError as e:
            if e.code == 404:  # "there is no event to be purged"
                stats.empty += 1
                return
            raise
        status = await self._wait(self._admin.purge_status, purge_id)
        if status == "complete":
            stats.purged += 1
        else:
            stats.failed += 1
            logger.warning("a purge ended as %s", status)

    async def _is_dissolved(self, space_id: str, cache: dict[str, bool]) -> bool:
        if space_id not in cache:
            state = await self._api.get_room_state(space_id, [(DISSOLVED, "")])
            cache[space_id] = (DISSOLVED, "") in state
        return cache[space_id]

    async def _delete_copy(self, room_id: str, stats: RoundStats) -> None:
        delete_id = await self._admin.delete_room(room_id, block=False, purge=True)
        status = await self._wait(self._admin.delete_status, delete_id)
        if status == "complete":
            stats.deleted += 1
            self._policies.forget(room_id)
        else:
            stats.failed += 1
            logger.warning("deleting a copy of a community room ended as %s", status)

    async def _wait(self, status_of: Callable[[str], Awaitable[str]], task_id: str) -> str:
        """Poll until the task is done or the timeout passed ("timeout")."""
        deadline = self._clock_ms() + self._timeout_s() * 1000
        tries = 0
        while True:
            status = await status_of(task_id)
            if status in DONE:
                return status
            if self._clock_ms() >= deadline:
                return "timeout"
            await self._sleep(POLL_S[min(tries, len(POLL_S) - 1)])
            tries += 1
