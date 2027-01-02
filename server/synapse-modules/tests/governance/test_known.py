# SPDX-License-Identifier: AGPL-3.0-only
"""Which community an ID stands for, and which ones an account owns: what an operator sees
before they close or block one (admin-governance.yaml, getCommunity, listOwnedCommunities)."""

from __future__ import annotations

import logging
from typing import Any
from urllib.parse import quote

import pytest
from wp10_report_fakes import (
    ALICE,
    BOB,
    CAROL,
    CHANNEL,
    DAVE,
    DM_BOB,
    DM_CAROL,
    HERE,
    LOCAL_CHAT,
    LOCAL_ROOM,
    LOCAL_SPACE,
    NOT_A_SPACE,
    SERVICE_HERE,
    SERVICE_THERE,
    SPACE,
    THERE,
    UNKNOWN_SPACE,
    World,
)

from usir_synapse.common.testing import resolve
from usir_synapse.governance.people import DESCRIPTION_MAX

CREATED = 1_790_000_000_000
NAME, TOPIC = "m.room.name", "m.room.topic"
SETTINGS, FROZEN = "org.usir.community", "org.usir.community.frozen"


@pytest.fixture
def world() -> World:
    return World()


def look(world: World, space_id: str, **kwargs: Any) -> tuple[int, dict[str, Any]]:
    return world.admin("GET", f"/communities/{quote(space_id, safe='')}", **kwargs)


def known(world: World, space_id: str) -> dict[str, Any]:
    status, answer = look(world, space_id)
    assert status == 200, answer
    assert set(answer) == {"v", "community"}
    return dict(answer["community"])


def furnish(world: World, space_id: str, service: str, *members: str) -> None:
    """A name, a description and an owner, the service account and the members."""
    world.api.put(space_id, NAME, "", {"name": "夜猫子"}, service)
    world.api.put(space_id, TOPIC, "", {"topic": "  睡不着的人聊天的地方 "}, service)
    settings = {"v": 1, "owner": members[0], "join_mode": "approval"}
    world.api.put(space_id, SETTINGS, "", settings, members[0])
    for user_id in (service, *members):
        world.api.member(space_id, user_id)


def test_a_community_of_this_server(world: World) -> None:
    furnish(world, LOCAL_SPACE, SERVICE_HERE, ALICE, BOB, CAROL)
    assert known(world, LOCAL_SPACE) == {
        "space_id": LOCAL_SPACE,
        "server_name": HERE,
        "local": True,
        "state": "active",
        "listed": False,
        "blocked": False,
        "name": "夜猫子",
        "description": "睡不着的人聊天的地方",
        "owner": ALICE,
        "join_mode": "approval",
        "created_ts": CREATED,
        # Without the service account, as everywhere the app counts them.
        "member_count": 3,
        "local_member_count": 2,
    }


def test_the_picture_of_a_community(world: World) -> None:
    for space_id, service in ((LOCAL_SPACE, SERVICE_HERE), (SPACE, SERVICE_THERE)):
        for url in (f"mxc://{HERE}/ZGllIEthdHpl", f"mxc://{THERE}/ZGVyIEh1bmQ"):
            world.api.put(space_id, "m.room.avatar", "", {"url": url}, service)
            assert known(world, space_id)["avatar"] == url
        # It was taken away, or is none of a Matrix server's files.
        for content in ({}, {"url": ""}, {"url": "https://example.org/a.png"}, {"url": [url]}):
            world.api.put(space_id, "m.room.avatar", "", content, service)
            assert "avatar" not in known(world, space_id)


def test_a_community_of_another_server_that_somebody_is_in(world: World) -> None:
    furnish(world, SPACE, SERVICE_THERE, CAROL, ALICE)
    community = known(world, SPACE)
    assert (community["server_name"], community["local"]) == (THERE, False)
    assert (community["owner"], community["listed"]) == (CAROL, True)
    assert (community["member_count"], community["local_member_count"]) == (2, 1)


def test_those_who_left_do_not_count(world: World) -> None:
    furnish(world, LOCAL_SPACE, SERVICE_HERE, ALICE, BOB, DAVE)
    world.api.member(LOCAL_SPACE, BOB, "leave")
    world.api.member(LOCAL_SPACE, DAVE, "ban", sender=ALICE)
    assert known(world, LOCAL_SPACE)["member_count"] == 1


def test_whoever_made_a_space_elsewhere_counts_unless_it_is_the_service_account(
    world: World,
) -> None:
    # A space of a server without the module, which an operator may deal with as well.
    world.api.create(NOT_A_SPACE, CAROL, space=True)
    world.api.member(NOT_A_SPACE, CAROL)
    assert known(world, NOT_A_SPACE)["member_count"] == 1


def test_one_that_is_being_closed_says_until_when(world: World) -> None:
    ends = CREATED + 7
    world.api.put(
        LOCAL_SPACE, FROZEN, "", {"v": 1, "frozen": True, "dissolves_ts": ends}, SERVICE_HERE
    )
    community = known(world, LOCAL_SPACE)
    assert (community["state"], community["dissolves_ts"]) == ("closing", ends)
    world.api.put(LOCAL_SPACE, FROZEN, "", {"v": 1, "frozen": False}, SERVICE_HERE)
    community = known(world, LOCAL_SPACE)
    assert community["state"] == "active" and "dissolves_ts" not in community


def test_a_dissolved_one_is_known_until_its_space_is_gone(world: World) -> None:
    world.dissolve(LOCAL_SPACE)
    assert known(world, LOCAL_SPACE)["state"] == "dissolved"
    world.api.purge(LOCAL_SPACE)
    assert look(world, LOCAL_SPACE)[0] == 404


def test_one_that_is_blocked(world: World) -> None:
    path = f"/blocked_communities/{quote(SPACE, safe='')}"
    assert world.admin("PUT", path, {"v": 1})[0] == 200
    assert known(world, SPACE)["blocked"] is True


def test_what_is_not_set_is_left_out(world: World) -> None:
    community = known(world, LOCAL_SPACE)
    assert not {"name", "description", "owner", "dissolves_ts"} & set(community)
    assert (community["join_mode"], community["member_count"]) == ("invite", 0)


@pytest.mark.parametrize(
    ("event_type", "content", "field"),
    [
        (NAME, {"name": 7}, "name"),
        (NAME, {"name": "   "}, "name"),
        (TOPIC, {"topic": ["x"]}, "description"),
        (TOPIC, {"topic": " \n "}, "description"),
        (SETTINGS, {"owner": "Carol", "join_mode": "open"}, "owner"),
        (SETTINGS, {"owner": "@carol:" + "x" * 255, "join_mode": "open"}, "owner"),
        (SETTINGS, {"owner": {"a": 1}}, "owner"),
        (SETTINGS, {"owner": CAROL, "join_mode": "everybody"}, "join_mode"),
        (SETTINGS, {"owner": CAROL, "join_mode": ["open"]}, "join_mode"),
        (FROZEN, {"frozen": True, "dissolves_ts": "soon"}, "dissolves_ts"),
        (FROZEN, {"frozen": True, "dissolves_ts": True}, "dissolves_ts"),
        (FROZEN, {"frozen": True, "dissolves_ts": 2**60}, "dissolves_ts"),
        (FROZEN, {"frozen": True, "dissolves_ts": -1}, "dissolves_ts"),
    ],
)
def test_nonsense_of_another_server_is_left_out(
    world: World, event_type: str, content: dict[str, Any], field: str
) -> None:
    world.api.put(SPACE, event_type, "", content)
    community = known(world, SPACE)
    assert field not in community and community["space_id"] == SPACE


def test_long_texts_of_another_server_are_cut(world: World) -> None:
    world.api.put(SPACE, NAME, "", {"name": "名" * 5000})
    world.api.put(SPACE, TOPIC, "", {"topic": "\x00" + "简" * 5000})
    community = known(world, SPACE)
    assert community["name"] == "名" * 64
    assert community["description"] == "\ufffd" + "简" * (DESCRIPTION_MAX - 1)


def test_everything_else_is_not_found_and_answers_the_same(world: World) -> None:
    """Nobody learns here that a private chat exists, or who is in it."""
    answers = [
        look(world, room_id)
        for room_id in (UNKNOWN_SPACE, DM_BOB, DM_CAROL, CHANNEL, LOCAL_CHAT, LOCAL_ROOM)
    ]
    assert answers[0][0] == 404
    assert answers[0][1]["errcode"] == "USIR_COMMUNITY_NOT_FOUND"
    assert all(answer == answers[0] for answer in answers)


@pytest.mark.parametrize("space_id", ["no-bang", "!", "!" + "a" * 255, "!bad id"])
def test_malformed_ids_are_refused(world: World, space_id: str) -> None:
    status, answer = look(world, space_id)
    assert (status, answer["errcode"]) == (400, "M_INVALID_PARAM")


def test_it_needs_the_admin_session(world: World) -> None:
    status, answer = look(world, LOCAL_SPACE, cookie=None)
    assert (status, answer["errcode"]) == (401, "USIR_ADMIN_SESSION_REQUIRED")


def test_looking_leaves_no_trace(world: World, caplog: pytest.LogCaptureFixture) -> None:
    furnish(world, LOCAL_SPACE, SERVICE_HERE, ALICE)
    with caplog.at_level(logging.DEBUG):
        known(world, LOCAL_SPACE)
        look(world, UNKNOWN_SPACE)
    assert resolve(world.governance.log.recent()) == []
    assert LOCAL_SPACE not in caplog.text and UNKNOWN_SPACE not in caplog.text
    assert ALICE not in caplog.text and "夜猫子" not in caplog.text


# ---- The communities that an account owns ------------------------------------------------


def owned(world: World, user_id: str, **kwargs: Any) -> tuple[int, dict[str, Any]]:
    return world.admin("GET", f"/accounts/{quote(user_id, safe='')}/communities", **kwargs)


def test_the_communities_of_an_account(world: World) -> None:
    furnish(world, SPACE, SERVICE_THERE, ALICE, CAROL)  # on another server, given to Alice
    furnish(world, LOCAL_SPACE, SERVICE_HERE, ALICE, BOB)
    status, answer = owned(world, ALICE)
    assert status == 200 and set(answer) == {"v", "items"}
    # Each as the other call gives it; those of this server first.
    assert answer["items"] == [known(world, LOCAL_SPACE), known(world, SPACE)]
    assert [item["local"] for item in answer["items"]] == [True, False]


def test_whoever_is_only_a_member_owns_none(world: World) -> None:
    furnish(world, LOCAL_SPACE, SERVICE_HERE, ALICE, BOB)
    assert owned(world, BOB) == (200, {"v": 1, "items": []})
    assert owned(world, DAVE) == (200, {"v": 1, "items": []})
    assert owned(world, f"@nobody:{HERE}") == (200, {"v": 1, "items": []})


def test_one_that_was_given_away_is_no_longer_theirs(world: World) -> None:
    furnish(world, LOCAL_SPACE, SERVICE_HERE, ALICE, BOB)
    world.api.put(LOCAL_SPACE, SETTINGS, "", {"v": 1, "owner": BOB, "join_mode": "open"}, ALICE)
    assert owned(world, ALICE)[1]["items"] == []
    assert [item["space_id"] for item in owned(world, BOB)[1]["items"]] == [LOCAL_SPACE]


def test_the_communities_of_accounts_elsewhere_are_not_listed(world: World) -> None:
    furnish(world, SPACE, SERVICE_THERE, CAROL)
    status, answer = owned(world, CAROL)
    assert (status, answer["errcode"]) == (409, "USIR_GOVERNANCE_NOT_LOCAL")


@pytest.mark.parametrize("user_id", ["alice", "@Alice:hs1.usir.test", "@" + "a" * 251 + ":x.y"])
def test_malformed_accounts_are_refused(world: World, user_id: str) -> None:
    status, answer = owned(world, user_id)
    assert (status, answer["errcode"]) == (400, "M_INVALID_PARAM")


def test_the_communities_of_an_account_need_the_admin_session(world: World) -> None:
    status, answer = owned(world, ALICE, cookie=None)
    assert (status, answer["errcode"]) == (401, "USIR_ADMIN_SESSION_REQUIRED")
