# SPDX-License-Identifier: AGPL-3.0-only
"""The reports of the admin API: listing, details, showing the evidence, resolving and
reopening, and deleting the content and the reporter after the retention period
(admin-governance.yaml, R03-15, R10-05)."""

from __future__ import annotations

import base64
import logging
from typing import Any

import pytest
from wp10_report_fakes import (
    ALICE,
    BOB,
    CAROL,
    CHANNEL,
    DM_BOB,
    DM_CAROL,
    HERE,
    OPEN,
    THERE,
    A,
    World,
    community,
    direct,
    dm,
    key_of,
    megolm,
    report_body,
    room,
)

from usir_synapse.common.error_codes import USIR_GOVERNANCE_REPORT_NOT_FOUND
from usir_synapse.common.testing import resolve
from usir_synapse.governance.reports import (
    PAGE_SIZE,
    PURGE_TASK,
    REPORT_RETENTION_DAYS,
    Report,
)

DAY_MS = 24 * 60 * 60 * 1000


@pytest.fixture
def world() -> World:
    return World()


def submit(world: World, body: dict[str, Any], **kwargs: Any) -> str:
    status, answer = world.report(body, **kwargs)
    assert status == 200, answer
    return str(answer["report_id"])


def encrypted_report(world: World) -> str:
    return submit(world, report_body(community(), megolm("$a3", "$a4"), comment="群里发辱骂"))


def get(world: World, report_id: str) -> dict[str, Any]:
    status, answer = world.admin("GET", f"/reports/{report_id}")
    assert status == 200, answer
    return dict(answer["report"])


def resolve_report(world: World, report_id: str, outcome: str, note: str | None = None) -> Any:
    body: dict[str, Any] = {"v": 1, "outcome": outcome}
    if note is not None:
        body["note"] = note
    return world.admin("PUT", f"/reports/{report_id}/resolution", body)


# ---- Details ------------------------------------------------------------------------------


def test_a_report_shows_the_check_results_without_content(world: World) -> None:
    report_id = encrypted_report(world)
    report = get(world, report_id)
    assert report["report_id"] == report_id
    assert report["origin"] == "local" and report["from_server"] == HERE
    assert report["created_ts"] == report["received_ts"]
    assert report["reporter"] == ALICE and report["comment"] == "群里发辱骂"
    assert report["target"] == community()
    assert report["reason"] == "harassment" and report["state"] == "open"
    assert report["listed"] is True
    assert report["evidence_count"] == 2 and report["verified_count"] == 2
    assert [e["event_id"] for e in report["evidence"]] == ["$a3", "$a4"]
    for evidence in report["evidence"]:
        assert evidence["status"] == "verified" and evidence["sender"] == CAROL
        assert "content" not in evidence and "event_type" not in evidence
        assert "message_key" not in evidence
    for absent in ("evidence_viewed_ts", "resolution", "source_report_id"):
        assert absent not in report


@pytest.mark.parametrize("report_id", ["r_" + "A" * 22, "r_short", "x" * 24, "r_" + "!" * 22])
def test_unknown_reports_are_not_found(world: World, report_id: str) -> None:
    for method, path, body in (
        ("GET", "", None),
        ("POST", "/decrypt", None),
        ("PUT", "/resolution", {"v": 1, "outcome": "no_action"}),
        ("DELETE", "/resolution", None),
    ):
        status, answer = world.admin(method, f"/reports/{report_id}{path}", body)
        assert (status, answer["errcode"]) == (404, USIR_GOVERNANCE_REPORT_NOT_FOUND)


def test_everything_needs_the_admin_session(world: World) -> None:
    report_id = encrypted_report(world)
    for method, path, body in (
        ("GET", "/reports", None),
        ("GET", f"/reports/{report_id}", None),
        ("POST", f"/reports/{report_id}/decrypt", None),
        ("PUT", f"/reports/{report_id}/resolution", {"v": 1, "outcome": "no_action"}),
        ("DELETE", f"/reports/{report_id}/resolution", None),
    ):
        for cookie in (None, "not-a-session"):
            status, _ = world.admin(method, path, body, cookie=cookie)
            assert status == 401
    assert get(world, report_id)["state"] == "open"
    assert "evidence_viewed_ts" not in get(world, report_id)


# ---- Showing the evidence -------------------------------------------------------------------


def test_decrypting_shows_the_content_and_is_recorded(world: World) -> None:
    report_id = encrypted_report(world)
    world.api.clock.advance(5000)
    status, answer = world.admin("POST", f"/reports/{report_id}/decrypt")
    assert status == 200
    evidence = answer["evidence"]
    assert [e["event_id"] for e in evidence] == ["$a3", "$a4"]
    assert evidence[0]["event_type"] == "m.room.message"
    assert evidence[0]["content"] == {"msgtype": "m.text", "body": "测试消息 3"}
    assert evidence[1]["content"]["body"] == "测试消息 4"
    assert all("message_key" not in e for e in evidence)
    assert get(world, report_id)["evidence_viewed_ts"] == world.api.clock.now_ms
    assert world.actions() == [("ak", "report.view_evidence", report_id, None)]


def test_decrypting_keeps_the_order_and_the_entries_without_content(world: World) -> None:
    body = report_body(
        dm(),
        room(DM_CAROL, "$carol", "$gone"),
        direct(("reported", 7, "你等着")),
    )
    report_id = submit(world, body)
    _, answer = world.admin("POST", f"/reports/{report_id}/decrypt")
    evidence = answer["evidence"]
    assert [e["status"] for e in evidence] == ["verified", "not_found", "unverified"]
    assert evidence[0]["content"]["body"] == "等着"
    assert "content" not in evidence[1]
    assert evidence[2] == {
        "type": "direct",
        "status": "unverified",
        "from": "reported",
        "ts": 7,
        "content": {"body": "你等着"},
    }


def test_nothing_to_show_is_not_recorded(world: World) -> None:
    report_id = submit(world, report_body(community(), megolm("$gone")))
    _, answer = world.admin("POST", f"/reports/{report_id}/decrypt")
    assert answer["evidence"][0]["status"] == "not_found"
    assert "evidence_viewed_ts" not in get(world, report_id)
    assert world.actions() == []


def test_content_sealed_with_another_key_is_not_shown(
    world: World, caplog: pytest.LogCaptureFixture
) -> None:
    report_id = encrypted_report(world)
    other = World(evidence_key=base64.b64encode(bytes(range(1, 33))).decode())
    row = resolve(world.governance.reports.store.get(report_id))
    resolve(other.governance.reports.store.insert(row))
    caplog.set_level(logging.WARNING)
    _, answer = other.admin("POST", f"/reports/{report_id}/decrypt")
    assert all("content" not in e for e in answer["evidence"])
    assert f"the evidence of report {report_id} cannot be opened" in caplog.text
    assert "测试消息" not in caplog.text


# ---- Resolving --------------------------------------------------------------------------


def test_resolving_and_reopening(world: World, caplog: pytest.LogCaptureFixture) -> None:
    caplog.set_level(logging.INFO)
    report_id = encrypted_report(world)
    status, answer = resolve_report(world, report_id, "action_taken", "暂停了对方的账号")
    assert status == 200
    report = answer["report"]
    assert report["state"] == "resolved"
    assert report["resolution"] == {
        "outcome": "action_taken",
        "note": "暂停了对方的账号",
        "ts": world.api.clock.now_ms,
    }
    assert get(world, report_id) == report
    # A later resolution replaces it.
    world.api.clock.advance(1000)
    _, answer = resolve_report(world, report_id, "invalid")
    assert answer["report"]["resolution"] == {"outcome": "invalid", "ts": world.api.clock.now_ms}
    status, answer = world.admin("DELETE", f"/reports/{report_id}/resolution")
    assert status == 200
    assert answer["report"]["state"] == "open" and "resolution" not in answer["report"]
    assert get(world, report_id) == answer["report"]
    # Reopening an open report changes nothing.
    assert (
        world.admin("DELETE", f"/reports/{report_id}/resolution")[1]["report"] == answer["report"]
    )
    assert world.actions() == [
        ("ak", "report.resolve", report_id, "暂停了对方的账号"),
        ("ak", "report.resolve", report_id, None),
        ("ak", "report.reopen", report_id, None),
    ]
    assert "暂停了对方的账号" not in caplog.text


@pytest.mark.parametrize(
    "body",
    [
        {"outcome": "no_action"},
        {"v": 2, "outcome": "no_action"},
        {"v": 1},
        {"v": 1, "outcome": "banned"},
        {"v": 1, "outcome": "no_action", "note": "x" * 1001},
        {"v": 1, "outcome": "no_action", "note": 3},
    ],
)
def test_bad_resolutions_are_refused(world: World, body: dict[str, Any]) -> None:
    report_id = encrypted_report(world)
    status, _ = world.admin("PUT", f"/reports/{report_id}/resolution", body)
    assert status == 400
    assert get(world, report_id)["state"] == "open"


# ---- Listing ----------------------------------------------------------------------------


def test_the_list_is_newest_first_in_pages(world: World) -> None:
    world.allow_many()
    ids = []
    for _ in range(PAGE_SIZE + 3):
        ids.append(submit(world, report_body(community())))
        world.api.clock.advance(1)
    status, first = world.admin("GET", "/reports")
    assert status == 200
    assert [r["report_id"] for r in first["items"]] == ids[::-1][:PAGE_SIZE]
    status, second = world.admin("GET", "/reports", query={"cursor": first["next_cursor"]})
    assert [r["report_id"] for r in second["items"]] == ids[::-1][PAGE_SIZE:]
    assert "next_cursor" not in second
    summary = first["items"][0]
    assert set(summary) == {
        "report_id",
        "origin",
        "from_server",
        "created_ts",
        "received_ts",
        "target",
        "reason",
        "state",
        "evidence_count",
        "verified_count",
        "listed",
    }


def test_reports_of_one_millisecond_are_paged_by_id(world: World) -> None:
    world.allow_many()
    ids = [submit(world, report_body(community())) for _ in range(PAGE_SIZE + 1)]
    _, first = world.admin("GET", "/reports")
    _, second = world.admin("GET", "/reports", query={"cursor": first["next_cursor"]})
    listed = [r["report_id"] for r in first["items"] + second["items"]]
    assert listed == sorted(ids, reverse=True)


def test_the_list_by_state_and_origin(world: World) -> None:
    done = encrypted_report(world)
    world.api.clock.advance(1)
    open_one = submit(world, report_body(dm(DM_BOB, BOB), room(DM_BOB, "$bob")))
    resolve_report(world, done, "no_action")

    def listed(**query: str) -> list[str]:
        status, answer = world.admin("GET", "/reports", query=query)
        assert status == 200
        return [r["report_id"] for r in answer["items"]]

    assert listed() == [open_one, done]
    assert listed(state="open") == [open_one]
    assert listed(state="resolved") == [done]
    assert listed(origin="local") == [open_one, done]
    assert listed(origin="inbound") == []
    assert listed(state="open", origin="local") == [open_one]


@pytest.mark.parametrize(
    "query",
    [
        {"state": "closed"},
        {"origin": "remote"},
        {"cursor": "!!!"},
        {"cursor": base64.urlsafe_b64encode(b"12|nope").decode().rstrip("=")},
        {"cursor": base64.urlsafe_b64encode(b"x|r_" + b"A" * 22).decode().rstrip("=")},
        {"cursor": "A" * 401},
    ],
)
def test_bad_list_queries_are_refused(world: World, query: dict[str, str]) -> None:
    status, answer = world.admin("GET", "/reports", query=query)
    assert (status, answer["errcode"]) == (400, "M_INVALID_PARAM")


# ---- The retention period of the content and the reporter --------------------------------


def purge(world: World, *report_ids: str) -> list[Report]:
    """The reports once the task has run."""
    resolve(world.module.ctx.tasks.run_now(PURGE_TASK))
    return [resolve(world.governance.reports.store.get(report_id)) for report_id in report_ids]


def test_the_content_and_the_reporter_go_after_the_retention_period(world: World) -> None:
    resolve(world.module.ctx.tunables.update({REPORT_RETENTION_DAYS: 30}))
    done = encrypted_report(world)
    still_open = submit(world, report_body(community(), room(OPEN, "$spam"), comment="广告"))
    resolve_report(world, done, "action_taken", "关闭了社群")
    world.api.clock.advance(30 * DAY_MS - 1)
    [kept] = purge(world, done)
    assert kept.content is not None
    assert (kept.reporter, kept.comment) == (ALICE, "群里发辱骂")
    world.api.clock.advance(2)
    gone, waiting = purge(world, done, still_open)
    assert (gone.content, gone.reporter, gone.comment) == (None, None, None)
    # What was reported, the results and the outcome stay.
    shown = get(world, done)
    assert "reporter" not in shown and "comment" not in shown
    assert (shown["target"], shown["reason"]) == (community(), "harassment")
    assert [e["status"] for e in shown["evidence"]] == ["verified", "verified"]
    assert (shown["resolution"]["outcome"], shown["resolution"]["note"]) == (
        "action_taken",
        "关闭了社群",
    )
    _, answer = world.admin("POST", f"/reports/{done}/decrypt")
    assert all("content" not in e for e in answer["evidence"])
    # Open reports keep it all, however old; reopening does not bring it back.
    assert waiting.content is not None
    assert (waiting.reporter, waiting.comment) == (ALICE, "广告")
    world.admin("DELETE", f"/reports/{done}/resolution")
    [reopened] = purge(world, done)
    assert (reopened.content, reopened.reporter, reopened.comment) == (None, None, None)


def test_a_report_without_content_forgets_the_reporter_too(world: World) -> None:
    """One whose evidence revealed nothing, and one without any."""
    reports = [
        submit(world, report_body(community(), room(CHANNEL, "$gone"))),
        submit(world, report_body(community())),
    ]
    for report_id in reports:
        resolve_report(world, report_id, "no_action")
    assert [(r.content, r.reporter) for r in purge(world, *reports)] == [(None, ALICE)] * 2
    world.api.clock.advance(90 * DAY_MS + 1)
    assert [r.reporter for r in purge(world, *reports)] == [None, None]


def test_the_retention_task_runs_hourly(world: World) -> None:
    assert any(c.desc == f"usir_{PURGE_TASK}" for c in world.api.looping_calls)


def test_a_report_seen_from_both_sides(world: World) -> None:
    """What the reporter is told and what the operator sees agree."""
    status, answer = world.report(report_body(community(), megolm("$a3"), room(CHANNEL, "$gone")))
    assert status == 200
    report = get(world, answer["report_id"])
    assert [(e.get("event_id"), e["status"]) for e in report["evidence"]] == [
        (e.get("event_id"), e["status"]) for e in answer["evidence"]
    ]
    assert report["target"]["community"]["server_name"] == THERE
    assert key_of(A, 3) not in str(report)
