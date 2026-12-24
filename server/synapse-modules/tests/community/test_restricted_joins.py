# SPDX-License-Identifier: AGPL-3.0-only
"""``community.restricted_joins``: who stands for a join is whoever created the room, and
otherwise Synapse finds the same users who may invite among fewer member events."""

from __future__ import annotations

from types import SimpleNamespace
from typing import Any

import pytest
import synapse.module_api  # noqa: F401 - before the handlers, which import each other
from synapse.api.room_versions import RoomVersion, RoomVersions
from synapse.events import make_event_from_dict
from synapse.handlers.room_member import get_users_which_can_issue_invite

from usir_synapse.common.testing import resolve
from usir_synapse.community.restricted_joins import install, relevant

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


def stands_for(whole: dict[tuple[str, str], Any], *, on: str = HS1) -> tuple[str, int]:
    """Who stands for a join, by what a server puts in the place of Synapse's choice, and
    among how many events Synapse chose, if it did."""
    ids = {key: f"${i}" for i, key in enumerate(whole)}
    by_id = {ids[key]: event for key, event in whole.items()}
    searched = 0

    async def get_event(event_id: str) -> Any:
        return by_id[event_id]

    async def who_could_invite(room_id: str, state_ids: dict[tuple[str, str], str]) -> str:
        nonlocal searched
        searched = len(state_ids)
        return "whom Synapse finds"

    auth = SimpleNamespace(get_user_which_could_invite=who_could_invite)
    hs = SimpleNamespace(
        get_datastores=lambda: SimpleNamespace(main=SimpleNamespace(get_event=get_event)),
        get_room_member_handler=lambda: SimpleNamespace(_should_perform_remote_join=None),
        get_event_auth_handler=lambda: auth,
        is_mine_id=lambda user_id: user_id.endswith(f":{on}"),
    )
    install(SimpleNamespace(_hs=hs))
    return resolve(auth.get_user_which_could_invite(f"!room:{HS1}", ids)), searched


def test_the_account_that_created_the_channel_stands_for_a_join() -> None:
    """Its power never goes away; that of the owner and the admins may."""
    assert stands_for(state(CHANNEL)) == (SERVICE, 0)


@pytest.mark.parametrize(
    "case", ["of another server", "gone", "never there", "an older room", "no room"]
)
def test_otherwise_it_is_whom_synapse_finds(case: str) -> None:
    version = RoomVersions.V11 if case == "an older room" else RoomVersions.V12
    whole = state(CHANNEL, version)
    here = ("m.room.member", SERVICE)
    if case == "gone":
        whole[here] = SimpleNamespace(membership="leave")
    elif case == "never there":
        del whole[here]
    elif case == "no room":
        del whole["m.room.create", ""]
    who, searched = stands_for(whole, on=HS2 if case == "of another server" else HS1)
    assert who == "whom Synapse finds"
    # Still among few of the members.
    assert 0 < searched <= (len(whole) if case == "no room" else 5)
