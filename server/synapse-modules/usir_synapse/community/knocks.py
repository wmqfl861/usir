# SPDX-License-Identifier: AGPL-3.0-only
"""What an applicant answers is there only while they wait.

An application is a knock on the space, and the answer to the community's question is the
reason that it gives (C4, ``org.usir.community.join_question``). A knock is an event like
every other change of the members: everybody in the space gets it, on whatever server they
are, and whoever comes in later finds it further up. An owner or admin needs the answer to
decide, and nobody needs it after that. So when an application is over, however it ended, the
community's server redacts the knock, and what stays is that there was one. An answer goes as
well when the applicant gives another one.

- ``came`` notes the knocks that have an answer, as they come.
- The reconciler looks at whoever moved, and at everybody from time to time, and has
  ``settle`` erase the answers of those who do not wait any more. One that cannot be erased
  stays noted until the next full pass, and one that was not noted is noted then.
- ``redacted``: Synapse shows with a member event what the one before it said, and has both in
  memory. Every server in the space has to read the one that followed again.
- ``moved_elsewhere``: the server of the applicant hears of the redaction only if somebody of
  it is in the space. It keeps the knock as an event of its own, and erases that answer
  itself.
"""

from __future__ import annotations

import logging
from collections.abc import Mapping
from typing import Any

from usir_synapse.community.matrix import ActionFailed, Rooms, StateEvent
from usir_synapse.community.plan import MEMBER
from usir_synapse.community.store import Store

logger = logging.getLogger(__name__)


def _answered(event: Any) -> bool:
    """Whether a member event is an application with an answer that is still there."""
    return event.content.get("membership") == "knock" and bool(event.content.get("reason"))


class Knocks:
    def __init__(self, rooms: Rooms, store: Store, *, service_user_id: str) -> None:
        self._rooms = rooms
        self._store = store
        self._service = service_user_id

    async def came(self, event: Any) -> None:
        """A member event of a space of this server, once stored (``on_new_event``)."""
        if not _answered(event):
            return
        try:
            await self._store.note_answer(
                event.room_id, event.get_state_key() or "", event.event_id
            )
        except Exception as e:  # the pass that looks at the applicant does it
            logger.warning("an answer is not noted yet: %s", type(e).__name__)

    async def settle(
        self, space_id: str, users: set[str] | None, members: Mapping[str, StateEvent]
    ) -> set[str]:
        """Erase the answers of those of these users (None: of everyone) who do not wait any
        more, and return whose could not be erased. ``members``: their member events in the
        space, as they were a moment ago."""
        noted = await self._store.answers(space_id)
        for user_id, event in members.items():
            if _answered(event) and event.event_id not in noted:
                await self._store.note_answer(space_id, user_id, event.event_id)
        theirs = {e: user_id for e, user_id in noted.items() if users is None or user_id in users}
        if not theirs:
            return set()
        keys = [(MEMBER, user_id) for user_id in sorted(set(theirs.values()))]
        now = await self._rooms.state(space_id, keys)
        waiting = {event.event_id for event in now.values()}
        return await self._erase(space_id, {e: theirs[e] for e in sorted(theirs.keys() - waiting)})

    async def clear(self, space_id: str) -> set[str]:
        """The community is dissolved: nobody is let in any more. Returns whose answer could
        not be erased."""
        return await self._erase(space_id, await self._store.answers(space_id))

    async def _erase(self, space_id: str, answers: Mapping[str, str]) -> set[str]:
        """``answers``: by whom is each of these events."""
        left = set()
        for event_id, user_id in answers.items():
            event = (await self._rooms.events([event_id])).get(event_id)
            if event is not None and _answered(event):
                try:
                    await self._rooms.redact(self._service, space_id, event_id)
                except ActionFailed as e:
                    logger.warning("could not erase an answer: %s", e)
                    left.add(user_id)
                    continue
                logger.info("erased the answer of an application that is over")
            await self._store.forget_answer(event_id)
        return left

    async def redacted(self, event: Any) -> None:
        """A redaction in any room, once stored (``on_new_event``)."""
        if isinstance(event.redacts, str):
            await self._rooms.read_next_again(event.room_id, event.redacts)

    async def moved_elsewhere(self, event: Any) -> None:
        """A member event in a room that is not of a community of this server, once stored.
        An application there is over with whatever follows it but a join, which only somebody
        can make who was invited."""
        user_id = event.get_state_key() or ""
        if event.content.get("membership") != "join" and self._rooms.is_mine(user_id):
            await self._rooms.forget_knocks(event.room_id, user_id)
