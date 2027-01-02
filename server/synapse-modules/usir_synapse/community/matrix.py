# SPDX-License-Identifier: AGPL-3.0-only
"""The rooms as the reconciler sees them, on top of Synapse's ``ModuleApi``.

Everything the community package does to rooms goes through ``Rooms``, so that the
unit tests can put a simulated server behind it. Events come back as ``StateEvent``:
plain values, detached from Synapse's event objects.
"""

from __future__ import annotations

import logging
from collections.abc import Iterable, Mapping
from dataclasses import dataclass
from typing import Any, Protocol

from synapse.api.constants import Direction
from synapse.handlers.worker_lock import NEW_EVENT_DURING_PURGE_LOCK_NAME
from synapse.module_api import ModuleApi, UserID
from synapse.module_api.errors import SynapseError
from synapse.types import RoomStreamToken, create_requester
from synapse.types.state import StateFilter as SynapseStateFilter

from usir_synapse.common.deletion import delete_room
from usir_synapse.community import together
from usir_synapse.community.plan import MEMBER, REDACTION

logger = logging.getLogger(__name__)

StateFilter = Iterable[tuple[str, str | None]]

#: How many changes of a member's name and picture are looked back over (``Rooms.entered``):
#: a server can send as many of them as it likes.
MAX_NAMES = 200
#: Synapse stores at most this many events of a room at once.
BATCH = 100
#: An event that only joins the ends of a room's history. No app is shown one.
JOINT = "org.matrix.dummy_event"
#: An event follows at most this many others.
MAX_FOLLOWED = 10


@dataclass(frozen=True)
class StateEvent:
    event_id: str
    type: str
    state_key: str
    sender: str
    content: Mapping[str, Any]
    origin_server_ts: int
    depth: int
    #: Where this server stored the event, in the order of all its events.
    stored: int = 0
    #: The state event it replaced, if any.
    replaced: str | None = None
    #: This server did not accept it when it came.
    refused: bool = False

    @property
    def membership(self) -> str | None:
        value = self.content.get("membership")
        return value if isinstance(value, str) else None


def state_event(event: Any) -> StateEvent:
    """A ``StateEvent`` from a Synapse event (``EventBase``)."""
    replaced = event.unsigned.get("replaces_state")
    return StateEvent(
        event_id=event.event_id,
        type=event.type,
        state_key=event.get_state_key() or "",
        sender=event.sender,
        content=event.content,
        origin_server_ts=int(event.origin_server_ts),
        depth=int(event.depth),
        stored=int(event.internal_metadata.stream_ordering or 0),
        replaced=replaced if isinstance(replaced, str) else None,
        refused=event.internal_metadata.is_soft_failed(),
    )


@dataclass(frozen=True)
class StateChange:
    """What a room's state says for one type and state key, since some event was stored."""

    #: Where this server stored that event, or the first of several that it stored at once.
    stored: int
    type: str
    state_key: str
    #: The state event that holds since then, or that nothing does.
    event_id: str | None
    #: The one that held before.
    before: str | None


def plain(value: Any) -> Any:
    """Event content as plain dicts and lists, for comparisons with targets."""
    if isinstance(value, Mapping):
        return {str(k): plain(v) for k, v in value.items()}
    if isinstance(value, list | tuple):
        return [plain(v) for v in value]
    return value


class ActionFailed(Exception):
    """A room action Synapse refused or could not finish."""

    def __init__(
        self, what: str, code: int | None, errcode: str | None, retry_after_ms: int | None
    ) -> None:
        super().__init__(f"{what}: {code} {errcode or ''}".strip())
        self.code = code
        self.errcode = errcode
        #: Rate limited: try again after this long.
        self.retry_after_ms = retry_after_ms


class Rooms(Protocol):
    server_name: str

    def is_mine(self, user_id: str) -> bool: ...

    async def state(
        self, room_id: str, event_filter: StateFilter | None = None
    ) -> dict[tuple[str, str], StateEvent]:
        """Current state; with a filter only those ``(type, state_key or None)``."""

    async def member_count(self, space_id: str) -> int:
        """How many are in a community of this server. The service account, which is in
        every space, does not count."""

    async def joined_users(self, room_id: str) -> frozenset[str]:
        """Everyone joined to the room, the service account included."""

    async def rooms_of(self, user_id: str) -> frozenset[str]:
        """The rooms that a user of this server is joined to."""

    async def members(self, room_id: str, *, without: frozenset[str]) -> dict[str, StateEvent]:
        """The member events of the room by user, except those of ``without``: telling who
        is there takes far less than reading thousands of events."""

    async def send_state(
        self, sender: str, room_id: str, event_type: str, state_key: str, content: Mapping[str, Any]
    ) -> str:
        """Send a state event; returns its event ID (or the identical current one's)."""

    async def set_membership(
        self,
        sender: str,
        target: str,
        room_id: str,
        action: str,
        content: Mapping[str, Any],
    ) -> str:
        """``action``: join, invite, leave, kick, ban or unban. Returns the event ID."""

    async def join_together(
        self, sender: str, room_id: str, joins: Mapping[str, Mapping[str, Any]]
    ) -> bool:
        """Let several users of this server into a channel at once, which ``sender`` created.
        ``joins`` says for each what their join is to say; that they are in the space is for the
        caller to know. Whoever may not join, or is invited, banned or in there already, is left
        out. False if it cannot be done just now: once one more event was written there, it
        can."""

    async def redact(self, sender: str, room_id: str, event_id: str) -> None:
        """Have every server in the room forget what an event said."""

    async def read_next_again(self, room_id: str, event_id: str) -> None:
        """An event was redacted. If it changed a member, Synapse still has what it said in
        memory, with the event that replaced it (``prev_content``): have it read that one
        from the database."""

    async def forget_knocks(self, room_id: str, user_id: str) -> None:
        """Erase what a user of this server said with earlier knocks on a room that this
        server was not in: from the database of this server, at once."""

    async def create_room(self, creator: str, config: Mapping[str, Any]) -> str: ...

    async def delete_room(self, room_id: str) -> None:
        """Delete the room with everything in it, members included: this server then tells
        nobody anything about it any more."""

    async def send_to_device(
        self, sender: str, user_id: str, event_type: str, content: Mapping[str, Any]
    ) -> None:
        """An unencrypted to-device message to every device of ``user_id``, who may be
        on another server and need not share a room with ``sender``."""

    async def entered(self, member: StateEvent) -> StateEvent:
        """The join with which someone who is in a room came in. Each change of their name or
        picture there is another join event, which replaces the one before."""

    async def servers_in(self, room_id: str) -> set[str]:
        """The servers with someone joined to the room."""

    def wake(self, server_name: str) -> None:
        """Have Synapse check in the background whether another server missed events of
        this one, and send it those (``Reconciler._wake`` says what for)."""

    async def send_again(self, server_name: str, event_id: str) -> None:
        """Have Synapse send an event to one server in the room, which may have it already."""

    # What ``merges`` needs. A place is one in the order in which this server stores events.

    def last_stored(self) -> int:
        """The place of the last event."""

    def may_have_changed(self, room_id: str, place: int) -> bool:
        """Whether the room's state may have changed after that place; asks no database."""

    async def changes(self, room_id: str, place: int) -> list[StateChange]:
        """How the room's state changed after that place, up to what is read of it now."""

    async def events(self, event_ids: Iterable[str]) -> dict[str, StateEvent]:
        """These state events, as far as this server has them, by their IDs."""

    async def ends(self, room_id: str, place: int) -> list[str]:
        """The events that nothing followed before that place was taken, the latest first:
        what the next event was to follow."""

    async def stray(self, room_id: str, place: int, ends: Iterable[str]) -> str | None:
        """The first event from that place on that follows others than these ends and what was
        stored since, or else the one among those that this server had refused."""

    async def state_ids(
        self, room_id: str, after: str | None = None
    ) -> Mapping[tuple[str, str], str]:
        """The IDs of the events that made up the room's state after that event, or that do
        now."""

    async def allowed_by_one(
        self, room_id: str, one: Iterable[str], other: Iterable[str]
    ) -> set[str]:
        """The IDs of the events that only one of two states of the room comes from: those in
        it, what allowed them when they were written, what allowed that, and so on."""

    async def follow(
        self,
        sender: str,
        room_id: str,
        event_type: str,
        state_key: str | None,
        content: Mapping[str, Any],
        ends: Iterable[str] | None,
        allowed_by: Iterable[str] | None = None,
    ) -> StateEvent:
        """Write an event that follows these, or else whatever is the latest. It is allowed by
        the state of the room at that point, or by these events (levels, join rule, member)."""


def _failed(what: str, e: Exception) -> ActionFailed:
    if isinstance(e, SynapseError):
        retry = getattr(e, "retry_after_ms", None)
        return ActionFailed(what, e.code, e.errcode, int(retry) if retry is not None else None)
    return ActionFailed(what, None, type(e).__name__, None)


async def join_ends(rooms: Rooms, sender: str, room_id: str, ends: list[str]) -> str:
    """The event that follows all of these: one that is added for that (``JOINT``), or the only
    one there is."""
    while len(ends) > 1:
        first, ends = ends[:MAX_FOLLOWED], ends[MAX_FOLLOWED:]
        joint = await rooms.follow(sender, room_id, JOINT, None, {}, first)
        ends = [joint.event_id, *ends]
    return ends[0]


class ModuleRooms:
    """``Rooms`` on a real Synapse."""

    def __init__(self, api: ModuleApi) -> None:
        self._api = api
        self.server_name = api.server_name
        # Membership changes of the reconciler follow from an action that Synapse
        # already allowed and rate limited when someone made it: an admin's kick, a
        # member's join of the space. Counted again against the sender's own limits
        # (rc_message, rc_joins, rc_invites), a new member of 30 channels would wait
        # minutes for the joins. ModuleApi.update_room_membership cannot say so, so
        # these go to the member handler under it, without rate limits, as Synapse's
        # own automatic joins do. Pinned to Synapse 1.167; tests/community runs it on
        # the real server with tight join limits.
        hs = getattr(api, "_hs", None)
        self._members = hs.get_room_member_handler() if hs is not None else None
        if self._members is None:
            logger.warning("no room member handler: membership changes are rate limited")
        # The module API cannot send to-device messages either: Synapse's own handler of
        # PUT /sendToDevice, pinned to Synapse 1.167 like the member handler. It queues
        # a message for another server in the federation outbox, which Synapse keeps
        # retrying until that server takes it.
        self._devices = hs.get_device_message_handler() if hs is not None else None
        # Nor does it tell who, how many or which servers are in a room without reading its
        # member events, or reach the federation sender.
        self._hs = hs

    def is_mine(self, user_id: str) -> bool:
        return bool(self._api.is_mine(user_id))

    async def state(
        self, room_id: str, event_filter: StateFilter | None = None
    ) -> dict[tuple[str, str], StateEvent]:
        types = list(event_filter) if event_filter is not None else None
        events = await self._api.get_room_state(room_id, types)
        return {key: state_event(event) for key, event in events.items()}

    async def send_state(
        self, sender: str, room_id: str, event_type: str, state_key: str, content: Mapping[str, Any]
    ) -> str:
        try:
            event = await self._api.create_and_send_event_into_room(
                {
                    "type": event_type,
                    "room_id": room_id,
                    "sender": sender,
                    "state_key": state_key,
                    "content": dict(content),
                }
            )
        except Exception as e:
            raise _failed(f"send {event_type}", e) from e
        return str(event.event_id)

    async def set_membership(
        self,
        sender: str,
        target: str,
        room_id: str,
        action: str,
        content: Mapping[str, Any],
    ) -> str:
        # Without a display name or avatar, Synapse adds the profile itself. For someone it
        # invites from another server it would have to ask that server, and lets nobody else
        # join or leave the room until it has an answer: they are said to have none instead.
        named = action == "invite" and not self.is_mine(target)
        body = {k: v for k, v in content.items() if v is not None or named}
        try:
            if self._members is None:  # a test double of ModuleApi
                event = await self._api.update_room_membership(
                    sender, target, room_id, action, body
                )
                return str(event.event_id)
            event_id, _ = await self._members.update_membership(
                requester=create_requester(sender),
                target=UserID.from_string(target),
                room_id=room_id,
                action=action,
                content=body,
                ratelimit=False,
            )
        except Exception as e:
            raise _failed(action, e) from e
        return str(event_id)

    async def join_together(
        self, sender: str, room_id: str, joins: Mapping[str, Mapping[str, Any]]
    ) -> bool:
        if self._members is None:  # a test double of ModuleApi
            return False
        try:
            return await together.join(self._hs, sender, room_id, joins)
        except Exception as e:
            raise _failed("join together", e) from e

    async def redact(self, sender: str, room_id: str, event_id: str) -> None:
        event = {"type": REDACTION, "room_id": room_id, "sender": sender}
        try:
            await self._api.create_and_send_event_into_room(
                {**event, "content": {"redacts": event_id}}
            )
        except Exception as e:
            raise _failed("redact", e) from e

    async def read_next_again(self, room_id: str, event_id: str) -> None:
        store = self._hs.get_datastores().main
        redacted = await store.get_event(event_id, allow_none=True)
        if redacted is None or redacted.type != MEMBER:
            return
        key = (MEMBER, redacted.state_key)
        states = self._hs.get_storage_controllers().state
        ids = await states.get_current_state_ids(room_id, SynapseStateFilter.from_types([key]))
        later = ids.get(key)
        for _ in range(MAX_NAMES):
            event = await store.get_event(later, allow_none=True) if later is not None else None
            if event is None:
                return
            replaced = event.unsigned.get("replaces_state")
            if replaced == event_id:
                store._invalidate_local_get_event_cache(later)
                return
            later = replaced

    async def forget_knocks(self, room_id: str, user_id: str) -> None:
        store = self._hs.get_datastores().main
        ids = await store.get_membership_event_ids_for_user(user_id, room_id)
        _, now = await store.get_local_current_membership_for_user_in_room(user_id, room_id)
        for event in (await store.get_events(ids - {now})).values():
            if (
                event.membership == "knock"
                and event.content.get("reason")
                and event.internal_metadata.is_outlier()
            ):
                await store.expire_event(event.event_id)

    async def create_room(self, creator: str, config: Mapping[str, Any]) -> str:
        try:
            room_id, _ = await self._api.create_room(creator, dict(config), ratelimit=False)
        except Exception as e:
            raise _failed("create room", e) from e
        return room_id

    async def delete_room(self, room_id: str) -> None:
        try:
            await delete_room(self._api, room_id)
        except Exception as e:
            raise _failed("delete room", e) from e

    async def send_to_device(
        self, sender: str, user_id: str, event_type: str, content: Mapping[str, Any]
    ) -> None:
        if self._devices is None:
            raise ActionFailed(f"send {event_type}", None, "no device message handler", None)
        try:
            await self._devices.send_device_message(
                create_requester(sender), event_type, {user_id: {"*": plain(content)}}
            )
        except Exception as e:
            raise _failed(f"send {event_type}", e) from e

    async def member_count(self, space_id: str) -> int:
        store = self._hs.get_datastores().main
        return int(await store.get_number_joined_users_in_room(space_id)) - 1

    async def joined_users(self, room_id: str) -> frozenset[str]:
        return frozenset(await self._hs.get_datastores().main.get_users_in_room(room_id))

    async def rooms_of(self, user_id: str) -> frozenset[str]:
        return frozenset(await self._hs.get_datastores().main.get_rooms_for_user(user_id))

    async def members(self, room_id: str, *, without: frozenset[str]) -> dict[str, StateEvent]:
        ids = await self._hs.get_storage_controllers().state.get_current_state_ids(
            room_id, SynapseStateFilter.from_types([(MEMBER, None)])
        )
        wanted = [event_id for (_, user), event_id in ids.items() if user not in without]
        events = await self._hs.get_datastores().main.get_events(wanted)
        return {str(event.state_key): state_event(event) for event in events.values()}

    async def entered(self, member: StateEvent) -> StateEvent:
        store = self._hs.get_datastores().main
        for _ in range(MAX_NAMES):
            if member.replaced is None:
                break
            before = await store.get_event(member.replaced, allow_none=True)
            if before is None or before.content.get("membership") != "join":
                break
            member = state_event(before)
        return member

    async def servers_in(self, room_id: str) -> set[str]:
        if self._hs is None:
            return set()
        state = self._hs.get_storage_controllers().state
        return set(await state.get_current_hosts_in_room(room_id))

    def wake(self, server_name: str) -> None:
        if self._hs is not None:
            self._hs.get_federation_sender().wake_destination(server_name)

    async def send_again(self, server_name: str, event_id: str) -> None:
        if self._hs is not None:
            event = await self._hs.get_datastores().main.get_event(event_id)
            await self._hs.get_federation_sender()._send_pdu(event, [server_name])

    # ``merges``: the module API tells what a room's state is, not how it came to be. Synapse
    # keeps that for the sync of the apps. Pinned to Synapse 1.167 like the rest;
    # tests/community/test_synapse_merges.py runs it on the real server.

    def last_stored(self) -> int:
        return int(self._hs.get_datastores().main.get_room_max_stream_ordering())

    def may_have_changed(self, room_id: str, place: int) -> bool:
        store = self._hs.get_datastores().main
        return bool(store._curr_state_delta_stream_cache.has_entity_changed(room_id, place))

    async def changes(self, room_id: str, place: int) -> list[StateChange]:
        # Straight from the table: what tells Synapse that there is something new in it is
        # a moment behind the state itself.
        store = self._hs.get_datastores().main
        changes = await store.db_pool.runInteraction(
            "usir_community_changes",
            store.get_current_state_deltas_for_room_txn,
            room_id,
            from_token=RoomStreamToken(stream=place),
            to_token=None,
        )
        return [
            StateChange(c.stream_id, c.event_type, c.state_key, c.event_id, c.prev_event_id)
            for c in changes
        ]

    async def events(self, event_ids: Iterable[str]) -> dict[str, StateEvent]:
        found = await self._hs.get_datastores().main.get_events(list(event_ids))
        return {event_id: state_event(event) for event_id, event in found.items()}

    async def ends(self, room_id: str, place: int) -> list[str]:
        # Synapse has a table of them, but of the last month only: a space can be quiet for
        # longer than that.
        store = self._hs.get_datastores().main
        at, more = RoomStreamToken(stream=place - 1), True
        while more:
            found, at, more = await store.paginate_room_events_by_stream_ordering(
                room_id=room_id,
                from_key=at,
                to_key=RoomStreamToken(stream=0),
                direction=Direction.BACKWARDS,
                limit=BATCH,
            )
            kept = [event for event in found if not event.internal_metadata.is_soft_failed()]
            if kept:
                followed = {before for event in kept for before in event.prev_event_ids()}
                return [str(e.event_id) for e in kept if e.event_id not in followed]
        return []

    async def stray(self, room_id: str, place: int, ends: Iterable[str]) -> str | None:
        found, _, _ = await self._hs.get_datastores().main.paginate_room_events_by_stream_ordering(
            room_id=room_id,
            from_key=RoomStreamToken(stream=place - 1),
            to_key=RoomStreamToken(stream=place + BATCH),
            direction=Direction.FORWARDS,
            limit=BATCH,
        )
        known = set(ends)
        for event in found:
            strange = [before for before in event.prev_event_ids() if before not in known]
            if strange:
                refused = [e for e, was in (await self.events(strange)).items() if was.refused]
                return refused[0] if refused else str(event.event_id)
            known.add(event.event_id)
        return None

    async def state_ids(
        self, room_id: str, after: str | None = None
    ) -> Mapping[tuple[str, str], str]:
        states = self._hs.get_storage_controllers().state
        if after is None:
            return dict(await states.get_current_state_ids(room_id))
        return dict(await states.get_state_ids_for_event(after))

    async def allowed_by_one(
        self, room_id: str, one: Iterable[str], other: Iterable[str]
    ) -> set[str]:
        # What Synapse itself asks to work out the state from the two.
        store = self._hs.get_datastores().main
        return set(await store.get_auth_chain_difference(room_id, [set(one), set(other)]))

    async def follow(
        self,
        sender: str,
        room_id: str,
        event_type: str,
        state_key: str | None,
        content: Mapping[str, Any],
        ends: Iterable[str] | None,
        allowed_by: Iterable[str] | None = None,
    ) -> StateEvent:
        event = {"type": event_type, "room_id": room_id, "sender": sender, "content": dict(content)}
        if state_key is not None:
            event["state_key"] = state_key
        # The event that created the room allows everything in it, and has its ID. That is so in
        # room version 12, in which all rooms of this server's communities are made.
        allowed = None if allowed_by is None else ["$" + room_id[1:], *allowed_by]
        requester = create_requester(sender)
        handler = self._hs.get_event_creation_handler()
        locks = self._hs.get_worker_locks_handler()
        try:
            async with locks.acquire_read_write_lock(
                NEW_EVENT_DURING_PURGE_LOCK_NAME, room_id, write=False
            ):
                made, unpersisted = await handler.create_event(
                    requester,
                    event,
                    prev_event_ids=None if ends is None else list(ends),
                    auth_event_ids=allowed,
                )
                context = await unpersisted.persist(made)
                written = await handler.handle_new_client_event(
                    requester, [(made, context)], ratelimit=False, ignore_shadow_ban=True
                )
        except Exception as e:
            raise _failed(f"send {event_type}", e) from e
        return state_event(written)
