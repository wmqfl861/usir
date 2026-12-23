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

from synapse.module_api import ModuleApi, UserID
from synapse.module_api.errors import SynapseError
from synapse.types import create_requester
from synapse.types.state import StateFilter as SynapseStateFilter

from usir_synapse.common.deletion import delete_room

logger = logging.getLogger(__name__)

StateFilter = Iterable[tuple[str, str | None]]

#: How many changes of a member's name and picture are looked back over (``Rooms.entered``):
#: a server can send as many of them as it likes.
MAX_NAMES = 200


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
    )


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


def _failed(what: str, e: Exception) -> ActionFailed:
    if isinstance(e, SynapseError):
        retry = getattr(e, "retry_after_ms", None)
        return ActionFailed(what, e.code, e.errcode, int(retry) if retry is not None else None)
    return ActionFailed(what, None, type(e).__name__, None)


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
            room_id, SynapseStateFilter.from_types([("m.room.member", None)])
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
