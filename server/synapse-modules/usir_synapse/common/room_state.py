# SPDX-License-Identifier: AGPL-3.0-only
"""The room's state in the event callbacks, read only as far as a callback asks.

Once a module registers ``check_event_allowed`` or ``on_new_event``, Synapse 1.167 reads
the whole state of the room for every event, the event of every member included, once
before the event is stored and once after, and hands it to the callbacks. In a channel of
5000 members that is 10 000 events for each message and each join, and a community of 30
such channels does not fit the event cache, so that most of them come from the database
(docs/verification/04-community-consistency.md, finding 8). The callbacks of this module
look at a few state events, and most events they let pass without looking at any.

``install`` puts its own version of the two methods in front of Synapse's. A callback gets
a ``LazyState`` where Synapse promises the state, and asks for what it needs:

    async def on_new_event(self, event, state_events):
        state = await state_of(state_events, [("m.room.create", ""), ("m.room.member", user)])

If another module on the server registers such a callback as well, it counts on the whole
state: then Synapse's own version runs for all of them, and ``state_of`` picks from what
Synapse read. Written against Synapse 1.167.1: ``tests/common/test_room_state.py`` compares
it with Synapse's version, ``tests/community/test_synapse_community.py`` checks on a real
server that nothing reads every member.
"""

from __future__ import annotations

import logging
from collections.abc import Awaitable, Callable, Iterable, Mapping
from typing import Any

from synapse.api.errors import ModuleFailedException, SynapseError
from synapse.types.state import StateFilter
from synapse.util.async_helpers import delay_cancellation
from twisted.internet.defer import CancelledError

logger = logging.getLogger(__name__)

StateKey = tuple[str, str]
#: A type and a state key each; None stands for every state key.
Wanted = Iterable[tuple[str, str | None]]
Reader = Callable[[StateFilter], Awaitable[Mapping[StateKey, str]]]

#: Callbacks from these packages read the state with ``state_of``.
PACKAGES = frozenset({"usir_synapse", "usir_synapse_dev"})


class LazyState:
    """A room's state that nobody has read yet. It is no mapping on purpose: a callback
    that looks something up in it the usual way fails, where an empty mapping would tell
    it that the room has no such event."""

    def __init__(self, reader: Reader, get_events: Callable[[Any], Awaitable[Any]]) -> None:
        self._reader = reader
        self._get_events = get_events

    async def read(self, wanted: Wanted) -> dict[StateKey, Any]:
        state_filter = StateFilter.from_types(wanted)
        # The state of an event created in a batch comes back whole.
        ids = state_filter.filter_state(await self._reader(state_filter))
        events = await self._get_events(ids.values())
        return {key: events[event_id] for key, event_id in ids.items() if event_id in events}


#: What the callbacks are given as ``state_events``; ``state_of`` reads it.
RoomState = LazyState | Mapping[StateKey, Any]


async def state_of(state_events: RoomState, wanted: Wanted) -> dict[StateKey, Any]:
    """The wanted events of the state a callback was given; those that do not exist are
    not in the answer."""
    wanted = list(wanted)
    if isinstance(state_events, LazyState):
        return await state_events.read(wanted)
    found = {key: state_events[key] for key in wanted if key in state_events}
    types = {event_type for event_type, state_key in wanted if state_key is None}
    if types:
        found |= {key: event for key, event in state_events.items() if key[0] in types}
    return found


def _ours(callbacks: Iterable[Any]) -> bool:
    return all(
        str(getattr(callback, "__module__", "")).split(".", 1)[0] in PACKAGES
        for callback in callbacks
    )


def install(api: Any) -> None:
    """Called once, by ``build_context``; the callbacks may be registered later."""
    hs = getattr(api, "_hs", None)
    if not hasattr(hs, "get_module_api_callbacks"):
        return  # a test double of ModuleApi
    rules = hs.get_module_api_callbacks().third_party_event_rules
    states = hs.get_storage_controllers().state
    store = hs.get_datastores().main
    check_with_state, tell_with_state = rules.check_event_allowed, rules.on_new_event

    async def check_event_allowed(event: Any, context: Any) -> tuple[bool, dict[str, Any] | None]:
        callbacks = rules._check_event_allowed_callbacks
        if not _ours(callbacks):
            allowed, replacement = await check_with_state(event, context)
            return bool(allowed), replacement
        state = LazyState(context.get_prev_state_ids, store.get_events)
        for callback in callbacks:
            try:
                allowed, replacement = await delay_cancellation(callback(event, state))
            except (CancelledError, SynapseError):
                raise
            except Exception as e:
                raise ModuleFailedException(
                    "Failed to run `check_event_allowed` module API callback"
                ) from e
            if allowed is False:
                return False, None
            if isinstance(replacement, dict):
                return True, replacement
        return True, None

    async def on_new_event(event_id: str) -> None:
        callbacks = rules._on_new_event_callbacks
        if not _ours(callbacks):
            await tell_with_state(event_id)
            return
        if not callbacks:
            return
        event = await store.get_event(event_id, allow_rejected=True)
        if event.rejected_reason is not None:
            # Another server sent it, and by the rules of the room it does not count. Synapse
            # tells of it all the same; its own version would fail to find it.
            logger.debug("a new event was rejected: %s", event_id)
            return

        async def current(state_filter: StateFilter) -> Mapping[StateKey, str]:
            # Never waits for the full state of a room joined over federation, like
            # Synapse here: what completes it stores events, which end up here again.
            return dict(
                await states.get_current_state_ids(
                    event.room_id, state_filter, await_full_state=False
                )
            )

        state = LazyState(current, store.get_events)
        for callback in callbacks:
            try:
                await callback(event, state)
            except Exception:
                logger.exception("an on_new_event callback failed")

    rules.check_event_allowed = check_event_allowed
    rules.on_new_event = on_new_event
