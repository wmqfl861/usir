# SPDX-License-Identifier: AGPL-3.0-only
"""Which kind a room is: a DM, a community's space or one of its channels, or neither.

The answer never comes from markers a room writes about itself (``org.usir.dm``,
``org.usir.channel``): ``dm`` decides from the DM template, ``community`` from the
creator (the service account) and the reconciler's record of the space. Each registers
its classifier here during set-up; ``retention``, ``media`` and ``governance`` ask.

``classify`` answers for this server's own communities only: closing a community and
listing it rely on that. DMs are DMs wherever they were created: ``dm`` answers for
both from the room's state. This server also holds copies of other servers' community
rooms that its members joined. A classifier registered with ``remote=True`` answers for
those, and only ``classify(room_id, remote=True)`` asks it, after the others found
nothing: ``retention`` and ``media`` treat a copy by its kind (an announcement is not
purged by time, a file posted in a chat channel expires with the channel's messages).
"""

from __future__ import annotations

import enum
import logging
from collections.abc import Awaitable, Callable
from dataclasses import dataclass

logger = logging.getLogger(__name__)


class RoomKind(enum.StrEnum):
    DM = "dm"
    SPACE = "space"
    CHAT = "chat"
    ANNOUNCEMENT = "announcement"
    FILES = "files"
    NONE = "none"


CHANNEL_KINDS = frozenset({RoomKind.CHAT, RoomKind.ANNOUNCEMENT, RoomKind.FILES})


@dataclass(frozen=True)
class RoomClass:
    kind: RoomKind
    #: For the space and its channels: the space's room ID.
    space_id: str | None = None
    #: For channels: the channel key from org.usir.community.channels.
    channel_key: str | None = None

    def __post_init__(self) -> None:
        in_community = self.kind is RoomKind.SPACE or self.kind in CHANNEL_KINDS
        if in_community != (self.space_id is not None):
            raise ValueError("space_id is set exactly for a space and its channels")
        if (self.kind in CHANNEL_KINDS) != (self.channel_key is not None):
            raise ValueError("channel_key is set exactly for channels")

    @property
    def is_channel(self) -> bool:
        return self.kind in CHANNEL_KINDS


NOT_OURS = RoomClass(RoomKind.NONE)
#: A classifier answers for the rooms it knows and returns None for the others.
Classifier = Callable[[str], Awaitable[RoomClass | None]]


class RoomKinds:
    def __init__(self) -> None:
        self._classifiers: dict[str, Classifier] = {}
        #: Classifiers of this server's copies of other servers' rooms.
        self._remote: dict[str, Classifier] = {}

    def register(self, owner: str, classifier: Classifier, *, remote: bool = False) -> None:
        """``remote``: the classifier answers for copies of other servers' rooms."""
        classifiers = self._remote if remote else self._classifiers
        if owner in classifiers:
            which = "remote room classifier" if remote else "room classifier"
            raise RuntimeError(f"{owner} registered a {which} twice")
        classifiers[owner] = classifier

    async def classify(self, room_id: str, *, remote: bool = False) -> RoomClass:
        """Ask every classifier. Two different answers for one room are a bug: neither wins.

        With ``remote``, a room that none of them knows goes to the classifiers of other
        servers' rooms, by the same rule."""
        answer = await self._ask(self._classifiers, room_id)
        if answer is None and remote:
            answer = await self._ask(self._remote, room_id)
        return answer if answer is not None else NOT_OURS

    async def _ask(self, classifiers: dict[str, Classifier], room_id: str) -> RoomClass | None:
        answers = {}
        for owner, classifier in classifiers.items():
            answer = await classifier(room_id)
            if answer is not None:
                answers[owner] = answer
        if len(set(answers.values())) > 1:
            logger.error("room classifiers disagree about %s: %s", room_id, sorted(answers))
            return NOT_OURS
        return next(iter(answers.values()), None)
