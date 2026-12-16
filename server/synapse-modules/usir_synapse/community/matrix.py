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

from synapse.module_api import ModuleApi
from synapse.module_api.errors import SynapseError

logger = logging.getLogger(__name__)

StateFilter = Iterable[tuple[str, str | None]]


@dataclass(frozen=True)
class StateEvent:
    event_id: str
    type: str
    state_key: str
    sender: str
    content: Mapping[str, Any]
    origin_server_ts: int
    depth: int

    @property
    def membership(self) -> str | None:
        value = self.content.get("membership")
        return value if isinstance(value, str) else None


def state_event(event: Any) -> StateEvent:
    """A ``StateEvent`` from a Synapse event (``EventBase``)."""
    return StateEvent(
        event_id=event.event_id,
        type=event.type,
        state_key=event.get_state_key() or "",
        sender=event.sender,
        content=event.content,
        origin_server_ts=int(event.origin_server_ts),
        depth=int(event.depth),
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

    async def delete_room(self, room_id: str) -> None: ...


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
        try:
            event = await self._api.update_room_membership(
                sender, target, room_id, action, dict(content)
            )
        except Exception as e:
            raise _failed(action, e) from e
        return str(event.event_id)

    async def create_room(self, creator: str, config: Mapping[str, Any]) -> str:
        try:
            room_id, _ = await self._api.create_room(creator, dict(config), ratelimit=False)
        except Exception as e:
            raise _failed("create room", e) from e
        return room_id

    async def delete_room(self, room_id: str) -> None:
        await self._api.delete_room(room_id)
