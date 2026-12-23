# SPDX-License-Identifier: AGPL-3.0-only
"""A file goes when the message it was sent with is deleted.

The confirmation binds a claim to its event. Once that event is deleted (redacted), the
server that holds the file deletes it and its quota is free again, whoever deleted the
message: the member who sent it, or an owner or admin of the community, who may have
their account on another server and so cannot call ``release`` here.

``on_new_event`` sees the redaction. Synapse decides whether it counts (its sender needs
the room's level for it, or sent the message), so the message is read back through the
admin API, as in ``confirm``: only one that Synapse shows as redacted loses its file.

A deletion can go unnoticed: Synapse does not report the events it fetches later for a
time in which this server was offline, and a stop right after the event loses what was
to follow. So ``sweep``, a part of every expiry run, looks at the event of each confirmed
claim about once a day. DM files are left out: their room is not stored, and they go
after ``retention.dm_days`` anyway. So are the pictures of members in a community: there
can be thousands, and nobody can delete the events of its space.
"""

from __future__ import annotations

import logging
from collections.abc import Awaitable, Callable, Mapping
from typing import Any, Protocol

from usir_synapse.common.service import AdminApiError
from usir_synapse.media import store as st

logger = logging.getLogger(__name__)

REDACTION = "m.room.redaction"
#: Events ``sweep`` looks at in one run, one request to the admin API each.
SWEEP_BATCH = 200

Later = Callable[[str, int, Callable[[], Awaitable[None]]], None]


class _Admin(Protocol):
    async def event(self, room_id: str, event_id: str) -> dict[str, Any] | None: ...


def is_deleted(event: Mapping[str, Any]) -> bool:
    """Whether an event, as the admin API shows it, was redacted."""
    unsigned = event.get("unsigned")
    return isinstance(unsigned, Mapping) and unsigned.get("redacted_because") is not None


class Deletions:
    def __init__(
        self,
        admin: _Admin,
        store: st.Store,
        *,
        delete_file: Callable[[st.Claim], Awaitable[None]],
        later: Later,
        clock_ms: Callable[[], int],
    ) -> None:
        self._admin = admin
        self._store = store
        self._delete_file = delete_file
        self._later = later
        self._clock_ms = clock_ms

    async def on_new_event(self, event: Any, state_events: Any) -> None:
        """Only notes the redaction: Synapse waits for this before it goes on."""
        if event.type != REDACTION or not isinstance(event.redacts, str):
            return
        room_id, deleted = str(event.room_id), str(event.redacts)

        async def task() -> None:
            await self._message_deleted(room_id, deleted)

        self._later(f"media_deleted_{event.event_id}", 0, task)

    async def _message_deleted(self, room_id: str, event_id: str) -> None:
        claims = await self._store.claims_of_event(event_id)
        if not claims or not await self._gone(room_id, event_id):
            return
        for claim in claims:
            await self._delete_file(claim)
        logger.info("deleted %d files of a deleted message", len(claims))

    async def _gone(self, room_id: str, event_id: str) -> bool:
        event = await self._admin.event(room_id, event_id)
        return event is not None and is_deleted(event)

    async def sweep(self, checked_before: int) -> int:
        """Look again at the events not looked at since then; returns the files deleted."""
        deleted = 0
        for claim in await self._store.checked_before(checked_before, SWEEP_BATCH):
            if await self._unnoticed(claim):
                await self._delete_file(claim)
                deleted += 1
            else:
                await self._store.mark_checked(claim.claim_id, self._clock_ms())
        return deleted

    async def _unnoticed(self, claim: st.Claim) -> bool:
        if claim.event_room is None or claim.event_id is None:
            return False
        try:
            return await self._gone(claim.event_room, claim.event_id)
        except AdminApiError as e:  # the next sweep looks again
            logger.warning("could not look at the event of a file: status %d", e.code)
            return False
