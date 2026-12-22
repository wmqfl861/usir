# SPDX-License-Identifier: AGPL-3.0-only
"""``community.restricted_joins``: Synapse finds the same users who may invite among fewer
member events."""

from __future__ import annotations

from typing import Any

import pytest
import synapse.module_api  # noqa: F401 - before the handlers, which import each other
from synapse.api.room_versions import RoomVersion, RoomVersions
from synapse.events import make_event_from_dict
from synapse.handlers.room_member import get_users_which_can_issue_invite

from usir_synapse.common.testing import resolve
from usir_synapse.community.restricted_joins import relevant

HS1, HS2 = "hs1.usir.test", "hs2.usir.test"
SERVICE = f"@usir-service:{HS1}"
OWNER, MUTED, NEW = f"@owner:{HS1}", f"@muted:{HS1}", f"@new:{HS1}"
MEMBERS = [f"@member{i}:{(HS1, HS2)[i % 2]}" for i in range(20)]
#: The power levels of a channel (``plan``).
CHANNEL = {"users": {OWNER: 90, MUTED: -1}, "users_default": 0, "invite": 50}


def state(
    levels: dict[str, Any] | None,
    version: RoomVersion = RoomVersions.V12,
    **create: Any,
) -> dict[tuple[str, str], Any]:
    def event(event_type: str, state_key: str, content: Any, sender: str = SERVICE) -> Any:
        fields = {
            "type": event_type,
            "state_key": state_key,
            "sender": sender,
            "content": content,
            "depth": 1,
            "origin_server_ts": 1,
            "auth_events": [],
            "prev_events": [],
            "hashes": {},
            "signatures": {},
        }
        if event_type != "m.room.create" or not version.msc4291_room_ids_as_hashes:
            fields["room_id"] = f"!room:{HS1}"
        return make_event_from_dict(fields, version)

    events = [event("m.room.create", "", {"room_version": version.identifier, **create})]
    if levels is not None:
        events.append(event("m.room.power_levels", "", levels))
    for user in (SERVICE, OWNER, MUTED, *MEMBERS):
        events.append(event("m.room.member", user, {"membership": "join"}, user))
    events.append(event("m.room.member", NEW, {"membership": "leave"}, NEW))
    return {(e.type, e.state_key): e for e in events}


def reduced(events: dict[tuple[str, str], Any], *also: str) -> dict[tuple[str, str], Any]:
    ids = {key: f"${i}" for i, key in enumerate(events)}
    by_id = {ids[key]: event for key, event in events.items()}

    async def get_event(event_id: str) -> Any:
        return by_id[event_id]

    left = resolve(relevant(ids, get_event, *also))
    return {key: by_id[event_id] for key, event_id in left.items()}


@pytest.mark.parametrize(
    ("levels", "create"),
    [
        (CHANNEL, {}),
        (CHANNEL, {"additional_creators": [MEMBERS[3], MEMBERS[4]]}),
        ({**CHANNEL, "users": {OWNER: 90, MEMBERS[5]: 50, MEMBERS[6]: 49}}, {}),
        ({"users": {OWNER: 90}, "invite": 50}, {}),  # users_default is 0 when absent
    ],
)
def test_the_users_who_may_invite_are_found_among_few(
    levels: dict[str, Any], create: dict[str, Any]
) -> None:
    whole = state(levels, **create)
    few = reduced(whole)
    users = get_users_which_can_issue_invite(few)
    assert set(users) == set(get_users_which_can_issue_invite(whole))
    assert SERVICE in users and OWNER in users
    assert sum(key[0] == "m.room.member" for key in few) <= 5
    # Whatever else Synapse looks at is still there, and so is who joins.
    assert {key for key in whole if key[0] != "m.room.member"} <= set(few)
    assert ("m.room.member", NEW) in reduced(whole, NEW)


@pytest.mark.parametrize(
    ("levels", "version", "create"),
    [
        ({"users": {OWNER: 90}, "users_default": 50, "invite": 50}, RoomVersions.V12, {}),
        ({"users": {OWNER: 90}}, RoomVersions.V12, {}),  # inviting takes 0 when absent
        (None, RoomVersions.V12, {}),
        ({**CHANNEL, "invite": "50"}, RoomVersions.V8, {}),  # strings were fine up to 9
        (CHANNEL, RoomVersions.V8, {"additional_creators": 7}),  # means nothing up to 11
    ],
)
def test_the_state_stays_whole_where_any_member_may_count(
    levels: dict[str, Any] | None, version: RoomVersion, create: dict[str, Any]
) -> None:
    whole = state(levels, version, **create)
    assert reduced(whole) == whole
