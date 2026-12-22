# SPDX-License-Identifier: AGPL-3.0-only
"""After a block, the blocked server's users are removed from this server's communities."""

from __future__ import annotations

import logging
from collections.abc import Iterable
from types import SimpleNamespace
from typing import Any

import pytest
from synapse.api.errors import AuthError, SynapseError

from usir_synapse.common.error_codes import USIR_GOVERNANCE_SERVER_BLOCKED
from usir_synapse.common.rooms import RoomClass, RoomKind, RoomKinds
from usir_synapse.common.testing import resolve
from usir_synapse.governance.causes import CAUSE_FIELD
from usir_synapse.governance.removals import SPACE_CHILD, RemovalResult, Removals
from usir_synapse.governance.servers import BlockedServers

HERE = "hs1.usir.test"
SERVICE = f"@usir-service:{HERE}"
ALICE = f"@alice:{HERE}"
SPAMMER, SPAMMER2 = "@spammer:spam.example", "@second:spam.example"
CAROL = "@carol:hs2.usir.test"
MEMBER = "m.room.member"

SPACE, GENERAL, NEWS = "!space", "!general", "!news"
ELSEWHERE = "!of-another-community"


class Api:
    """The members of rooms, and removals the way Synapse does them."""

    def __init__(self) -> None:
        self.rooms: dict[str, dict[str, SimpleNamespace]] = {}
        self.children: dict[str, list[str]] = {}
        self.kicks: list[tuple[str, str, str, dict[str, Any]]] = []
        self.failing: dict[tuple[str, str], Exception] = {}
        self.asked: list[tuple[str, tuple[str | None, ...]]] = []

    def put(self, room: str, user: str, membership: str = "join", **content: Any) -> None:
        members = self.rooms.setdefault(room, {})
        event_id = f"${room[1:]}-{user[1:].split(':')[0]}-{membership}"
        members[user] = SimpleNamespace(
            event_id=event_id, content={"membership": membership, **content}
        )

    def membership(self, room: str, user: str) -> str | None:
        event = self.rooms[room].get(user)
        return None if event is None else str(event.content["membership"])

    async def get_room_state(
        self, room: str, event_filter: Iterable[tuple[str, str | None]]
    ) -> dict[tuple[str, str], Any]:
        wanted = list(event_filter)
        if wanted == [(SPACE_CHILD, None)]:
            return {(SPACE_CHILD, c): SimpleNamespace() for c in self.children.get(room, ())}
        assert {event_type for event_type, _ in wanted} == {MEMBER}
        users = tuple(user for _, user in wanted)
        self.asked.append((room, users))
        members = self.rooms.get(room, {})
        return {(MEMBER, u): e for u, e in members.items() if None in users or u in users}

    async def update_room_membership(
        self, sender: str, target: str, room: str, action: str, content: dict[str, Any]
    ) -> SimpleNamespace:
        assert action == "kick"  # a "leave" would lift a ban
        error = self.failing.get((room, target))
        if error is not None:
            raise error
        if self.membership(room, target) not in ("join", "invite", "knock"):
            raise AuthError(403, "The target user is not in the room")
        self.kicks.append((sender, target, room, content))
        self.put(room, target, "leave", **content)
        return self.rooms[room][target]


def kinds(classes: dict[str, RoomClass]) -> RoomKinds:
    async def classify(room_id: str) -> RoomClass | None:
        return classes.get(room_id)

    rooms = RoomKinds()
    rooms.register("test", classify)
    return rooms


ROOMS = {
    SPACE: RoomClass(RoomKind.SPACE, SPACE),
    GENERAL: RoomClass(RoomKind.CHAT, SPACE, "general"),
    NEWS: RoomClass(RoomKind.ANNOUNCEMENT, SPACE, "announcement"),
    ELSEWHERE: RoomClass(RoomKind.CHAT, "!another-space", "general"),
}


def removals(entries: list[str]) -> tuple[Removals, Api, BlockedServers]:
    api, blocked = Api(), BlockedServers(None)
    blocked.replace(entries)
    return (
        Removals(api, kinds(ROOMS), SERVICE, blocked.blocks),  # type: ignore[arg-type]
        api,
        blocked,
    )


def community(api: Api, *channels: str) -> None:
    api.children[SPACE] = list(channels)
    for room in (SPACE, *channels):
        for user in (SERVICE, ALICE, CAROL, SPAMMER):
            api.put(room, user, displayname=user[1:].split(":")[0], avatar_url=None)


def test_they_are_removed_from_the_space_and_its_channels() -> None:
    r, api, _ = removals(["spam.example"])
    community(api, GENERAL, NEWS)
    assert resolve(r.run(SPACE)) == RemovalResult(removed=1, failed=0)
    for room in (SPACE, GENERAL, NEWS):
        assert api.membership(room, SPAMMER) == "leave"
        for user in (SERVICE, ALICE, CAROL):
            assert api.membership(room, user) == "join"
    assert [(sender, room) for sender, _, room, _ in api.kicks] == [
        (SERVICE, SPACE),  # first, or the reconciler could let them into a channel again
        (SERVICE, GENERAL),
        (SERVICE, NEWS),
    ]


def test_the_space_names_the_join_and_the_block_and_the_channels_the_space() -> None:
    r, api, _ = removals(["spam.example"])
    community(api, GENERAL)
    joined = api.rooms[SPACE][SPAMMER].event_id
    resolve(r.run(SPACE))
    (_, _, _, in_space), (_, _, _, in_channel) = api.kicks
    assert in_space[CAUSE_FIELD] == {
        "v": 1,
        "event_id": joined,
        "error": {"errcode": USIR_GOVERNANCE_SERVER_BLOCKED},
    }
    assert in_channel[CAUSE_FIELD] == {
        "v": 1,
        "event_id": api.rooms[SPACE][SPAMMER].event_id,
    }


def test_the_events_keep_the_name_and_ask_nobody_for_the_profile() -> None:
    """Without both keys Synapse asks the blocked server for the profile."""
    r, api, _ = removals(["spam.example"])
    api.put(SPACE, SPAMMER, displayname="卖茶叶的", avatar_url="mxc://spam.example/a")
    api.put(SPACE, SPAMMER2)
    resolve(r.run(SPACE))
    profiles = {
        target: {key: content[key] for key in ("displayname", "avatar_url")}
        for _, target, _, content in api.kicks
    }
    assert profiles[SPAMMER] == {"displayname": "卖茶叶的", "avatar_url": "mxc://spam.example/a"}
    assert profiles[SPAMMER2] == {"displayname": None, "avatar_url": None}


def test_invited_users_and_applicants_are_removed_too() -> None:
    r, api, _ = removals(["spam.example"])
    api.put(SPACE, SPAMMER, "invite")
    api.put(SPACE, SPAMMER2, "knock")
    api.put(GENERAL, SPAMMER, "invite")
    api.children[SPACE] = [GENERAL]
    assert resolve(r.run(SPACE)).removed == 2
    assert api.membership(SPACE, SPAMMER) == "leave"
    assert api.membership(SPACE, SPAMMER2) == "leave"
    assert api.membership(GENERAL, SPAMMER) == "leave"
    # No join is undone, so none is named: apps show it as done by the operator.
    assert all(CAUSE_FIELD not in content for _, _, room, content in api.kicks if room == SPACE)


def test_a_ban_stays_and_who_left_is_not_touched() -> None:
    r, api, _ = removals(["spam.example"])
    api.put(SPACE, SPAMMER, "ban")
    api.put(SPACE, SPAMMER2, "leave")
    assert resolve(r.run(SPACE)) == RemovalResult()
    assert api.membership(SPACE, SPAMMER) == "ban"
    assert api.kicks == []


def test_wildcards_and_ports_are_matched_as_in_the_block_list() -> None:
    r, api, _ = removals(["*.bad.example", "spam.example"])
    below, domain, port = "@x:a.bad.example", "@x:bad.example", "@x:spam.example:8448"
    for user in (below, domain, port):
        api.put(SPACE, user)
    resolve(r.run(SPACE))
    assert {target for _, target, _, _ in api.kicks} == {below, port}


def test_channels_are_only_read_when_someone_was_removed() -> None:
    r, api, _ = removals(["hs9.usir.test"])
    community(api, GENERAL, NEWS)
    assert resolve(r.run(SPACE)) == RemovalResult()
    assert api.asked == [(SPACE, (None,))]


def test_in_the_channels_only_the_removed_are_looked_up() -> None:
    r, api, _ = removals(["spam.example"])
    community(api, GENERAL)
    resolve(r.run(SPACE))
    assert api.asked == [(SPACE, (None,)), (GENERAL, (SPAMMER,))]


def test_only_spaces_and_their_own_channels_are_looked_at() -> None:
    r, api, _ = removals(["spam.example"])
    community(api, GENERAL, ELSEWHERE, "!unknown")
    # A channel is left to its space, and the service account may have other rooms.
    for room in (GENERAL, "!unknown"):
        assert resolve(r.run(room)) == RemovalResult()
    assert api.asked == []
    resolve(r.run(SPACE))
    assert api.membership(GENERAL, SPAMMER) == "leave"
    assert api.membership(ELSEWHERE, SPAMMER) == "join"
    assert api.membership("!unknown", SPAMMER) == "join"


def test_who_cannot_be_removed_from_the_space_stays_in_the_channels() -> None:
    """The reconciler would only let them in again; the next sweep tries once more."""
    r, api, _ = removals(["spam.example"])
    community(api, GENERAL)
    api.put(SPACE, SPAMMER2)
    api.put(GENERAL, SPAMMER2)
    api.failing[(SPACE, SPAMMER)] = SynapseError(500, "no")
    assert resolve(r.run(SPACE)) == RemovalResult(removed=1, failed=1)
    assert api.membership(GENERAL, SPAMMER) == "join"
    assert api.membership(GENERAL, SPAMMER2) == "leave"
    api.failing.clear()
    assert resolve(r.run(SPACE)) == RemovalResult(removed=1, failed=0)
    assert api.membership(GENERAL, SPAMMER) == "leave"


def test_a_failure_in_one_channel_does_not_stop_the_others(
    caplog: pytest.LogCaptureFixture,
) -> None:
    r, api, _ = removals(["spam.example"])
    community(api, GENERAL, NEWS)
    api.failing[(GENERAL, SPAMMER)] = SynapseError(500, f"no {SPAMMER}")
    with caplog.at_level(logging.INFO):
        assert resolve(r.run(SPACE)) == RemovalResult(removed=1, failed=1)
    assert api.membership(NEWS, SPAMMER) == "leave"
    for text in (SPACE, GENERAL, SPAMMER, "spam.example"):
        assert text not in caplog.text


def test_who_left_or_was_banned_meanwhile_is_no_failure() -> None:
    r, api, _ = removals(["spam.example"])
    community(api, GENERAL)
    kick = api.update_room_membership

    async def banned_first(
        sender: str, target: str, room: str, action: str, content: dict[str, Any]
    ) -> SimpleNamespace:
        api.put(room, target, "ban")
        return await kick(sender, target, room, action, content)

    api.update_room_membership = banned_first  # type: ignore[method-assign]
    assert resolve(r.run(SPACE)) == RemovalResult()
    assert api.membership(SPACE, SPAMMER) == "ban"


def test_unblocking_in_the_middle_stops_the_removals() -> None:
    r, api, blocked = removals(["spam.example"])
    api.put(SPACE, SPAMMER)
    api.put(SPACE, SPAMMER2)
    kick = api.update_room_membership

    async def then_unblocked(*args: Any) -> SimpleNamespace:
        blocked.replace([])
        return await kick(*args)

    api.update_room_membership = then_unblocked  # type: ignore[method-assign]
    assert resolve(r.run(SPACE)).removed == 1
    assert api.membership(SPACE, SPAMMER2) == "join"


def test_running_again_finds_nothing_left_to_do() -> None:
    r, api, _ = removals(["spam.example"])
    community(api, GENERAL)
    resolve(r.run(SPACE))
    api.kicks.clear()
    assert resolve(r.run(SPACE)) == RemovalResult()
    assert api.kicks == []
