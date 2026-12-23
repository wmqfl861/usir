# SPDX-License-Identifier: AGPL-3.0-only
"""Who is out of another server's community leaves its channels as well. Between two servers:
tests/e2e/wp2/test_missed_removals.py."""

from __future__ import annotations

import json
from pathlib import Path

from jsonschema import Draft202012Validator
from synapse.api.errors import SynapseError
from test_reconciler import channels
from wp2_fakes import MEMBER, FakeEvent, Server, start_server

from usir_synapse.common.testing import resolve
from usir_synapse.community import events as ev
from usir_synapse.community.departures import GRACE_MS

HS1, HS2 = "hs1.usir.test", "hs2.usir.test"
CAT, DAN = f"@cat:{HS1}", f"@dan:{HS1}"
#: The owner of the community on the other server and its service account.
OWNER, SERVICE = f"@owner:{HS2}", f"@usir-service:{HS2}"
CAUSE_SCHEMA = (
    Path(__file__).resolve().parents[4]
    / "contracts/events/community/field.org.usir.cause.schema.json"
)


def in_a_community_elsewhere(
    server: Server, *users: str, there: Server | None = None
) -> tuple[str, list[str]]:
    """The space and the channels of a community on another server that the users are in."""
    there = there or start_server(HS2)
    space_id = there.create_community("owner")
    there.settle()
    rooms = sorted(channels(there, space_id).values())
    server.api.copy_rooms(there.api, [space_id, *rooms])
    for user_id in users:
        server.api.login(user_id[1:].split(":")[0])
        for room_id in (space_id, *rooms):
            server.api.join_copy(user_id, room_id)
    server.settle()
    return space_id, rooms


def passes(server: Server, ms: int) -> None:
    """Time passes, and whatever is due then runs."""
    end = server.api.clock.now_ms + ms
    server.settle(horizon_ms=0)
    while due := [c.due_ms for c in server.api.delayed_calls if c.active() and c.due_ms <= end]:
        server.api.advance(max(0, min(due) - server.api.clock.now_ms))
    server.api.advance(end - server.api.clock.now_ms)


def rooms_of(server: Server, user_id: str) -> list[str]:
    return sorted(r for r, room in server.api.rooms.items() if user_id in room.members())


def own_leaves(server: Server) -> list[tuple[str, str]]:
    """The rooms that this server had its users leave: (user, room), in order."""
    calls = server.api.membership_calls
    return [(target, room) for sender, target, room, action in calls if action == "leave"]


def last_member_event(server: Server, room_id: str, user_id: str) -> FakeEvent:
    timeline = reversed(server.api.room(room_id).timeline)
    return next(e for e in timeline if (e.type, e.state_key) == (MEMBER, user_id))


def test_channels_that_nobody_took_them_out_of_are_left_after_a_minute() -> None:
    server = start_server()
    space_id, rooms = in_a_community_elsewhere(server, CAT)
    removal = server.api.remote(OWNER, CAT, space_id, "kick", reason="刷屏")
    server.api.remote(SERVICE, CAT, rooms[0], "kick")
    passes(server, GRACE_MS - 1)
    assert rooms_of(server, CAT) == rooms[1:]
    passes(server, 1)
    assert rooms_of(server, CAT) == []
    assert own_leaves(server) == [(CAT, room_id) for room_id in rooms[1:]]
    left = last_member_event(server, rooms[1], CAT)
    assert left.content[ev.CAUSE_FIELD] == {"v": 1, "event_id": removal.event_id}
    schema = json.loads(CAUSE_SCHEMA.read_text(encoding="utf-8"))
    schema["properties"]["v"] = {"const": 1}
    schema["properties"]["event_id"] = {"type": "string"}
    Draft202012Validator(schema).validate(left.content[ev.CAUSE_FIELD])


def test_who_left_the_community_by_themselves_is_out_of_the_channels_as_well() -> None:
    """The community's server may be down for good."""
    server = start_server()
    space_id, _ = in_a_community_elsewhere(server, CAT, DAN)
    resolve(server.api.update_room_membership(CAT, CAT, space_id, "leave"))
    passes(server, GRACE_MS)
    assert rooms_of(server, CAT) == []
    assert len(rooms_of(server, DAN)) == 4


def test_nothing_is_left_to_do_when_the_communitys_server_was_in_time() -> None:
    server = start_server()
    space_id, rooms = in_a_community_elsewhere(server, CAT)
    for room_id in (space_id, *rooms):
        server.api.remote(OWNER if room_id == space_id else SERVICE, CAT, room_id, "kick")
    passes(server, GRACE_MS)
    assert own_leaves(server) == []


def test_who_is_back_within_the_minute_stays() -> None:
    server = start_server()
    space_id, rooms = in_a_community_elsewhere(server, CAT, DAN)
    server.api.remote(OWNER, CAT, space_id, "kick")
    passes(server, GRACE_MS // 2)
    server.api.join_copy(CAT, space_id)
    passes(server, GRACE_MS)
    assert rooms_of(server, CAT) == sorted([space_id, *rooms])


def test_each_departure_has_its_minute_and_other_rooms_stay() -> None:
    server = start_server()
    elsewhere = start_server(HS2)
    first, _ = in_a_community_elsewhere(server, CAT, DAN, there=elsewhere)
    second, there = in_a_community_elsewhere(server, DAN, there=elsewhere)
    here = server.create_community("cat")
    server.settle()
    own = [here, *channels(server, here).values()]
    server.api.remote(OWNER, CAT, first, "kick")
    passes(server, GRACE_MS // 2)
    server.api.remote(OWNER, DAN, first, "ban")
    passes(server, GRACE_MS // 2)
    assert rooms_of(server, CAT) == sorted(own)
    assert len(rooms_of(server, DAN)) == 3 + 4
    passes(server, GRACE_MS // 2)
    assert rooms_of(server, DAN) == sorted([second, *there])


def test_one_channel_that_cannot_be_left_does_not_keep_the_others() -> None:
    server = start_server()
    space_id, rooms = in_a_community_elsewhere(server, CAT)
    broken = SynapseError(500, "Internal server error")
    server.api.membership_failures.append((lambda s, t, room, m: room == rooms[0], broken))
    server.api.remote(OWNER, CAT, space_id, "kick")
    passes(server, GRACE_MS)
    assert rooms_of(server, CAT) == [rooms[0]]


def test_a_member_of_this_servers_community_is_left_to_the_reconciler() -> None:
    server = start_server()
    space_id = server.create_community("owner")
    server.settle()
    rita = f"@rita:{HS2}"
    for user_id in (CAT, rita):
        if server.api.is_mine(user_id):
            server.api.login("cat")
            resolve(server.api.update_room_membership(user_id, user_id, space_id, "join"))
        else:
            server.api.remote(user_id, user_id, space_id, "join")
    server.settle()
    resolve(server.api.update_room_membership(CAT, CAT, space_id, "leave"))
    server.api.remote(rita, rita, space_id, "leave")
    server.settle(horizon_ms=0)
    assert server.community.departures._gone == {}
    passes(server, 2 * GRACE_MS)
    assert rooms_of(server, CAT) == [] and rooms_of(server, rita) == []
    assert own_leaves(server) == [(CAT, space_id)]
