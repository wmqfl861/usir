# SPDX-License-Identifier: AGPL-3.0-only
"""The community preview and server reachability across the two development servers.

A user of hs2 opens the link of a community on hs1: hs2 fetches hs1's
``/_usir/public/v1/join_info`` through Synapse's federation client, the way it reaches
any other server (.well-known, the ingress proxy, TLS with the development CA). Covers
the preview part of WP2's acceptance criterion 7 that needs a second server. The
reachability of hs1, which the app shows to members of hs1's communities, comes from a
probe of hs1 through the same client.
"""

from __future__ import annotations

import urllib.parse
from typing import Any

from harness import NS, SETTINGS, Homeserver, User, now_ms, wait_for

JOIN_QUESTION = f"{NS}.community.join_question"
DISSOLVED = f"{NS}.community.dissolved"
QUESTION = "你是怎么知道这个社群的？"


def preview(user: User, server_name: str, space_id: str) -> tuple[int, Any]:
    query = urllib.parse.urlencode({"server_name": server_name, "space_id": space_id})
    return user.call("GET", f"/_usir/client/v1/communities/preview?{query}")


def test_a_user_of_the_other_server_previews_a_community_here(
    hs1: Homeserver, hs2: Homeserver, stamp: str
) -> None:
    owner = hs1.login(f"owner{stamp}")
    space_id = owner.create_community(name=f"预览{stamp}", join_mode="approval")
    owner.channels(space_id)
    status, body = owner.put_state(space_id, JOIN_QUESTION, "", {"v": 1, "question": QUESTION})
    assert status == 200, body
    reader = hs2.login(f"reader{stamp}")

    def fetched() -> dict[str, Any] | None:
        status, answer = preview(reader, hs1.name, space_id)
        assert status == 200, answer
        return dict(answer) if "join_question" in answer else None

    shown = wait_for("the join question over federation", fetched)
    assert shown == {
        "v": 1,
        "name": f"预览{stamp}",
        "member_count": 1,
        "max_members": 5000,
        "join_mode": "approval",
        "join_question": QUESTION,
    }
    status, here = preview(owner, hs1.name, space_id)
    assert (status, here) == (200, shown)

    status, body = preview(reader, hs1.name, f"!nothing{stamp}")
    assert (status, body["errcode"]) == (404, "USIR_COMMUNITY_NOT_FOUND"), body

    # Invite-only: the data still comes, without the question.
    settings = {**owner.content(space_id, SETTINGS), "join_mode": "invite"}
    status, body = owner.put_state(space_id, SETTINGS, "", settings)
    assert status == 200, body

    def invite_only() -> dict[str, Any] | None:
        status, answer = preview(reader, hs1.name, space_id)
        assert status == 200, answer
        return dict(answer) if answer["join_mode"] == "invite" else None

    shown = wait_for("invite-only over federation", invite_only)
    assert shown == {
        "v": 1,
        "name": f"预览{stamp}",
        "member_count": 1,
        "max_members": 5000,
        "join_mode": "invite",
    }

    status, body = owner.put_state(space_id, DISSOLVED, "", {"v": 1, "dissolved_ts": now_ms()})
    assert status == 200, body

    def dissolved() -> dict[str, Any] | None:
        status, answer = preview(reader, hs1.name, space_id)
        return dict(answer) if status == 410 else None

    assert wait_for("the dissolution over federation", dissolved)["errcode"] == (
        "USIR_COMMUNITY_DISSOLVED"
    )


def test_a_server_that_does_not_exist_is_unreachable(hs2: Homeserver, stamp: str) -> None:
    reader = hs2.login(f"reader{stamp}")
    status, body = preview(reader, "nowhere.usir.test", "!anything")
    assert (status, body["errcode"]) == (502, "USIR_COMMUNITY_REMOTE_UNREACHABLE"), body


def reachability(user: User, server_name: str) -> tuple[int, Any]:
    name = urllib.parse.quote(server_name, safe="")
    return user.call("GET", f"/_usir/client/v1/servers/{name}/reachability")


def test_the_other_server_is_reachable_and_one_that_does_not_exist_is_not(
    hs1: Homeserver, hs2: Homeserver, stamp: str
) -> None:
    member = hs2.login(f"member{stamp}")
    status, answer = reachability(member, hs1.name)
    assert status == 200, answer
    assert answer["reachable"] is True and "last_success_ts" in answer, answer
    status, answer = reachability(member, "nowhere.usir.test")
    assert status == 200, answer
    assert answer["reachable"] is False and "last_failure_ts" in answer, answer
