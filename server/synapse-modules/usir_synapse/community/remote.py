# SPDX-License-Identifier: AGPL-3.0-only
"""Rooms of communities that live on other servers, as this server sees them.

This server runs no reconciler for them and has no records of its own, so it goes by
what only the community's server can have written: the creator of the room (its
service account) and, for a channel, the ``org.usir.channel`` marker that the same
account wrote. Nobody else can write the marker (the channel's power levels give it
to the service account alone), so a member cannot move a channel into another kind.

- A space: created as ``m.space`` by an account of another server and holding the
  community settings (``org.usir.community``).
- A channel: holding ``org.usir.channel`` written by the room's creator.

Registered as the remote classifier (``common.rooms``): only
``classify(room_id, remote=True)`` asks it, which ``retention`` and ``media`` do. Plain
``classify`` keeps answering for this server's own communities only.

Another server can of course make up rooms that look like this; what the answer
decides (how long this server keeps the messages of a room its users are in, which
category the files posted there count in) is no more than any server in a federation
can make another one store.

Answers are kept for ``KNOWN_MS`` and ``UNKNOWN_MS``: a room becomes known when one of
this server's users joins it, and is unknown again once none of them is in it, since
Synapse then drops the room's current state (``retention`` writes down what it needs
before), or once its copy here is deleted.
"""

from __future__ import annotations

from collections import OrderedDict
from collections.abc import Callable, Iterable, Mapping
from typing import Any, Protocol

from usir_synapse.common.rooms import RoomClass, RoomKind
from usir_synapse.community import events as ev

CREATE = "m.room.create"
SPACE_TYPE = "m.space"
KNOWN_MS = 600_000
UNKNOWN_MS = 30_000
CACHE_SIZE = 100_000
_KINDS = {"chat": RoomKind.CHAT, "announcement": RoomKind.ANNOUNCEMENT, "files": RoomKind.FILES}


class _Api(Protocol):
    async def get_room_state(
        self, room_id: str, event_filter: Iterable[tuple[str, str | None]] | None = None
    ) -> Mapping[tuple[str, str], Any]: ...


def server_of(user_id: str) -> str:
    return user_id.split(":", 1)[1] if ":" in user_id else ""


def classify_copy(
    room_id: str, state: Mapping[tuple[str, str], Any], server_name: str
) -> RoomClass | None:
    """What the room of a community on another server is, from the room's state here;
    None for this server's own rooms and for everything else."""
    create = state.get((CREATE, ""))
    if create is None:
        return None  # not a room this server is (or was) in
    creator = str(create.sender)
    if server_of(creator) == server_name:
        return None  # this server's own rooms are the reconciler's to answer
    if create.content.get("type") == SPACE_TYPE:
        if (ev.SETTINGS, "") not in state:
            return None
        return RoomClass(RoomKind.SPACE, space_id=room_id)
    marker = state.get((ev.CHANNEL, ""))
    if marker is None or marker.sender != creator:
        return None
    try:
        parsed = ev.parse_channel_marker(marker.content)
    except ev.InvalidContent:
        return None
    return RoomClass(_KINDS[parsed.kind], space_id=parsed.space_id, channel_key=parsed.key)


class RemoteRooms:
    def __init__(self, api: _Api, server_name: str, clock_ms: Callable[[], int]) -> None:
        self._api = api
        self._server = server_name
        self._clock_ms = clock_ms
        #: Room ID -> (valid until, answer).
        self._answers: OrderedDict[str, tuple[int, RoomClass | None]] = OrderedDict()

    async def classify(self, room_id: str) -> RoomClass | None:
        now = self._clock_ms()
        cached = self._answers.get(room_id)
        if cached is not None and cached[0] > now:
            return cached[1]
        answer = await self._look(room_id)
        self._answers[room_id] = (now + (KNOWN_MS if answer else UNKNOWN_MS), answer)
        self._answers.move_to_end(room_id)
        while len(self._answers) > CACHE_SIZE:
            self._answers.popitem(last=False)
        return answer

    def forget(self, room_id: str) -> None:
        self._answers.pop(room_id, None)

    async def _look(self, room_id: str) -> RoomClass | None:
        state = await self._api.get_room_state(
            room_id, [(CREATE, ""), (ev.SETTINGS, ""), (ev.CHANNEL, "")]
        )
        return classify_copy(room_id, state, self._server)
