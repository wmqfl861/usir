# SPDX-License-Identifier: AGPL-3.0-only
"""Expired messages that come back from other servers are not kept and not shown.

After a purge, Synapse fetches the purged history again from servers that keep it
longer as soon as someone pages back (backfill), and it accepts old events that a
server sends late. Synapse calls ``check_event_for_spam`` for every event it receives
over federation, backfilled or not: an event that is older than this server keeps
messages of its room is refused here, so Synapse stores it pruned (no content) and
soft-failed, and gives it to no client. The next purge round removes what is left.

This also covers what Synapse's visibility filter cannot: the filter follows the
channel's ``m.room.retention`` (the community's setting), while this server may keep
the channel's messages for less, and DM rooms have no such event at all.

State events always pass (retention never applies to them), and so does everything
younger than one day, which is never expired here: that keeps the check out of the
way of events being sent now, including this server's own. State events are shown to
``copies`` first, since the room's state is still the one before them.
"""

from __future__ import annotations

from collections.abc import Callable
from typing import Any

from synapse.api.errors import Codes
from synapse.module_api import NOT_SPAM

from usir_synapse.retention.copies import Copies
from usir_synapse.retention.hours import Hours
from usir_synapse.retention.rooms import RoomPolicies


class ExpiredEvents:
    def __init__(
        self,
        policies: RoomPolicies,
        copies: Copies,
        hours: Hours,
        clock_ms: Callable[[], int],
    ) -> None:
        self._policies = policies
        self._copies = copies
        self._hours = hours
        self._clock_ms = clock_ms
        #: Events refused since the last purge round, for its log line.
        self.refused = 0

    async def check_event_for_spam(self, event: Any) -> Any:
        if event.is_state():
            await self._copies.seen(event)
        elif await self._expired(event):
            self.refused += 1
            self._hours.again(str(event.room_id))
            return Codes.FORBIDDEN
        await self._hours.note(str(event.room_id))
        return NOT_SPAM

    async def _expired(self, event: Any) -> bool:
        age = self._clock_ms() - int(event.origin_server_ts)
        if age < self._policies.days().day_ms:
            return False
        _, keep = await self._policies.keep_ms(str(event.room_id))
        return keep is not None and age >= keep

    def take_refused(self) -> int:
        refused, self.refused = self.refused, 0
        return refused
