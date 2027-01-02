# SPDX-License-Identifier: AGPL-3.0-only
"""Applicants hear when their application ends without letting them in (``applications``).

On a simulated homeserver: refusals and bans by owners and admins of any server, the
dissolution of a community with applicants waiting, and everything that is not the end
of an application. Every message sent is held to the schema of
``org.usir.community.application_closed``.
"""

from __future__ import annotations

import json
import logging
from pathlib import Path
from typing import Any

import pytest
from jsonschema import Draft202012Validator
from referencing import Registry, Resource
from referencing.jsonschema import DRAFT202012
from wp2_fakes import SERVICE, Server, start_server

from usir_synapse.common.testing import FakePolicy, resolve
from usir_synapse.community import events as ev
from usir_synapse.community.applications import AGAIN_MS
from usir_synapse.community.plan import MEMBER

OWNER = "@owner:hs1.usir.test"
RITA = "@rita:hs2.usir.test"
EVENTS = Path(__file__).resolve().parents[4] / "contracts" / "events"
BASE = "https://contracts.invalid/events/"


def validator() -> Draft202012Validator:
    defs = json.loads((EVENTS / "defs.schema.json").read_text())
    name = f"{ev.APPLICATION_CLOSED}.schema.json"
    schema = json.loads((EVENTS / "community" / name).read_text())
    registry: Registry = Registry().with_resource(
        BASE + "defs.schema.json", Resource.from_contents(defs, default_specification=DRAFT202012)
    )
    return Draft202012Validator({**schema, "$id": f"{BASE}community/{name}"}, registry=registry)


def sent(server: Server) -> list[tuple[str, dict[str, Any]]]:
    """(recipient, content) of every application_closed message, checked against C4."""
    out = []
    for sender, message_type, user_id, device_id, content in server.api._hs.device_messages.sent:
        assert (sender, message_type, device_id) == (SERVICE, ev.APPLICATION_CLOSED, "*")
        validator().validate(content)
        out.append((user_id, content))
    return out


def community(server: Server) -> str:
    space_id = server.create_community("owner", join_mode="approval")
    server.settle()
    return space_id


def kick(server: Server, sender: str, target: str, space_id: str, **content: Any) -> str:
    event = resolve(server.api.update_room_membership(sender, target, space_id, "kick", content))
    server.settle()
    return str(event.event_id)


def dissolve(server: Server, space_id: str) -> None:
    content = {"v": 1, "dissolved_ts": server.api.clock.now_ms}
    place = {"room_id": space_id, "type": ev.DISSOLVED, "state_key": ""}
    event = {**place, "sender": OWNER, "content": content}
    resolve(server.api.create_and_send_event_into_room(event))


def test_a_refused_applicant_of_another_server_hears_it_with_the_reason() -> None:
    server = start_server()
    space_id = community(server)
    server.api.remote(RITA, RITA, space_id, "knock", reason="我喜欢读书")
    server.settle()
    assert sent(server) == []
    event_id = kick(server, OWNER, RITA, space_id, reason="名额已满")
    removal = server.api.room(space_id).state[("m.room.member", RITA)]
    assert sent(server) == [
        (
            RITA,
            {
                "v": 1,
                "community": {"server_name": "hs1.usir.test", "space_id": space_id},
                "outcome": "refused",
                "event_id": event_id,
                "ts": removal.origin_server_ts,
                "reason": "名额已满",
            },
        )
    ]


def test_a_ban_says_banned_and_a_refusal_without_reason_has_none() -> None:
    server = start_server()
    space_id = community(server)
    server.api.remote(RITA, RITA, space_id, "knock")
    alice = "@alice:hs1.usir.test"
    server.api.login("alice")
    resolve(server.api.update_room_membership(alice, alice, space_id, "knock"))
    server.settle()
    resolve(server.api.update_room_membership(OWNER, RITA, space_id, "ban"))
    kick(server, OWNER, alice, space_id)
    outcomes = {user: content for user, content in sent(server)}
    assert outcomes[RITA]["outcome"] == "banned"
    # Applicants of this server hear it too, even though their sync shows the leave.
    assert outcomes[alice]["outcome"] == "refused"
    assert "reason" not in outcomes[alice]


def test_an_admin_of_the_other_server_refuses_and_the_applicant_hears_it() -> None:
    server = start_server()
    space_id = community(server)
    sam = "@sam:hs2.usir.test"
    resolve(server.api.update_room_membership(OWNER, sam, space_id, "invite"))
    server.api.remote(sam, sam, space_id, "join")
    resolve(
        server.api.create_and_send_event_into_room(
            {
                "type": ev.ROLES,
                "room_id": space_id,
                "sender": OWNER,
                "state_key": "",
                "content": {"v": 1, "admins": [sam]},
            }
        )
    )
    server.settle()
    server.api.remote(RITA, RITA, space_id, "knock", reason="答案")
    server.settle()
    removal = server.api.remote(sam, RITA, space_id, "kick", reason="不认识")
    server.settle()
    assert sent(server) == [
        (
            RITA,
            {
                "v": 1,
                "community": {"server_name": "hs1.usir.test", "space_id": space_id},
                "outcome": "refused",
                "event_id": removal.event_id,
                "ts": removal.origin_server_ts,
                "reason": "不认识",
            },
        )
    ]


def test_nothing_is_sent_unless_an_application_ends_without_letting_in() -> None:
    server = start_server()
    space_id = community(server)
    applicants = [f"@a{i}:hs2.usir.test" for i in range(3)]
    for user in applicants:
        server.api.remote(user, user, space_id, "knock")
    server.settle()
    # Let in: invited, then joined.
    resolve(server.api.update_room_membership(OWNER, applicants[0], space_id, "invite"))
    server.api.remote(applicants[0], applicants[0], space_id, "join")
    # Withdrawn by the applicant.
    server.api.remote(applicants[1], applicants[1], space_id, "leave")
    server.settle()
    # A member kicked, an invitation taken back, someone banned who never applied.
    kick(server, OWNER, applicants[0], space_id)
    resolve(server.api.update_room_membership(OWNER, "@ivy:hs2.usir.test", space_id, "invite"))
    kick(server, OWNER, "@ivy:hs2.usir.test", space_id)
    resolve(server.api.update_room_membership(OWNER, "@zed:hs2.usir.test", space_id, "ban"))
    server.settle()
    assert sent(server) == []
    # Only the one still waiting hears of a refusal.
    kick(server, OWNER, applicants[2], space_id)
    assert [user for user, _ in sent(server)] == [applicants[2]]


def test_the_reason_is_cut_to_500_characters() -> None:
    server = start_server()
    space_id = community(server)
    server.api.remote(RITA, RITA, space_id, "knock")
    server.settle()
    kick(server, OWNER, RITA, space_id, reason="长" * 600)
    [(_, content)] = sent(server)
    assert content["reason"] == "长" * ev.MAX_REASON


def test_waiting_applicants_hear_of_the_dissolution() -> None:
    server = start_server()
    space_id = community(server)
    member = "@kim:hs2.usir.test"
    resolve(server.api.update_room_membership(OWNER, member, space_id, "invite"))
    server.api.remote(member, member, space_id, "join")
    server.api.remote(RITA, RITA, space_id, "knock", reason="答案")
    server.settle()
    dissolve(server, space_id)
    server.settle()
    assert server.api.room(space_id).members() == {SERVICE}
    removal = next(
        e
        for e in server.api.events.values()
        if e["room_id"] == space_id
        and e.get("state_key") == RITA
        and e["content"]["membership"] == "leave"
    )
    assert removal["sender"] == SERVICE
    # Members see the dissolution in the space; only the applicant is told.
    assert sent(server) == [
        (
            RITA,
            {
                "v": 1,
                "community": {"server_name": "hs1.usir.test", "space_id": space_id},
                "outcome": "dissolved",
                "event_id": removal["event_id"],
                "ts": removal["origin_server_ts"],
            },
        )
    ]


def test_who_applies_just_as_they_are_banned_hears_of_the_ban() -> None:
    server = start_server()
    space_id = community(server)
    resolve(server.api.update_room_membership(OWNER, RITA, space_id, "ban", {"reason": "广告"}))
    ban = server.api.room(space_id).state[(MEMBER, RITA)]
    server.api.in_vain(RITA, space_id, "knock", reason="答案")
    server.api.advance(AGAIN_MS - 1)
    assert sent(server) == []
    server.settle()
    assert sent(server) == [
        (
            RITA,
            {
                "v": 1,
                "community": {"server_name": "hs1.usir.test", "space_id": space_id},
                "outcome": "banned",
                "event_id": ban.event_id,
                "ts": ban.origin_server_ts,
                "reason": "广告",
            },
        )
    ]


def test_who_applies_just_as_no_more_applications_are_taken_can_try_again() -> None:
    """Nothing ended the application, so the message names the application itself."""
    server = start_server()
    space_id = community(server)
    first = server.api.in_vain(RITA, space_id, "knock", reason="答案")
    server.settle()
    server.api.remote(RITA, RITA, space_id, "knock")
    server.api.remote(RITA, RITA, space_id, "leave", reason="算了")
    second = server.api.in_vain(RITA, space_id, "knock")
    server.settle()
    assert sent(server) == [
        (
            RITA,
            {
                "v": 1,
                "community": {"server_name": "hs1.usir.test", "space_id": space_id},
                "outcome": "refused",
                "event_id": knock.event_id,
                "ts": knock.origin_server_ts,
            },
        )
        for knock in (first, second)
    ]


def test_who_applies_just_as_the_community_is_dissolved_hears_of_that() -> None:
    server = start_server()
    space_id = community(server)
    dissolve(server, space_id)
    knock = server.api.in_vain(RITA, space_id, "knock")
    server.settle()
    [(told, message)] = sent(server)
    assert (told, message["outcome"]) == (RITA, "dissolved")
    assert (message["event_id"], message["ts"]) == (knock.event_id, knock.origin_server_ts)


def test_who_applies_just_as_they_are_invited_is_invited_once_more() -> None:
    """Their server can have stored the application last, and shows that one then."""
    server = start_server()
    space_id, sam = community(server), "@sam:hs1.usir.test"
    members = server.api.room(space_id).state
    for applicant in (RITA, sam):
        resolve(server.api.update_room_membership(OWNER, applicant, space_id, "invite"))
        server.api.in_vain(applicant, space_id, "knock")
    first, his = (members[(MEMBER, applicant)] for applicant in (RITA, sam))
    server.api.advance(AGAIN_MS - 1)
    assert members[(MEMBER, RITA)] is first
    server.settle()
    again = members[(MEMBER, RITA)]
    assert (again.sender, again.content["membership"]) == (SERVICE, "invite")
    assert again.content[ev.CAUSE_FIELD] == {"v": 1, "event_id": first.event_id}
    assert members[(MEMBER, sam)] is his  # this server knows
    assert sent(server) == []


def test_nobody_is_invited_once_more_who_has_answered_or_is_coming_in() -> None:
    server = start_server()
    space_id = community(server)
    members = server.api.room(space_id).state
    resolve(server.api.update_room_membership(OWNER, RITA, space_id, "invite"))
    server.api.in_vain(RITA, space_id, "knock")
    server.community.under_way.begin(space_id, RITA)
    server.settle()
    assert members[(MEMBER, RITA)].sender == OWNER
    server.api.in_vain(RITA, space_id, "knock")
    server.api.remote(RITA, RITA, space_id, "leave")
    server.settle()
    assert members[(MEMBER, RITA)].sender == RITA
    assert sent(server) == []


def test_who_says_no_just_as_they_are_invited_is_invited_once_more() -> None:
    """They took the application back or declined, and the invitation holds all the same. Their
    server can have stored the leave last, and shows nothing then."""
    server = start_server()
    space_id, sam = community(server), "@sam:hs1.usir.test"
    members = server.api.room(space_id).state
    server.api.remote(RITA, RITA, space_id, "knock")
    for user_id in (RITA, sam):
        resolve(server.api.update_room_membership(OWNER, user_id, space_id, "invite"))
        server.api.in_vain(user_id, space_id, "leave")
    first, his = (members[(MEMBER, user_id)] for user_id in (RITA, sam))
    server.api.advance(AGAIN_MS - 1)
    assert members[(MEMBER, RITA)] is first
    server.settle()
    again = members[(MEMBER, RITA)]
    assert (again.sender, again.content["membership"]) == (SERVICE, "invite")
    assert again.content[ev.CAUSE_FIELD] == {"v": 1, "event_id": first.event_id}
    assert members[(MEMBER, sam)] is his  # this server knows
    assert sent(server) == []


def test_nobody_else_who_says_no_hears_any_more() -> None:
    server = start_server()
    space_id = community(server)
    members = server.api.room(space_id).state
    # Invited by somebody who knew: their server gets that invitation in any case.
    server.api.remote(RITA, RITA, space_id, "knock")
    server.api.remote(RITA, RITA, space_id, "leave")
    resolve(server.api.update_room_membership(OWNER, RITA, space_id, "invite"))
    server.settle()
    assert members[(MEMBER, RITA)].sender == OWNER
    left = server.api.remote(RITA, RITA, space_id, "leave")
    server.settle()
    assert members[(MEMBER, RITA)] is left
    resolve(server.api.update_room_membership(OWNER, RITA, space_id, "ban"))
    for membership in ("leave", "join"):  # neither was an application
        server.api.in_vain(RITA, space_id, membership)
        server.settle()
    assert members[(MEMBER, RITA)].content["membership"] == "ban"
    assert sent(server) == []


def test_who_gets_an_answer_at_once_gets_it_once() -> None:
    server = start_server()
    space_id = community(server)
    server.api.remote(RITA, RITA, space_id, "knock")
    kick(server, OWNER, RITA, space_id)
    assert [message["outcome"] for _, message in sent(server)] == ["refused"]
    server.api.remote(RITA, RITA, space_id, "knock")
    resolve(server.api.update_room_membership(OWNER, RITA, space_id, "invite"))
    server.settle()
    assert server.api.room(space_id).state[(MEMBER, RITA)].sender == OWNER
    assert len(sent(server)) == 1


def test_who_takes_the_application_back_at_once_hears_nothing() -> None:
    server = start_server()
    space_id = community(server)
    server.api.remote(RITA, RITA, space_id, "knock")
    server.api.remote(RITA, RITA, space_id, "leave")
    server.settle()
    assert sent(server) == []


def test_servers_this_one_does_not_deal_with_are_not_told() -> None:
    server = start_server()
    policy = FakePolicy()
    server.module.ctx.policy.install(policy, owner="test")
    space_id = community(server)
    server.api.remote(RITA, RITA, space_id, "knock")
    server.settle()
    policy.blocked_servers.add("hs2.usir.test")
    kick(server, OWNER, RITA, space_id)
    assert sent(server) == []


def test_a_failed_send_is_logged_and_nothing_else_changes(
    caplog: pytest.LogCaptureFixture,
) -> None:
    server = start_server()
    space_id = community(server)
    server.api.remote(RITA, RITA, space_id, "knock")
    server.settle()
    server.api._hs.device_messages.failure = RuntimeError("database is locked")
    with caplog.at_level(logging.INFO, logger="usir_synapse.community.applications"):
        kick(server, OWNER, RITA, space_id)
    assert sent(server) == []
    assert server.api.room(space_id).membership(RITA) == "leave"
    messages = [r.getMessage() for r in caplog.records]
    assert any("could not tell an applicant the application was refused" in m for m in messages)
    assert not any("rita" in m or space_id in m for m in messages)
