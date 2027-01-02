# SPDX-License-Identifier: AGPL-3.0-only
"""What the people in a report and the community look like to the others, and what they
looked like when it came in (admin-governance.yaml, ``people`` and ``community_before`` of
``Report``)."""

from __future__ import annotations

import re
from typing import Any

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
    LOCAL_SPACE,
    OPEN,
    SPACE,
    THERE,
    UNKNOWN_SPACE,
    World,
    community,
    direct,
    dm,
    megolm,
    report_body,
    room,
)

from usir_synapse.common.testing import FakeUser, resolve
from usir_synapse.governance.people import NAME_MAX
from usir_synapse.governance.reports import PURGE_TASK, REPORT_RETENTION_DAYS

PICTURE = f"mxc://{THERE}/ZGllIEthdHpl"
OTHER_PICTURE = f"mxc://{HERE}/ZGVyIEh1bmQ"
DAY_MS = 24 * 60 * 60 * 1000


@pytest.fixture
def world() -> World:
    return World()


def looks(world: World, room_id: str, user_id: str, membership: str = "join", **seen: Any) -> None:
    """What the members of the room see of an account from now on."""
    world.api.member(room_id, user_id, membership, **seen)


def says(world: World, event_id: str, sender: str, room_id: str = OPEN) -> None:
    content = {"msgtype": "m.text", "body": "加我"}
    world.api.store(event_id, room_id, sender, "m.room.message", content)


def card(world: World, space_id: str, **kinds: Any) -> None:
    """What the community looks like from now on."""
    keys = {"name": "name", "topic": "topic", "avatar": "url"}
    for kind, value in kinds.items():
        world.api.put(space_id, f"m.room.{kind}", "", {keys[kind]: value})


def details(world: World, report_id: str) -> dict[str, Any]:
    status, answer = world.admin("GET", f"/reports/{report_id}")
    assert status == 200, answer
    return answer["report"]  # type: ignore[no-any-return]


def submitted(world: World, body: dict[str, Any], **kwargs: Any) -> str:
    status, answer = world.report(body, **kwargs)
    assert status == 200, answer
    return str(answer["report_id"])


def people(world: World, report_id: str) -> list[dict[str, Any]] | None:
    return details(world, report_id).get("people")


def test_whoever_sent_what_is_reported_as_the_channel_shows_them(world: World) -> None:
    looks(world, CHANNEL, CAROL, displayname="客服小王", avatar_url=PICTURE)
    report_id = submitted(world, report_body(community(), megolm("$a3", "$a4")))
    # Once, however many messages are theirs.
    assert people(world, report_id) == [{"user_id": CAROL, "name": "客服小王", "avatar": PICTURE}]


def test_the_other_one_in_a_private_chat(world: World) -> None:
    looks(world, DM_CAROL, CAROL, displayname="客服小王")
    body = report_body(dm(), direct(("reported", 1_790_000_000_000, "加我")))
    report_id = submitted(world, body)
    assert people(world, report_id) == [{"user_id": CAROL, "name": "客服小王"}]


def test_what_it_is_now_and_what_it_was_when_the_report_came_in(world: World) -> None:
    looks(world, DM_CAROL, CAROL, displayname="客服小王", avatar_url=PICTURE)
    before = {"name": "客服小王", "avatar": PICTURE}
    report_id = submitted(world, report_body(dm()))
    assert people(world, report_id) == [{"user_id": CAROL, **before}]
    looks(world, DM_CAROL, CAROL, avatar_url=PICTURE)
    assert people(world, report_id) == [{"user_id": CAROL, "avatar": PICTURE, "before": [before]}]
    looks(world, DM_CAROL, CAROL)
    assert people(world, report_id) == [{"user_id": CAROL, "before": [before]}]
    looks(world, DM_CAROL, CAROL, displayname="客服小王", avatar_url=PICTURE)
    assert people(world, report_id) == [{"user_id": CAROL, **before}]


def test_what_stood_next_to_each_message(world: World) -> None:
    """Whoever takes another name before anybody can report is found out as well."""
    for step, seen in enumerate(
        ({}, {"displayname": "客服小王"}, {"avatar_url": PICTURE}, {"displayname": "客服小王"})
    ):
        looks(world, OPEN, CAROL, **seen)
        says(world, f"$said{step}", CAROL)
    looks(world, OPEN, CAROL, displayname="小王")
    cited = [f"$said{step}" for step in (1, 3, 0, 2)]
    report_id = submitted(world, report_body(community(), room(OPEN, *cited)))
    shop, picture = {"name": "客服小王"}, {"avatar": PICTURE}
    # The one of the last message first, each once; no name and no picture is nothing to show.
    assert people(world, report_id) == [
        {"user_id": CAROL, "name": "小王", "before": [shop, picture]}
    ]
    looks(world, OPEN, CAROL, displayname="客服小王")
    assert people(world, report_id) == [
        {"user_id": CAROL, "name": "客服小王", "before": [{"name": "小王"}, picture]}
    ]


def test_whoever_left_as_they_were_while_they_were_there(world: World) -> None:
    looks(world, DM_CAROL, CAROL, displayname="客服小王")
    looks(world, DM_CAROL, CAROL, membership="leave")
    report_id = submitted(world, report_body(dm()))
    assert people(world, report_id) == [{"user_id": CAROL, "name": "客服小王"}]


def test_whoever_was_put_out_sees_the_last_they_knew(world: World) -> None:
    """Alice is the only one from here in that chat; nothing is known of it once she is out."""
    looks(world, DM_CAROL, CAROL, displayname="客服小王")
    world.api.member(DM_CAROL, ALICE, "leave", CAROL)
    report_id = submitted(world, report_body(dm()))
    assert people(world, report_id) == [{"user_id": CAROL, "name": "客服小王"}]


def test_the_community_as_it_was_when_the_report_came_in(world: World) -> None:
    card(world, SPACE, name="官方客服", topic="退款找我们", avatar=PICTURE)
    report_id = submitted(world, report_body(community()))
    assert "community_before" not in details(world, report_id)
    card(world, SPACE, name="周末爬山", avatar=OTHER_PICTURE)
    before = {"name": "官方客服", "avatar": PICTURE}
    assert details(world, report_id)["community_before"] == before
    card(world, SPACE, topic="  ")
    before["description"] = "退款找我们"
    assert details(world, report_id)["community_before"] == before
    world.api.purge(SPACE)
    assert details(world, report_id)["community_before"] == before


def test_a_community_that_nobody_here_is_in_any_more(world: World) -> None:
    """Alice was its only member here, and was put out of it."""
    card(world, SPACE, name="官方客服")
    for room_id in (SPACE, CHANNEL, OPEN):
        world.api.member(room_id, ALICE, "ban", CAROL)
    assert SPACE not in world.api.state
    report_id = submitted(world, report_body(community()))
    assert "community_before" not in details(world, report_id)
    world.api.purge(SPACE)
    assert details(world, report_id)["community_before"] == {"name": "官方客服"}


def test_nothing_is_kept_of_what_this_server_does_not_know(world: World) -> None:
    world.api.purge(SPACE)
    report_id = submitted(world, report_body(community(UNKNOWN_SPACE)))
    report = details(world, report_id)
    assert not {"people", "community_before"} & report.keys()
    assert world.api.db.query("SELECT looks FROM usir_governance_reports") == [(None,)]


def test_the_report_is_taken_when_that_cannot_be_read(
    world: World, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    async def breaks(*_: Any) -> Any:
        raise RuntimeError("no state")

    looks(world, DM_CAROL, CAROL, displayname="客服小王")
    monkeypatch.setattr(world.governance.reports, "_looks", breaks)
    report_id = submitted(world, report_body(dm()))
    assert people(world, report_id) == [{"user_id": CAROL, "name": "客服小王"}]
    assert f"what those in report {report_id} look like" in caplog.text


def test_an_account_of_this_server_has_its_profile_too(world: World) -> None:
    """A private chat is deleted with the last one in it."""
    world.api.users[BOB] = FakeUser(displayname="阿波", avatar_url=OTHER_PICTURE)
    report_id = submitted(world, report_body(dm(DM_BOB, BOB)))
    profile = {"name": "阿波", "avatar": OTHER_PICTURE}
    assert people(world, report_id) == [{"user_id": BOB, **profile}]
    looks(world, DM_BOB, BOB, displayname="班长")
    there = {"user_id": BOB, "name": "班长", "before": [profile]}
    assert people(world, report_id) == [there]
    looks(world, DM_BOB, BOB, membership="leave")
    assert people(world, report_id) == [there]
    world.api.purge(DM_BOB)
    assert people(world, report_id) == [{"user_id": BOB, **profile}]


def test_nobody_is_asked_about_an_account_of_another_server(world: World) -> None:
    world.api.users[CAROL] = FakeUser(displayname="not what hs2 says")
    report_id = submitted(world, report_body(dm()))
    assert people(world, report_id) is None
    world.api.purge(DM_CAROL)
    assert people(world, report_id) is None


def test_everybody_in_it_but_who_reported(world: World) -> None:
    world.api.users[ALICE].displayname = "举报的人"
    world.api.users[DAVE].displayname = "大卫"
    world.api.member(LOCAL_SPACE, ALICE)
    world.api.member(LOCAL_CHAT, ALICE)
    target = community(LOCAL_SPACE, HERE)
    report_id = submitted(world, report_body(target, room(LOCAL_CHAT, "$local")))
    assert people(world, report_id) == [{"user_id": DAVE, "name": "大卫"}]


def test_what_the_others_cannot_see_either_is_left_out(world: World) -> None:
    report_id = submitted(world, report_body(dm()))
    for name, picture in (
        ("   ", "https://example.org/me.png"),
        ("", ""),
        (["客服小王"], {"url": PICTURE}),
        (None, f"mxc://{THERE}/../../etc"),
        (7, f"mxc://{THERE}/{'a' * 250}"),
    ):
        looks(world, DM_CAROL, CAROL, displayname=name, avatar_url=picture)
        assert people(world, report_id) is None, (name, picture)


def test_a_name_is_shown_as_the_database_could_keep_it(world: World) -> None:
    report_id = submitted(world, report_body(dm()))
    looks(world, DM_CAROL, CAROL, displayname="a\x00b" + "长" * 1000)
    name = "a\ufffdb" + "长" * (NAME_MAX - 3)
    assert people(world, report_id) == [{"user_id": CAROL, "name": name}]


def test_it_stays_with_every_answer_about_the_report(world: World) -> None:
    looks(world, DM_CAROL, CAROL, displayname="客服小王")
    report_id = submitted(world, report_body(dm()))
    seen = people(world, report_id)
    path = f"/reports/{report_id}/resolution"
    status, answer = world.admin("PUT", path, {"v": 1, "outcome": "no_action"})
    assert (status, answer["report"]["people"]) == (200, seen)
    status, answer = world.admin("DELETE", path)
    assert (status, answer["report"]["people"]) == (200, seen)


def test_all_of_it_is_deleted_with_the_content(world: World) -> None:
    """The room of the private chat is gone from the report then, and with that the name that
    counts in there."""
    world.api.users[BOB] = FakeUser(displayname="阿波")
    looks(world, DM_BOB, BOB, displayname="班长")
    card(world, SPACE, name="官方客服")
    chat = submitted(world, report_body(dm(DM_BOB, BOB), room(DM_BOB, "$bob")))
    space = submitted(world, report_body(community()))
    looks(world, DM_BOB, BOB, displayname="同学")
    card(world, SPACE, name="周末爬山")
    assert people(world, chat) == [{"user_id": BOB, "name": "同学", "before": [{"name": "班长"}]}]
    assert details(world, space)["community_before"] == {"name": "官方客服"}
    for report_id in (chat, space):
        status, _ = world.admin(
            "PUT", f"/reports/{report_id}/resolution", {"v": 1, "outcome": "action_taken"}
        )
        assert status == 200
    days = world.module.ctx.tunables.get(REPORT_RETENTION_DAYS)
    world.api.clock.advance(int(days) * DAY_MS + 1)
    resolve(world.module.ctx.tasks.run_now(PURGE_TASK))
    assert people(world, chat) == [{"user_id": BOB, "name": "阿波"}]
    assert "community_before" not in details(world, space)
    assert not {"班长", "官方客服"} & set(re.findall(r"[\u4e00-\u9fff]+", world.dump()))
