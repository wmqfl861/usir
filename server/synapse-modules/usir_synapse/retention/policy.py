# SPDX-License-Identifier: AGPL-3.0-only
"""How long this server keeps the messages of a room (pure functions, no I/O).

The rule of the technical design page, by the kind of the room (``common.rooms``):

- DM rooms: the operator's DM retention (``retention.dm_days``, 3 days by default).
- Chat channels: the community's own retention, tightened to this server's range: the
  shorter of the days in the channel's ``m.room.retention`` (written by the room's
  creator, the service account of the community's server) and
  ``community.retention_max_days``. A channel without that event yet counts with
  ``community.retention_default_days``.
- Announcements, group files and the space: not purged; they go when the community is
  dissolved (``copies``).
- Any other room: ``retention.other_days``. By the baseline this server's users cannot
  enter such rooms; DM rooms count here until the DM package classifies them, and so
  do copies that no user of this server is in any more, as Synapse dropped their state.

``m.room.retention`` holds milliseconds of real days (C4). The module counts in days of
``retention.day_ms``, which only tests shorten, to compress time.
"""

from __future__ import annotations

from collections.abc import Mapping
from dataclasses import dataclass
from typing import Any, Protocol

from usir_synapse.common.rooms import RoomKind

#: A real day: the unit of ``m.room.retention`` and of the community's retention_days.
DAY_MS = 86_400_000
RETENTION = "m.room.retention"
CREATE = "m.room.create"
#: Kinds whose messages are never purged by time.
KEPT = frozenset({RoomKind.ANNOUNCEMENT, RoomKind.FILES, RoomKind.SPACE})
COMMUNITY_KINDS = frozenset({RoomKind.SPACE, RoomKind.CHAT, RoomKind.ANNOUNCEMENT, RoomKind.FILES})


class _StateEvent(Protocol):
    sender: str
    content: Mapping[str, Any]


@dataclass(frozen=True)
class Days:
    """This server's settings, read from the tunables when they are used."""

    dm: int
    other: int
    community_default: int
    community_max: int
    #: Length of one day in milliseconds; DAY_MS except in tests.
    day_ms: int = DAY_MS


def keep_ms(kind: RoomKind, community_days: int | None, days: Days) -> int | None:
    """How long messages of a room of this kind stay here; None: not purged by time.

    ``community_days`` is the community's retention for a chat channel, None when the
    channel does not state one (yet)."""
    if kind in KEPT:
        return None
    if kind is RoomKind.DM:
        return days.dm * days.day_ms
    if kind is RoomKind.CHAT:
        wanted = community_days if community_days is not None else days.community_default
        return max(1, min(wanted, days.community_max)) * days.day_ms
    return days.other * days.day_ms


def community_days(state: Mapping[tuple[str, str], _StateEvent]) -> int | None:
    """The retention a channel states: its ``m.room.retention``, if the room's creator
    wrote it and it holds whole days. Anyone else's event is not the community's."""
    create = state.get((CREATE, ""))
    event = state.get((RETENTION, ""))
    if create is None or event is None or event.sender != create.sender:
        return None
    lifetime = event.content.get("max_lifetime")
    if isinstance(lifetime, bool) or not isinstance(lifetime, int) or lifetime < DAY_MS:
        return None
    return lifetime // DAY_MS
