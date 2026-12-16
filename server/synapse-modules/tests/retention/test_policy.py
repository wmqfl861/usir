# SPDX-License-Identifier: AGPL-3.0-only
"""How long a room's messages stay on this server, by its kind (pure functions)."""

from __future__ import annotations

from dataclasses import dataclass
from typing import Any

import pytest

from usir_synapse.common.rooms import RoomKind
from usir_synapse.retention.policy import DAY_MS, Days, community_days, keep_ms

DAYS = Days(dm=3, other=5, community_default=90, community_max=365, day_ms=1000)
SERVICE = "@usir-service:hs1.usir.test"


@dataclass
class Event:
    sender: str
    content: dict[str, Any]


@pytest.mark.parametrize(
    ("kind", "stated", "kept_days"),
    [
        (RoomKind.SPACE, None, None),
        (RoomKind.ANNOUNCEMENT, 7, None),
        (RoomKind.FILES, None, None),
        (RoomKind.DM, None, 3),
        (RoomKind.CHAT, 30, 30),
        (RoomKind.CHAT, None, 90),  # the channel states nothing yet: the default
        (RoomKind.CHAT, 400, 365),  # tightened to this server's range
        (RoomKind.NONE, None, 5),
    ],
)
def test_keep_by_kind(kind: RoomKind, stated: int | None, kept_days: int | None) -> None:
    expected = None if kept_days is None else kept_days * 1000
    assert keep_ms(kind, stated, DAYS) == expected


def test_a_shorter_range_tightens_the_default_too() -> None:
    days = Days(dm=3, other=3, community_default=90, community_max=30)
    assert keep_ms(RoomKind.CHAT, None, days) == 30 * DAY_MS
    assert keep_ms(RoomKind.CHAT, 7, days) == 7 * DAY_MS


def retention(sender: str, content: dict[str, Any]) -> dict[tuple[str, str], Event]:
    return {
        ("m.room.create", ""): Event(SERVICE, {"room_version": "12"}),
        ("m.room.retention", ""): Event(sender, content),
    }


def test_the_days_a_channel_states() -> None:
    assert community_days(retention(SERVICE, {"max_lifetime": 7 * DAY_MS})) == 7
    assert community_days(retention(SERVICE, {"max_lifetime": 7 * DAY_MS + 5})) == 7
    # Only the room's creator speaks for the community.
    assert community_days(retention("@ann:hs1.usir.test", {"max_lifetime": DAY_MS})) is None
    for lifetime in (DAY_MS - 1, "7", True, None, 0):
        assert community_days(retention(SERVICE, {"max_lifetime": lifetime})) is None
    assert community_days({("m.room.create", ""): Event(SERVICE, {})}) is None
    assert community_days({}) is None
