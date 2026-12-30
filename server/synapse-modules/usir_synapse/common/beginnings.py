# SPDX-License-Identifier: AGPL-3.0-only
"""Gets what other servers have of a room although nobody has what came before that any more.

What a server has of a room begins where the first of its users came in. The rest it gets from
the others when somebody scrolls back. If those went back to a backup in the meantime, or are
gone for good, some of that is nowhere any more. Then a server that gets the first event of
another one needs the state that the room had there. Synapse asks for the state after the event
before it. Nobody can tell that one, so it does without the event, and without the next one as
well, because it has just asked in vain for what came before that. People do not find these two,
and see no gap. If nothing came after them, a server that was restored does not even learn that
somebody came in.

The server that has the event does know the state just before it, though. So it is asked for that
(``Beginnings``). It is the same server that Synapse asks, and what it says is checked in the same
way. It counts beside what this server has, not instead of it: that is why nothing is done if
some of what came before the event is here.

When it is sent such an event, Synapse refuses it, because a sender could just hold back what
came before. ``take_first`` is for one that this server asked for itself.

Not part of the module API: pinned together with Synapse 1.167.1 (requirements-dev.txt).
tests/community/test_synapse_two_servers.py runs it on two servers.
"""

from __future__ import annotations

import logging
from typing import TYPE_CHECKING, Any

from synapse.api.errors import (
    FederationError,
    FederationPullAttemptBackoffError,
    HttpResponseException,
)

if TYPE_CHECKING:
    from usir_synapse.common.context import ModuleContext

logger = logging.getLogger(__name__)


class Beginnings:
    """Wraps how Synapse finds out the state of a room before an event that it got from another
    server. Installed from ``module.py``."""

    def __init__(self, ctx: ModuleContext) -> None:
        self._hs: Any = getattr(ctx.api, "_hs", None)

    def install(self) -> None:
        hs = self._hs
        if not hasattr(hs, "get_federation_event_handler"):
            return  # a test double of ModuleApi
        self._events = events = hs.get_federation_event_handler()
        if not hasattr(events, "_compute_event_context_with_maybe_missing_prevs"):
            return  # a handler double without it (another package's tests)
        self._find_out = events._compute_event_context_with_maybe_missing_prevs
        events._compute_event_context_with_maybe_missing_prevs = self._context

    async def _context(self, server: str, event: Any) -> Any:
        try:
            return await self._find_out(server, event)
        except (FederationError, FederationPullAttemptBackoffError) as e:
            if not _nobody_can_tell(e) or await self._some_is_here(event):
                raise
            try:
                state = await self._state_before(server, event)
            except Exception as cause:  # it does not know that either
                logger.info("nobody knows what a room was like: %s", type(cause).__name__)
                raise e from cause
        return await self._hs.get_state_handler().compute_event_context(
            event, state_ids_before_event=state, partial_state=False
        )

    async def _some_is_here(self, event: Any) -> bool:
        store = self._hs.get_datastores().main
        return bool(await store.have_events_in_timeline(event.prev_event_ids()))

    async def _state_before(self, server: str, event: Any) -> dict[tuple[str, str], str]:
        """The state of the room just before an event that this server has. Whatever of it is not
        here yet, Synapse gets and checks."""
        store, client = self._hs.get_datastores().main, self._hs.get_federation_client()
        room_id, event_id = event.room_id, event.event_id
        state_ids, others = await client.get_room_state_ids(server, room_id, event_id=event_id)
        named = {*state_ids, *others}
        missing = named - await store.have_seen_events(room_id, named)
        if len(missing) * 10 >= len(named):  # Synapse goes by this as well
            state, others = await client.get_room_state(
                server, room_id, event_id=event_id, room_version=event.room_version
            )
            await self._events._auth_and_persist_outliers(room_id, [*others, *state])
        elif missing:
            await self._events._get_events_and_persist(server, room_id, missing)
        known = await store.get_metadata_for_events(state_ids)
        return {
            (about.event_type, about.state_key): event_id
            for event_id, about in known.items()
            if about.room_id == room_id and about.state_key is not None
        }


def _nobody_can_tell(error: Exception) -> bool:
    """Whether the server says that it does not know the state after the event before. If that
    was asked a while ago, Synapse does not ask again."""
    cause = error.__context__
    return isinstance(error, FederationPullAttemptBackoffError) or (
        isinstance(cause, HttpResponseException) and cause.code == 404
    )


async def take_first(hs: Any, server: str, event: Any) -> bool:
    """Have Synapse take an event that this server asked another one for, although some of what
    came before it is neither here nor to be had. Whether it did."""
    try:
        events = hs.get_federation_event_handler()
        await events._process_pulled_events(server, [event], backfilled=False)
        return bool(await hs.get_datastores().main.have_events_in_timeline([event.event_id]))
    except Exception as e:
        logger.warning("could not take an event as the first: %s", type(e).__name__)
        return False
