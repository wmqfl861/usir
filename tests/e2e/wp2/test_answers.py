# SPDX-License-Identifier: AGPL-3.0-only
"""What an applicant answers is there only while they wait, on every server.

The community lives on hs1. While somebody waits, everyone in the space can read the answer,
on both servers. Once that is over nobody finds it any more, not even who comes in later, and
the applicant's own server, with nobody in the space, has it in its database no longer.
"""

from __future__ import annotations

import json

import pytest

from harness import Homeserver, User, q, tables_with, wait_for


def lets_in(owner: User, space_id: str, user: User) -> None:
    assert owner.act(space_id, "invite", user.user_id)[0] == 200
    via = owner.server.name
    wait_for(f"{user.user_id} in the space", lambda: user.join(space_id, via)[0] == 200)


def all_of_it(user: User, space_id: str) -> str:
    """All that somebody in the space can see of it."""
    room = f"/_matrix/client/v3/rooms/{q(space_id)}"
    paths = ("state", "members", "messages?dir=b&limit=1000")
    return json.dumps([user.ok("GET", f"{room}/{path}") for path in paths], ensure_ascii=False)


def test_nobody_finds_an_answer_once_the_application_is_over(
    hs1: Homeserver, hs2: Homeserver, stamp: str
) -> None:
    owner = hs1.login(f"owner{stamp}")
    space_id = owner.create_community(join_mode="approval")
    members = [server.login(f"member{stamp}") for server in (hs1, hs2)]
    for member in members:
        lets_in(owner, space_id, member)
    here, there = (server.login(f"rita{stamp}") for server in (hs1, hs2))
    answers = [f"我是 hs1 的 {stamp}", f"我是 hs2 的 {stamp}"]

    def found(user: User) -> list[str]:
        seen = all_of_it(user, space_id)
        return [answer for answer in answers if answer in seen]

    for applicant, answer in zip((here, there), answers, strict=True):
        assert applicant.knock(space_id, hs1.name, answer)[0] == 200
    for member in members:
        wait_for("both answers", lambda user=member: found(user) == answers)
    assert owner.act(space_id, "kick", here.user_id)[0] == 200
    lets_in(owner, space_id, there)
    for user in (*members, there):
        wait_for("the answers to go", lambda user=user: found(user) == [])
    for server in (hs1, hs2):
        late = server.login(f"late{stamp}")
        lets_in(owner, space_id, late)
        assert here.user_id in all_of_it(late, space_id)
        assert found(late) == []


@pytest.mark.parametrize("end", ["let in", "refused", "withdrawn"])
def test_the_applicants_own_server_forgets_it_as_well(
    hs1: Homeserver, hs2: Homeserver, stamp: str, end: str
) -> None:
    owner = hs1.login(f"owner{stamp}")
    space_id = owner.create_community(join_mode="approval")
    rita, answer = hs2.login(f"rita{stamp}"), f"a friend of {stamp}"
    assert rita.knock(space_id, hs1.name, answer)[0] == 200
    assert tables_with(hs2, {answer: [answer]}) == {answer: {"event_json"}}
    if end == "let in":
        assert owner.act(space_id, "invite", rita.user_id)[0] == 200
    else:
        if end == "refused":  # hs2 hears of it from the app, which hs1 tells
            assert owner.act(space_id, "kick", rita.user_id)[0] == 200
        assert rita.leave(space_id)[0] == 200
    wait_for("hs2 to forget it", lambda: tables_with(hs2, {answer: [answer]}) == {answer: set()})
