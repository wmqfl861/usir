# SPDX-License-Identifier: AGPL-3.0-only
"""Many joins of one channel at once.

Synapse 1.167 lets people into a room one after another: a join waits until all work on the one
before is done. In a new channel of a community of 300 that took a minute, in one of 5000 more
than ten, and in an encrypted channel nobody can ever read what was written before they came in.

``join`` makes joins that follow one another and has Synapse store and announce them together, as
Synapse does itself with the first events of a new room
(``EventCreationHandler.create_and_send_new_client_events``). Synapse checks each of these events
against the rules of the room, and the modules are asked about each (``check_event_allowed``).
What it looks at before a join is looked at here: whether the room is blocked, the account is
suspended, or a module is against it (``user_may_join_room``). That somebody may join because they
are in the space is for the caller to know.

Written against Synapse 1.167.1; ``tests/community/test_synapse_together.py`` joins channels there.
"""

from __future__ import annotations

import logging
from collections.abc import Iterable, Mapping
from typing import Any

from synapse.api.constants import EventContentFields
from synapse.events.snapshot import UnpersistedEventContext
from synapse.handlers.worker_lock import NEW_EVENT_DURING_PURGE_LOCK_NAME
from synapse.module_api.errors import SynapseError
from synapse.types import create_requester
from synapse.types.state import StateFilter

logger = logging.getLogger(__name__)

MEMBER = "m.room.member"


class _Ids(dict[tuple[str, str], str]):
    """The IDs of a room's state. Synapse makes text of much that it passes on, for its tracing,
    even where it traces nothing. With those of a channel of 5000, once for each of 250 joins and
    once more for all of them, everything else on the server had to wait for two seconds."""

    def __repr__(self) -> str:
        return f"<{len(self)} events>"


async def join(hs: Any, sender: str, room_id: str, joins: Mapping[str, Mapping[str, Any]]) -> bool:
    """Let users of this server into a room that ``sender`` created; ``joins`` says for each what
    their join is to say. Whoever may not join, or is invited, banned or in there already, is left
    out. False if it cannot be done just now: once one more event was written there, it can."""
    members, locks = hs.get_room_member_handler(), hs.get_worker_locks_handler()
    async with (
        # What Synapse holds while it changes a membership.
        members.member_linearizer.queue((room_id,)),
        locks.acquire_read_write_lock(NEW_EVENT_DURING_PURGE_LOCK_NAME, room_id, write=False),
    ):
        # They follow one event and go by the state after it. Where the history of the room has
        # several ends, the next join on its own brings them together.
        ends = await hs.get_datastores().main.get_forward_extremities_for_room(room_id)
        if len(ends) != 1:
            return False
        users = await _who_may(hs, room_id, joins)
        events = [_event(sender, room_id, user, joins[user]) for user in users]
        await _write(hs, sender, room_id, ends[0][0], events)
    return True


async def _who_may(hs: Any, room_id: str, users: Iterable[str]) -> list[str]:
    """Those of these users who are not in the room, invited or banned, and whom nothing that
    Synapse looks at before a join keeps from it."""
    store, states = hs.get_datastores().main, hs.get_storage_controllers().state
    if await store.is_room_blocked(room_id):
        return []
    wanted = StateFilter.from_types([(MEMBER, user) for user in users])
    known = await states.get_current_state(room_id, wanted)
    others = {user for (_, user), event in known.items() if event.membership != "leave"}
    # Synapse asks for one at a time, which takes as long as making the joins.
    suspended = await store.db_pool.simple_select_many_batch(
        table="users",
        column="name",
        iterable=users,
        retcols=("name",),
        keyvalues={"suspended": True},
        desc="usir_community_suspended",
    )
    others |= {str(name) for (name,) in suspended}
    checks = hs.get_module_api_callbacks().spam_checker
    return [
        user
        for user in users
        if user not in others
        and await checks.user_may_join_room(user, room_id, is_invited=False) == checks.NOT_SPAM
    ]


def _event(sender: str, room_id: str, user_id: str, content: Mapping[str, Any]) -> dict[str, Any]:
    """A join for which ``sender`` stands, like any other of a channel (``restricted_joins``)."""
    said = {key: value for key, value in content.items() if value is not None}
    allowed = {"membership": "join", EventContentFields.AUTHORISING_USER: sender}
    event = {"type": MEMBER, "room_id": room_id, "sender": user_id, "state_key": user_id}
    return {**event, "content": {**said, **allowed}}


async def _write(
    hs: Any, sender: str, room_id: str, end: str, events: Iterable[dict[str, Any]]
) -> None:
    """Write these state events one after the other behind ``end``, without those that Synapse or
    a module refuses. If the room does not allow one of the others, or it says what is so
    already, none is written."""
    handler, states = hs.get_event_creation_handler(), hs.get_storage_controllers().state
    requester = create_requester(sender)
    group = (await states.get_state_group_for_events([end]))[end]
    before, depth = _Ids(await states.get_state_ids_for_group(group)), None
    made: list[tuple[Any, Any]] = []
    for content in events:
        try:
            event, context = await handler.create_event(
                requester,
                content,
                prev_event_ids=[end],
                depth=depth,
                state_map=before,
                for_batch=True,
            )
        except SynapseError as e:
            logger.info("somebody is not let in together with others: %s", e)
            continue
        made.append((event, context))
        end, depth = event.event_id, event.depth + 1
        before[(event.type, event.state_key)] = end
    if made:
        stored = await UnpersistedEventContext.batch_persist_unpersisted_contexts(
            made, room_id, group, hs.get_datastores().state
        )
        await handler.handle_new_client_event(requester, stored, ratelimit=False)
        # Synapse lets so many a second into a room (``rc_joins_per_room``) and counts these, too:
        # whoever comes in on their own now, from another server say, would be refused for a while.
        limiter = hs.get_room_member_handler()._join_rate_per_room_limiter
        limiter.record_action(None, room_id, n_actions=-len(made))
