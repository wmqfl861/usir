# SPDX-License-Identifier: AGPL-3.0-only
"""usir_synapse.retention (WP2): this server purges messages by the kind of the room.

Only the module purges; Synapse's own purge jobs match no room (baseline) and its
retention support only filters what clients get. Never decrypts anything.

- ``policy``: how long a room's messages stay here, by its kind.
- ``rooms``: that answer for one room, with what its channel states.
- ``purger``: the round over every room, each ``retention.interval_s`` (an hour), and
  the deletion of this server's copies of communities dissolved on their server: the
  channels minutes later, for which a round comes early, the space after
  ``community.dissolved_days``.
- ``left``: which rooms go because nobody of this server is in them any more, above all
  private chats that were deleted.
- ``copies``: which community each such copy belongs to and which communities were
  dissolved, written down while the rooms' state is there (``store``, ``migrations/``).
- ``existence``: asks the communities' servers once a day whether they were dissolved,
  for the dissolutions that did not reach this server.
- ``history``: what came due in one room, and having Synapse delete it.
- ``gaps``: what this server lacks of a room stays known when Synapse does that.
- ``hours``: when each room got events, so that a round asks Synapse only about the
  rooms where some came due.
- ``guard``: expired events that other servers send again are stored pruned and shown
  to no one (``check_event_for_spam``), and it tells ``copies`` and ``hours`` about the
  events they need.

``setup`` returns the ``Retention``; ``UsirModule`` calls its ``start``.
"""

from __future__ import annotations

import logging
from collections.abc import Mapping
from functools import partial
from typing import TYPE_CHECKING, Any

from usir_synapse.common.deletion import delete_room
from usir_synapse.common.tunables import TunableError
from usir_synapse.retention import gaps
from usir_synapse.retention.copies import Copies
from usir_synapse.retention.existence import Existence, federation_join_info
from usir_synapse.retention.guard import ExpiredEvents
from usir_synapse.retention.history import History
from usir_synapse.retention.hours import Hours
from usir_synapse.retention.left import LeftRooms
from usir_synapse.retention.policy import DAY_MS, Days
from usir_synapse.retention.purger import Dissolved, Purger, RoundStats, creator_of
from usir_synapse.retention.rooms import RoomPolicies
from usir_synapse.retention.store import Store

if TYPE_CHECKING:
    from usir_synapse.common.context import ModuleContext

logger = logging.getLogger(__name__)

OWNER = "wp2"
#: The periodic task looks this often whether a round is due.
TICK_MS = 5_000
#: The first round after a start waits this long, or one interval if that is shorter.
FIRST_ROUND_MS = 300_000
ROUND_TASK = "retention_round"
#: One round in this long asks Synapse about every room (``hours``), not only about those
#: where something came due.
FULL_ROUND_MS = 86_400_000
#: How often communities that are due are asked about, or every purge round if that is
#: more often (only in tests).
EXISTENCE_MS = 60_000
EXISTENCE_TASK = "retention_existence"
#: How long this server's copies of a dissolved community's channels stay, for the phones
#: that are syncing, and how long the community's server gets to take everyone out of the
#: space, which is thousands of removals in a big community.
DISSOLVED_CHANNELS_MS = 600_000
DISSOLVED_MEMBERS_MS = 3_600_000
#: Used when the community package is not enabled.
COMMUNITY_DEFAULTS = {
    "community.retention_default_days": 90,
    "community.retention_max_days": 365,
    "community.dissolved_days": 7,
}


class Retention:
    def __init__(self, ctx: ModuleContext) -> None:
        self.ctx = ctx
        t = ctx.tunables
        t.define(
            "retention.dm_days",
            3,
            doc="How long this server keeps the messages of DM rooms, in days.",
            minimum=1,
            maximum=3650,
            lowering_deletes=True,
        )
        t.define(
            "retention.other_days",
            3,
            doc=(
                "How long this server keeps the messages of rooms that are neither DMs nor"
                " community rooms, in days. By the baseline this server's users cannot"
                " enter such rooms."
            ),
            minimum=1,
            maximum=3650,
            lowering_deletes=True,
        )
        t.define(
            "retention.interval_s",
            3600,
            doc="How often the purge round runs, in seconds. Only tests go below 600.",
            minimum=5,
            maximum=86400,
        )
        t.define(
            "retention.day_ms",
            DAY_MS,
            doc="Length of a retention day in milliseconds. Only tests shorten it.",
            minimum=1000,
            maximum=DAY_MS,
            tests_only=True,
        )
        t.define(
            "retention.purge_timeout_s",
            600,
            doc="How long the round waits for one purge or deletion before going on.",
            minimum=10,
            maximum=86400,
        )
        self.policies = RoomPolicies(ctx.api, ctx.rooms, self.days, ctx.clock_ms)
        self.store = Store(ctx.api)
        self.copies = Copies(ctx.api, ctx.rooms, self.store, ctx.api.server_name, ctx.clock_ms)
        self.hours = Hours(self.store, ctx.clock_ms)
        self.guard = ExpiredEvents(self.policies, self.copies, self.hours, ctx.clock_ms)
        left = LeftRooms(
            ctx.api,
            ctx.config.service_localpart,
            creator_of=partial(creator_of, ctx.api),
            day_ms=lambda: int(t.get("retention.day_ms")),
            clock_ms=ctx.clock_ms,
        )
        self.purger = Purger(
            ctx.api,
            ctx.admin,
            self.policies,
            self.store,
            self.hours,
            History(ctx.api),
            left,
            creator_of=partial(creator_of, ctx.api),
            delete_room=partial(delete_room, ctx.api),
            dissolved=self.dissolved,
            on_dissolved=ctx.hooks.community_dissolved,
            clock_ms=ctx.clock_ms,
            sleep=ctx.api.sleep,
            timeout_s=lambda: int(t.get("retention.purge_timeout_s")),
        )
        self.existence = Existence(
            federation_join_info(ctx.api),
            self.store,
            communities=lambda: self.purger.communities,
            server_allowed=ctx.policy.server_allowed,
            every_ms=lambda: int(t.get("retention.day_ms")),
            clock_ms=ctx.clock_ms,
        )
        self._last_round_ms: int | None = None
        self._last_full_ms: int | None = None
        self._started_ms = ctx.clock_ms()
        self.last_round: RoundStats | None = None

    def days(self) -> Days:
        t = self.ctx.tunables
        longest = self._community("community.retention_max_days")
        return Days(
            dm=int(t.get("retention.dm_days")),
            other=int(t.get("retention.other_days")),
            community_default=min(self._community("community.retention_default_days"), longest),
            community_max=longest,
            day_ms=int(t.get("retention.day_ms")),
        )

    def dissolved(self) -> Dissolved:
        day_ms = int(self.ctx.tunables.get("retention.day_ms"))
        members_ms = min(DISSOLVED_MEMBERS_MS, day_ms)
        space_ms = self._community("community.dissolved_days") * day_ms
        return Dissolved(min(DISSOLVED_CHANNELS_MS, day_ms), members_ms, max(members_ms, space_ms))

    def _community(self, key: str) -> int:
        try:
            return int(self.ctx.tunables.get(key))
        except TunableError:
            return COMMUNITY_DEFAULTS[key]

    def server_retention(self) -> dict[str, int]:
        return {"dm_days": int(self.ctx.tunables.get("retention.dm_days"))}

    def register(self) -> None:
        self.ctx.api.register_spam_checker_callbacks(
            check_event_for_spam=self.guard.check_event_for_spam
        )
        gaps.install(self.ctx.api)
        self.ctx.server_info.provide("retention", self.server_retention, owner=OWNER)

    async def start(self) -> None:
        self._started_ms = self.ctx.clock_ms()
        if self.ctx.tasks.runs_periodic_tasks:
            self.ctx.tasks.every(ROUND_TASK, TICK_MS, self.tick)
            interval_ms = int(self.ctx.tunables.get("retention.interval_s")) * 1000
            self.ctx.tasks.every(EXISTENCE_TASK, min(EXISTENCE_MS, interval_ms), self._ask)

    async def tick(self) -> None:
        interval_ms = int(self.ctx.tunables.get("retention.interval_s")) * 1000
        now = self.ctx.clock_ms()
        last = self._last_round_ms
        if last is None:
            due = now - self._started_ms >= min(interval_ms, FIRST_ROUND_MS)
        else:
            due = now - last >= interval_ms or self._channels_are_due(last, now)
        if due:
            await self.round()

    def _channels_are_due(self, last: int, now: int) -> bool:
        """Whether the time of a dissolved community's channels came after the last round.
        They do not wait for the hour to end: the other servers delete theirs now, and tell
        this one of no new devices of the people in them from then on, while what it knows of
        those stays current for it as long as the channels are here (``common.devices``)."""
        wait_ms = self.dissolved().channels_ms
        known = self.store.known_dissolved.values()
        return now - last >= wait_ms and any(last < since + wait_ms <= now for since in known)

    async def _ask(self) -> None:
        await self.existence.run()

    async def round(self) -> RoundStats:
        now = self._last_round_ms = self.ctx.clock_ms()
        full = self._last_full_ms is None or now - self._last_full_ms >= FULL_ROUND_MS
        stats = await self.purger.round(full=full)
        if full:
            self._last_full_ms = now
        self.last_round = stats
        logger.info(
            "purge round over %d rooms took %d ms, the slowest %d ms, %d rooms of a second"
            " or more %d ms together: %d purged, %d with nothing to purge, %d with nothing"
            " due, %d kept, %d copies deleted, %d deleted that nobody here was in any more, %d"
            " failed; %d messages that no purge gets to"
            " lost their content; %d expired events from other servers refused since the"
            " last round",
            stats.rooms,
            stats.took_ms,
            stats.slowest_ms,
            stats.heavy,
            stats.heavy_ms,
            stats.purged,
            stats.empty,
            stats.quiet,
            stats.kept,
            stats.deleted,
            stats.left,
            stats.failed,
            stats.stripped,
            self.guard.take_refused(),
        )
        return stats


def setup(ctx: ModuleContext, config: Mapping[str, Any]) -> Retention:
    """Define tunables, register the federation check and the server_info part."""
    if config:
        raise ValueError(f"usir_synapse.retention takes no options yet: {sorted(config)}")
    retention = Retention(ctx)
    retention.register()
    return retention
