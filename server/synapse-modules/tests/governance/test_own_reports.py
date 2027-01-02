# SPDX-License-Identifier: AGPL-3.0-only
"""What whoever made a report learns about it: ``listOwnReports`` of client-governance.yaml
(R10-04)."""

from __future__ import annotations

import base64
import json
from dataclasses import replace
from typing import Any

import pytest
from wp10_report_fakes import (
    ALICE,
    BOB,
    CAROL,
    DIRECTORY_URL,
    DM_BOB,
    DM_CAROL,
    THERE,
    World,
    community,
    direct,
    dm,
    megolm,
    report_body,
    room,
)

from usir_synapse.common import constants
from usir_synapse.common.router import Group
from usir_synapse.common.testing import FakeRequest, resolve
from usir_synapse.governance.reports import PAGE_SIZE, PURGE_TASK, new_report_id

DAY_MS = 24 * 60 * 60 * 1000


@pytest.fixture
def world() -> World:
    return World()


def ask(world: World, user_id: str = ALICE, **query: str) -> tuple[int, dict[str, Any]]:
    request = FakeRequest(
        "GET",
        constants.HTTP_CLIENT_V1 + "/reports",
        access_token=world.tokens[user_id],
        query=query,
    )
    return world._dispatch(Group.CLIENT, request)


def own(world: World, user_id: str = ALICE, **query: str) -> list[dict[str, Any]]:
    status, answer = ask(world, user_id, **query)
    assert status == 200, answer
    return list(answer["items"])


def decided_ts(world: World, user_id: str = ALICE) -> int | None:
    """``getAccountStanding``: what the app asks every few minutes."""
    path = constants.HTTP_CLIENT_V1 + "/account/standing"
    request = FakeRequest("GET", path, access_token=world.tokens[user_id])
    status, answer = world._dispatch(Group.CLIENT, request)
    assert status == 200 and answer.keys() <= {"v", "report_decided_ts"}, answer
    return answer.get("report_decided_ts")


def submit(world: World, body: dict[str, Any], user_id: str = ALICE) -> str:
    status, answer = world.report(body, user_id=user_id)
    assert status == 200, answer
    return str(answer["report_id"])


def decide(world: World, report_id: str, outcome: str, note: str | None = None) -> None:
    body = {"v": 1, "outcome": outcome} | ({} if note is None else {"note": note})
    status, answer = world.admin("PUT", f"/reports/{report_id}/resolution", body)
    assert status == 200, answer


def test_whoever_reported_sees_what_the_operator_decided(world: World) -> None:
    body = report_body(community(), megolm("$a3"), comment="群里发辱骂")
    report_id = submit(world, body)
    waiting = {
        "report_id": report_id,
        "created_ts": world.api.clock.now_ms,
        "target": community(),
        "reason": "harassment",
        "recipients": [
            {"kind": "this_server"},
            {"kind": "community_server", "server_name": THERE},
            {"kind": "directory", "server_name": DIRECTORY_URL.removeprefix("https://")},
        ],
    }
    assert own(world) == [waiting]
    world.api.clock.advance(5000)
    decide(world, report_id, "action_taken", "停用了群主的账号")
    resolution = {"outcome": "action_taken", "ts": world.api.clock.now_ms}
    # Neither the note nor anything of the evidence.
    assert own(world) == [waiting | {"resolution": resolution}]


def test_the_app_hears_of_the_latest_decision(world: World) -> None:
    first, second = (submit(world, report_body(community(), comment=c)) for c in "ab")
    assert decided_ts(world) is None
    heard = []
    for report_id in (second, first, first):  # the last time, the operator has changed their mind
        world.api.clock.advance(1000)
        decide(world, report_id, "no_action")
        heard.append(decided_ts(world))
        assert heard[-1] == max(r["resolution"]["ts"] for r in own(world) if "resolution" in r)
    assert heard == sorted(set(heard))
    # One that is taken up again has no decision until the next one.
    world.admin("DELETE", f"/reports/{first}/resolution")
    assert decided_ts(world) == heard[0]
    # It is nobody else's business.
    assert decided_ts(world, BOB) is None


def test_the_recipients_are_those_the_app_was_told(world: World) -> None:
    for body in (
        report_body(community(), megolm("$a3")),
        report_body(community(), forward=False),
        report_body(dm(), direct(("reported", 1, "你等着"))),
        report_body(dm(DM_BOB, BOB), room(DM_BOB, "$bob")),
    ):
        _, taken = world.report(body)
        world.api.clock.advance(1)
        assert own(world)[0]["recipients"] == taken["recipients"]
        assert own(world)[0]["target"] == body["target"]


def test_a_report_taken_for_false_reads_as_nothing_found(world: World) -> None:
    ids = [submit(world, report_body(community(), comment=c)) for c in "ab"]
    for report_id, outcome in zip(ids, ("invalid", "no_action"), strict=True):
        decide(world, report_id, outcome, "滥用举报")
    assert [r["resolution"]["outcome"] for r in own(world)] == ["no_action"] * 2
    assert "滥用" not in json.dumps(own(world), ensure_ascii=False)


def test_a_report_taken_up_again_waits_again(world: World) -> None:
    report_id = submit(world, report_body(community()))
    decide(world, report_id, "no_action")
    world.admin("DELETE", f"/reports/{report_id}/resolution")
    assert "resolution" not in own(world)[0]
    decide(world, report_id, "action_taken")
    assert own(world)[0]["resolution"]["outcome"] == "action_taken"


def test_nobody_sees_what_others_reported(world: World) -> None:
    mine = submit(world, report_body(dm(DM_BOB, BOB), room(DM_BOB, "$bob")))
    theirs = submit(world, report_body(dm(DM_BOB, ALICE)), BOB)
    # And one that another server handed over: of nobody here.
    [report] = [r for r in resolve(stored(world)) if r.report_id == mine]
    inbound = replace(
        report,
        report_id=new_report_id(),
        origin="inbound",
        from_server=THERE,
        source_report_id=new_report_id(),
        reporter=None,
    )
    assert resolve(world.governance.reports.store.insert_inbound(inbound))
    assert [r["report_id"] for r in own(world)] == [mine]
    assert [r["report_id"] for r in own(world, BOB)] == [theirs]


def stored(world: World) -> Any:
    return world.governance.reports.store.page(None, None, None, (), None, PAGE_SIZE)


def test_a_report_leaves_the_list_when_who_reported_is_forgotten(world: World) -> None:
    done = submit(world, report_body(dm(DM_CAROL, CAROL), comment="一直骂我"))
    world.api.clock.advance(1)
    waiting = submit(world, report_body(community()))
    decide(world, done, "action_taken")
    world.api.clock.advance(90 * DAY_MS)
    resolve(world.module.ctx.tasks.run_now(PURGE_TASK))
    assert [r["report_id"] for r in own(world)] == [waiting, done]
    world.api.clock.advance(1)
    resolve(world.module.ctx.tasks.run_now(PURGE_TASK))
    assert [r["report_id"] for r in own(world)] == [waiting]
    assert decided_ts(world) is None


def test_the_newest_first_in_pages(world: World) -> None:
    world.allow_many()
    # Half of them in the same millisecond, where the number decides.
    bodies = [report_body(community(), comment=str(n)) for n in range(PAGE_SIZE + PAGE_SIZE // 2)]
    together = sorted(submit(world, body) for body in bodies[PAGE_SIZE:])
    later = []
    for body in bodies[:PAGE_SIZE]:
        world.api.clock.advance(1)
        later.append(submit(world, body))
        submit(world, body, BOB)
    expected = (together + later)[::-1]
    status, first = ask(world)
    assert status == 200
    assert [r["report_id"] for r in first["items"]] == expected[:PAGE_SIZE]
    _, second = ask(world, cursor=first["next_cursor"])
    assert [r["report_id"] for r in second["items"]] == expected[PAGE_SIZE:]
    assert "next_cursor" not in second


def encoded(raw: str) -> str:
    return base64.urlsafe_b64encode(raw.encode()).decode().rstrip("=")


@pytest.mark.parametrize(
    "cursor",
    [
        "",
        "!!!",
        encoded("now|r_" + "A" * 22),
        encoded("1"),
        encoded("1|r_short"),
        # Larger than what the database counts in.
        encoded("9" * 20 + "|r_" + "A" * 22),
        "A" * 401,
    ],
)
def test_a_cursor_that_is_none_is_refused(world: World, cursor: str) -> None:
    submit(world, report_body(community()))
    status, answer = ask(world, cursor=cursor)
    assert (status, answer["errcode"]) == (400, "M_INVALID_PARAM")


def test_a_suspended_account_may_ask(world: World) -> None:
    report_id = submit(world, report_body(community()))
    world.api.users[ALICE].suspended = True
    assert [r["report_id"] for r in own(world)] == [report_id]


def test_asking_needs_an_account_and_is_limited(world: World) -> None:
    request = FakeRequest("GET", constants.HTTP_CLIENT_V1 + "/reports")
    assert world._dispatch(Group.CLIENT, request)[0] == 401
    for _ in range(30):
        assert own(world) == []
    status, answer = ask(world)
    assert (status, answer["errcode"]) == (429, "M_LIMIT_EXCEEDED")
    assert own(world, BOB) == []  # per account
    world.api.clock.advance(1000)
    assert own(world) == []
