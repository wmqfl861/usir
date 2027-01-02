# SPDX-License-Identifier: AGPL-3.0-only
"""Rooms as an account of this server knew them, for reports by someone who is out.

Synapse forgets the state of a room once nobody from this server is in it; the events
stay and go by time. That is what is left after somebody leaves a private chat with an
account elsewhere, or is put out of a community as the only one from here, and what
happened there is still to be reported. Then a report goes by the state at the account's
own last membership event. Someone who was only invited, from another server, never had
any state here: the invite says who sent it. This is so for the 90 days that a private chat
stays after the last one from here got out of it; then it is deleted (``retention.left``).

Not part of the module API: pinned together with Synapse (requirements-dev.txt).
"""

from __future__ import annotations

from collections.abc import Collection, Iterable, Mapping
from typing import TYPE_CHECKING, Any

from synapse.types.state import StateFilter

from usir_synapse.governance.guard import CREATE, MEMBER

if TYPE_CHECKING:
    from synapse.events import EventBase
    from synapse.module_api import ModuleApi
    from synapse.storage.databases.main import DataStore

State = Mapping[tuple[str, str], Any]

#: In the event by which somebody leaves or is put out, Synapse writes no name.
PRESENT = frozenset({"invite", "join", "knock"})


class SeenRooms:
    def __init__(self, api: ModuleApi) -> None:
        self._api = api

    @property
    def _store(self) -> DataStore:
        return self._api._hs.get_datastores().main

    async def state(
        self, user_id: str, room_id: str, wanted: Iterable[tuple[str, str | None]]
    ) -> State:
        """The room's state now; when nobody from here is in it, the state in which the
        user's membership last changed. Always with the create event, and empty when this
        server has none for them."""
        keys = [(CREATE, ""), *wanted]
        now = await self._api.get_room_state(room_id, keys)
        if (CREATE, "") in now:
            return now
        return await self.last_state(user_id, room_id, wanted)

    async def last_state(
        self, user_id: str, room_id: str, wanted: Iterable[tuple[str, str | None]]
    ) -> State:
        """The state in which the user's membership last changed. That is all that somebody who
        is not in the room may know of it, whoever from here still is."""
        keys = [(CREATE, ""), *wanted]
        for event in await self._memberships(user_id, room_id):
            if not event.internal_metadata.is_outlier():
                states = self._api._hs.get_storage_controllers().state
                return await states.get_state_for_event(
                    event.event_id, StateFilter.from_types(keys)
                )
        return {}

    async def inviters(self, user_id: str, room_id: str) -> set[str]:
        """Everyone who invited the user to the room, whether they joined, declined, never
        answered or the invite was taken back."""
        return {
            event.sender
            for event in await self._memberships(user_id, room_id)
            if event.membership == "invite"
        }

    async def was_in(self, user_id: str, room_id: str) -> bool:
        """Whether this server knows the user as somebody who is or was in the room, or
        was invited to it."""
        return bool(await self._store.get_membership_event_ids_for_user(user_id, room_id))

    async def last_presence(self, user_id: str, room_id: str) -> EventBase | None:
        """The last membership event by which an account, of any server, was in the room or
        wanted there, whatever became of it since."""
        for event in await self._memberships(user_id, room_id):
            if event.membership in PRESENT:
                return event
        return None

    async def senders(self, event_ids: Collection[str]) -> dict[str, EventBase]:
        """Who sent each of these events, as the others in the room had them then: the
        sender's membership event at that time. Without the events that are not here."""
        events = await self._store.get_events(event_ids)
        sender_of = {
            event.event_id: event.sender
            for event in events.values()
            if not event.internal_metadata.is_outlier()
        }
        if not sender_of:
            return {}
        states = await self._api._hs.get_storage_controllers().state.get_state_for_events(
            sender_of,
            StateFilter.from_types([(MEMBER, sender) for sender in set(sender_of.values())]),
        )
        members = {
            event_id: states[event_id].get((MEMBER, sender))
            for event_id, sender in sender_of.items()
        }
        return {event_id: member for event_id, member in members.items() if member is not None}

    async def _memberships(self, user_id: str, room_id: str) -> list[EventBase]:
        """The user's membership events in the room, the newest first."""
        event_ids = await self._store.get_membership_event_ids_for_user(user_id, room_id)
        events = await self._store.get_events(event_ids)
        return sorted(
            events.values(), key=lambda e: e.internal_metadata.stream_ordering or 0, reverse=True
        )
