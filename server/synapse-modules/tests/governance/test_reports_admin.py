# SPDX-License-Identifier: AGPL-3.0-only
"""The reports of the admin API: listing, details, showing the evidence, resolving and
reopening, and deleting the content and the reporter after the retention period
(admin-governance.yaml, R03-15, R10-05)."""

from __future__ import annotations

import base64
import json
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
    LOCAL_SPACE,
    OPEN,
    OTHER_SPACE,
    SPACE,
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
    assert report["evidence_count"] == 2
    assert (report["verified_count"], report["verified_here_count"]) == (2, 2)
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
    for n in range(PAGE_SIZE + 3):
        ids.append(submit(world, report_body(community(), comment=str(n))))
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
        "verified_here_count",
        "listed",
    }


def test_reports_of_one_millisecond_are_paged_by_id(world: World) -> None:
    world.allow_many()
    bodies = [report_body(community(), comment=str(n)) for n in range(PAGE_SIZE + 1)]
    ids = [submit(world, body) for body in bodies]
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


def test_the_list_of_one_reason(world: World) -> None:
    """Such as those about harm to minors, which the operator looks at first."""
    ids = []
    for reason in ("minors", "spam", "a_word_of_tomorrow", "minors"):
        ids.append(submit(world, report_body(community(), reason=reason, comment=str(len(ids)))))
        world.api.clock.advance(1)
    first, _, of_tomorrow, last = ids
    resolve_report(world, first, "action_taken")

    def listed(**query: str) -> list[str]:
        status, answer = world.admin("GET", "/reports", query=query)
        assert status == 200
        return [r["report_id"] for r in answer["items"]]

    assert listed(reason="minors") == [last, first]
    assert listed(reason="minors", state="open") == [last]
    assert listed(reason="a_word_of_tomorrow") == [of_tomorrow]
    assert listed(reason="hate") == []
    for no_reason in ("", "Minors", "minors ", "x" * 33):
        status, answer = world.admin("GET", "/reports", query={"reason": no_reason})
        assert (status, answer["errcode"]) == (400, "M_INVALID_PARAM"), no_reason


def ids_about(world: World, subject: str, **query: str) -> list[str]:
    status, answer = world.admin("GET", "/reports", query={"about": subject, **query})
    assert status == 200, answer
    return [r["report_id"] for r in answer["items"]]


def test_the_list_about_one_community_or_account(world: World) -> None:
    of_space = encrypted_report(world)
    world.api.clock.advance(1)
    of_bob = submit(world, report_body(dm(DM_BOB, BOB), room(DM_BOB, "$bob")))
    world.api.clock.advance(1)
    of_space_again = submit(world, report_body(community()))
    world.api.clock.advance(1)
    of_carol = submit(world, report_body(dm(DM_CAROL, CAROL), direct(("reported", 1, "滚"))))
    resolve_report(world, of_space, "no_action")
    # Whatever became of them, newest first, unless one state is asked for.
    assert ids_about(world, SPACE) == [of_space_again, of_space]
    assert ids_about(world, SPACE, state="open") == [of_space_again]
    assert ids_about(world, SPACE, state="resolved", origin="local") == [of_space]
    assert ids_about(world, BOB) == [of_bob]
    assert ids_about(world, OTHER_SPACE) == []
    # Carol was reported herself, and she wrote what was reported in the community.
    assert ids_about(world, CAROL) == [of_carol, of_space]


def test_whoever_reports_is_not_found_by_it(world: World) -> None:
    """The list says who was reported how often. It is no register of who reports."""
    encrypted_report(world)
    submit(world, report_body(dm(DM_BOB, BOB), room(DM_BOB, "$bob")))
    submit(world, report_body(dm(DM_CAROL, CAROL), direct(("reporter", 1, "你好"))))
    assert ids_about(world, ALICE) == []


def test_an_account_is_found_once_the_content_is_deleted(world: World) -> None:
    resolve(world.module.ctx.tunables.update({REPORT_RETENTION_DAYS: 30}))
    ids = [encrypted_report(world)]
    world.api.clock.advance(1)
    ids.append(submit(world, report_body(dm(DM_CAROL, CAROL), direct(("reported", 1, "滚")))))
    for report_id in ids:
        resolve_report(world, report_id, "action_taken")
    world.api.clock.advance(30 * DAY_MS + 1)
    assert all(report.content is None for report in purge(world, *ids))
    assert ids_about(world, CAROL) == ids[::-1]


@pytest.mark.parametrize(
    ("column", "stored"),
    [
        ("target", {"kind": "dm", "room_id": "!r:x"}),
        ("evidence", [{"type": "megolm", "status": "verified", "event_id": "$a"}]),
    ],
)
def test_another_account_with_nearly_the_same_name_is_not_meant(
    world: World, column: str, stored: Any
) -> None:
    others = ("@axb:hs2.usir.test", "@A_B:hs2.usir.test", "@a_b:hs2.usir.test.example")
    for user_id in (*others, 'x","sender":"@a_b:hs2.usir.test'):
        report_id = submit(world, report_body(community(), comment=user_id))
        named = (
            {**stored, "user_id": user_id}
            if column == "target"
            else [{**stored[0], "sender": user_id}]
        )
        update = f"UPDATE usir_governance_reports SET {column} = ? WHERE report_id = ?"  # noqa: S608
        text = json.dumps(named, ensure_ascii=False, separators=(",", ":"))
        world.api.db.query(update, (text, report_id))
    assert ids_about(world, "@a_b:hs2.usir.test") == []
    assert len(ids_about(world, "@axb:hs2.usir.test")) == 1


def test_the_list_about_one_community_is_paged(world: World) -> None:
    world.allow_many()
    ids = []
    for n in range(PAGE_SIZE + 2):
        ids.append(submit(world, report_body(community(), comment=str(n))))
        submit(world, report_body(community(LOCAL_SPACE, HERE)))
        world.api.clock.advance(1)
    _, first = world.admin("GET", "/reports", query={"about": SPACE})
    query = {"about": SPACE, "cursor": first["next_cursor"]}
    _, second = world.admin("GET", "/reports", query=query)
    assert [r["report_id"] for r in first["items"] + second["items"]] == ids[::-1]
    assert "next_cursor" not in second


@pytest.mark.parametrize(
    "query",
    [
        {"state": "closed"},
        {"origin": "remote"},
        {"about": ""},
        {"about": "carol"},
        {"about": "#games:hs2.usir.test"},
        {"about": "@carol"},
        {"about": "@" + "c" * 250 + ":hs2.usir.test"},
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


def test_nothing_of_a_private_chats_report_leads_to_who_reported(world: World) -> None:
    """The room has two members, so its number names the reporter, and so do the numbers of
    its events and when they were sent: they lead to the room."""
    report_id = submit(
        world,
        report_body(
            dm(DM_BOB, BOB),
            room(DM_BOB, "$bob", "$gone"),
            direct(
                ("reported", 1_700_000_000_123, "滚"),
                ("reporter", 1_700_000_000_456, "别来了"),
            ),
            comment="天天骂我",
        ),
    )
    assert all(word in world.dump() for word in (ALICE, DM_BOB, "$bob", "1700000000123"))
    before = get(world, report_id)
    resolve_report(world, report_id, "action_taken", "暂停了账号")
    world.api.clock.advance(90 * DAY_MS + 1)
    purge(world, report_id)

    left = world.dump()
    sent = str(world.api.events["$bob"]["origin_server_ts"])
    for word in (ALICE, DM_BOB, "$bob", "$gone", sent, "1700000000123", "1700000000456"):
        assert word not in left
    shown = get(world, report_id)
    assert shown["target"] == {"kind": "dm", "user_id": BOB}
    assert shown["evidence"] == [
        {"type": "room", "status": "verified", "verified_by": HERE},
        {"type": "room", "status": "not_found", "verified_by": HERE},
        {"type": "direct", "status": "unverified", "from": "reported"},
        {"type": "direct", "status": "unverified", "from": "reporter"},
    ]
    for same in ("reason", "created_ts", "evidence_count", "verified_count", "handed_over"):
        assert shown[same] == before[same]
    assert shown["resolution"]["note"] == "暂停了账号"
    _, answer = world.admin("GET", "/reports")
    assert [r["target"] for r in answer["items"]] == [{"kind": "dm", "user_id": BOB}]
    _, answer = world.admin("POST", f"/reports/{report_id}/decrypt")
    assert answer["evidence"] == shown["evidence"]
    # Reopened and resolved again, there is nothing more to forget and nothing comes back.
    world.admin("DELETE", f"/reports/{report_id}/resolution")
    assert get(world, report_id)["target"] == {"kind": "dm", "user_id": BOB}
    resolve_report(world, report_id, "no_action")
    world.api.clock.advance(90 * DAY_MS + 1)
    purge(world, report_id)
    assert get(world, report_id)["evidence"] == shown["evidence"]


def test_reports_forgotten_by_an_earlier_version_are_taken_again(world: World) -> None:
    """It deleted the content, the reporter and the comment, and left the room."""
    report_id = submit(world, report_body(dm(DM_BOB, BOB), room(DM_BOB, "$bob")))
    resolve_report(world, report_id, "no_action")
    world.api.clock.advance(90 * DAY_MS + 1)
    world.api.db.query(
        "UPDATE usir_governance_reports SET content = NULL, reporter = NULL, comment = NULL"
    )
    assert DM_BOB in world.dump()
    purge(world, report_id)
    assert DM_BOB not in world.dump() and "$bob" not in world.dump()


def test_more_reports_than_one_round_takes_are_all_forgotten(
    world: World, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    monkeypatch.setattr("usir_synapse.governance.reports.FORGET_BATCH", 2)
    ids = [submit(world, report_body(community(), comment=str(n))) for n in range(5)]
    for report_id in ids[1:]:
        resolve_report(world, report_id, "no_action")
    world.api.clock.advance(90 * DAY_MS + 1)
    with caplog.at_level(logging.INFO, logger="usir_synapse.governance.reports"):
        left = purge(world, *ids)
        purge(world)
    assert [r.reporter for r in left] == [ALICE, None, None, None, None]
    assert [r.message for r in caplog.records if "deleted" in r.message] == [
        "deleted the content and the reporter of 4 resolved reports"
    ]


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
