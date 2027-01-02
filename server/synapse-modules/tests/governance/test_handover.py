# SPDX-License-Identifier: AGPL-3.0-only
"""Reports handed over between servers and to the directory (R10-04, AC7): the
announcement, the one-time pickup, and the receiving server's own check."""

from __future__ import annotations

import json
import logging
import tomllib
from pathlib import Path
from typing import Any

import pytest
from twisted.internet import defer
from wp10_handover_fakes import PEER_ADDRESS, Directory, Network, Slow, servers, start
from wp10_report_fakes import (
    ALICE,
    CAROL,
    DM_BOB,
    DM_CAROL,
    HERE,
    LOCAL_SPACE,
    OPEN,
    OTHER_ROOM,
    SOME_KEY,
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
    rid,
    room,
)

from usir_synapse.common import constants
from usir_synapse.common.error_codes import (
    USIR_GOVERNANCE_PICKUP_TOKEN_INVALID,
    USIR_GOVERNANCE_SERVER_BLOCKED,
)
from usir_synapse.common.migrations import migrate, package_migrations
from usir_synapse.common.ratelimit import Limit
from usir_synapse.common.router import Group
from usir_synapse.common.testing import FakeModuleApi, FakeRequest, resolve
from usir_synapse.governance import handover
from usir_synapse.governance.callers import Budget, Caller
from usir_synapse.governance.evidence import CONTENT_MAX
from usir_synapse.governance.handover import (
    ANNOUNCE_PATH,
    CHECKS_MS,
    EAGER_MS,
    FIRST_RETRY_MS,
    HAND_OVER_MS,
    INBOUND_FETCHES,
    INBOUND_WAITING_PER_CALLER,
    PICKUP_WAIT_MS,
    SLOW_MS,
    TASK_INTERVAL_MS,
    TTL_MS,
    CopyInvalid,
    HandoverStore,
    PeerError,
    new_token,
    parse_copy,
    pickup_path,
)
from usir_synapse.governance.reports import PURGE_TASK, REPORT_RETENTION_DAYS, new_report_id

ROOT = Path(__file__).resolve().parents[4]
DIRECTORY_NAME = "directory.usir.test"
ANNOUNCE = constants.HTTP_PUBLIC_V1 + "/reports/inbound"
DAY_MS = 24 * 60 * 60 * 1000


@pytest.fixture
def net() -> tuple[World, World, Network, Directory]:
    return servers()


def plain(index: int) -> dict[str, Any]:
    message = next(m for m in A["messages"] if m["index"] == index)
    return dict(json.loads(message["plaintext"]))


def public(world: World, path: str, body: Any, address: str = PEER_ADDRESS) -> tuple[int, Any]:
    request = FakeRequest(
        "POST",
        path,
        json_body=body,
        headers={"Content-Type": "application/json"},
        client_address=address,
    )
    return world._dispatch(Group.PUBLIC, request)


def inbound(world: World) -> list[dict[str, Any]]:
    status, answer = world.admin("GET", "/reports", query={"origin": "inbound"})
    assert status == 200
    return list(answer["items"])


def details(world: World, report_id: str) -> dict[str, Any]:
    status, answer = world.admin("GET", f"/reports/{report_id}")
    assert status == 200
    return dict(answer["report"])


def handed_over(world: World, report_id: str) -> list[tuple[str, str, str]]:
    return [
        (h["kind"], h["server_name"], h["state"]) for h in details(world, report_id)["handed_over"]
    ]


def submit(world: World, body: dict[str, Any]) -> str:
    status, answer = world.report(body)
    assert status == 200, answer
    return str(answer["report_id"])


def tick(world: World) -> None:
    """The periodic task, and the announcements it sets off."""
    resolve(world.governance.handovers.run())
    world.api.advance(0)


def after(ms: int, world: World, network: Network) -> None:
    """So much later: the periodic task, and what comes of it on both servers."""
    world.api.clock.advance(ms)
    tick(world)
    network.settle()


# ---- AC7: the community's server gets the report and its evidence ----------------------


def test_the_communitys_server_gets_the_report_and_checks_it_itself(net: Any) -> None:
    hs1, hs2, network, _ = net
    report_id = submit(
        hs1,
        report_body(community(), megolm("$a3", "$a4"), room(OPEN, "$spam"), comment="群主骂人"),
    )
    network.settle()
    [summary] = inbound(hs2)
    assert summary["origin"] == "inbound"
    assert summary["from_server"] == HERE
    assert summary["target"] == community()
    assert (summary["verified_count"], summary["verified_here_count"]) == (3, 3)
    report = details(hs2, summary["report_id"])
    assert report["source_report_id"] == report_id
    assert report["comment"] == "群主骂人"
    assert "reporter" not in report
    assert "handed_over" not in report
    # hs2 checked the events against its own copy, with the handed-over keys.
    assert [(e["event_id"], e["status"], e["verified_by"]) for e in report["evidence"]] == [
        ("$a3", "verified", THERE),
        ("$a4", "verified", THERE),
        ("$spam", "verified", THERE),
    ]
    assert all("message_key" not in e and "content" not in e for e in report["evidence"])
    status, shown = hs2.admin("POST", f"/reports/{summary['report_id']}/decrypt")
    assert status == 200
    assert [e["content"] for e in shown["evidence"]] == [
        plain(3)["content"],
        plain(4)["content"],
        {"msgtype": "m.text", "body": "加我领红包"},
    ]
    assert handed_over(hs1, report_id) == [
        ("community_server", THERE, "picked_up"),
        ("directory", DIRECTORY_NAME, "pending"),
    ]


def test_the_copy_never_names_the_reporter(net: Any) -> None:
    hs1, hs2, network, _ = net
    submit(hs1, report_body(community(), megolm("$a3"), comment="举报理由"))
    submit(hs1, report_body(dm(), room(DM_CAROL, "$carol")))
    network.settle()
    copies = [answer for answer in network.answers if "report" in answer]
    assert len(copies) == 2
    assert ALICE not in json.dumps(copies)
    assert ALICE not in hs2.dump()


def test_the_other_accounts_server_gets_a_private_chat_report(net: Any) -> None:
    hs1, hs2, network, _ = net
    report_id = submit(
        hs1,
        report_body(
            dm(), room(DM_CAROL, "$carol"), direct(("reported", 1_700_000_000_000, "等着瞧"))
        ),
    )
    network.settle()
    [summary] = inbound(hs2)
    report = details(hs2, summary["report_id"])
    assert report["target"] == dm()
    assert [(e["type"], e["status"], e.get("verified_by")) for e in report["evidence"]] == [
        ("room", "verified", THERE),
        ("direct", "unverified", None),
    ]
    _, shown = hs2.admin("POST", f"/reports/{summary['report_id']}/decrypt")
    assert shown["evidence"][1]["content"] == {"body": "等着瞧"}
    assert handed_over(hs1, report_id) == [("peer_server", THERE, "picked_up")]


def test_an_account_that_left_the_chat_since_is_still_reported_to_its_server(net: Any) -> None:
    hs1, hs2, network, _ = net
    hs2.api.member(DM_CAROL, CAROL, "leave")
    assert DM_CAROL not in hs2.api.state  # both are out: hs2 has forgotten the room's state
    submit(hs1, report_body(dm(), room(DM_CAROL, "$carol")))
    network.settle()
    [summary] = inbound(hs2)
    [evidence] = details(hs2, summary["report_id"])["evidence"]
    assert (evidence["status"], evidence["verified_by"]) == ("verified", THERE)


def test_a_dissolved_communitys_server_takes_reports_while_its_space_is_there(net: Any) -> None:
    """It deletes the channels some minutes after the end, the space some days later. The
    other servers still have the messages, and their check counts for what is gone."""
    hs1, hs2, network, _ = net
    hs2.dissolve(SPACE)
    hs2.api.purge(OPEN)
    body = report_body(community(), megolm("$a3"), room(OPEN, "$spam", "$gone"))
    report_id = submit(hs1, body)
    network.settle()
    [summary] = inbound(hs2)
    report = details(hs2, summary["report_id"])
    assert [(e["event_id"], e["status"], e["verified_by"]) for e in report["evidence"]] == [
        ("$a3", "verified", THERE),
        ("$spam", "verified", HERE),
        ("$gone", "not_found", HERE),
    ]
    # One is hs2's own finding, the other only hs1's word: the list tells them apart.
    assert (summary["verified_count"], summary["verified_here_count"]) == (2, 1)
    _, shown = hs2.admin("POST", f"/reports/{summary['report_id']}/decrypt")
    assert shown["evidence"][1]["content"] == {"msgtype": "m.text", "body": "加我领红包"}
    assert ("community_server", THERE, "picked_up") in handed_over(hs1, report_id)
    hs2.api.purge(SPACE)
    submit(hs1, body)
    network.settle()
    assert len(inbound(hs2)) == 1  # nothing of it is left there


def test_the_comment_goes_with_the_content_and_the_report_stays_known(net: Any) -> None:
    """After the retention period, on the server that got the report as on the reporter's.
    It still counts as here, so that nobody can have it fetched once more."""
    hs1, hs2, network, _ = net
    report_id = submit(hs1, report_body(community(), megolm("$a3"), comment="群主骂人"))
    network.settle()
    [summary] = inbound(hs2)
    path = f"/reports/{summary['report_id']}"
    assert details(hs2, summary["report_id"])["comment"] == "群主骂人"
    hs2.admin("PUT", f"{path}/resolution", {"v": 1, "outcome": "action_taken"})
    hs2.api.clock.advance(90 * DAY_MS + 1)
    resolve(hs2.module.ctx.tasks.run_now(PURGE_TASK))
    report = details(hs2, summary["report_id"])
    assert "comment" not in report
    assert report["source_report_id"] == report_id
    _, shown = hs2.admin("POST", f"{path}/decrypt")
    assert "content" not in shown["evidence"][0]
    assert resolve(hs2.governance.reports.store.has_source(HERE, report_id))


def test_the_receiving_server_forgets_the_room_of_a_private_chat_too(net: Any) -> None:
    """It never had the reporter, but the room has one member besides the reported one."""
    hs1, hs2, network, _ = net
    submit(hs1, report_body(dm(), room(DM_CAROL, "$carol"), comment="骂人"))
    network.settle()
    [summary] = inbound(hs2)
    path = f"/reports/{summary['report_id']}"
    hs2.admin("PUT", f"{path}/resolution", {"v": 1, "outcome": "no_action"})
    hs2.api.clock.advance(90 * DAY_MS + 1)
    assert DM_CAROL in hs2.dump()
    resolve(hs2.module.ctx.tasks.run_now(PURGE_TASK))
    assert DM_CAROL not in hs2.dump() and "$carol" not in hs2.dump()
    report = details(hs2, summary["report_id"])
    assert report["target"] == {"kind": "dm", "user_id": CAROL}
    assert report["evidence"] == [{"type": "room", "status": "verified", "verified_by": THERE}]


def test_a_report_stays_whole_until_its_recipient_has_it(net: Any) -> None:
    """Even one that is resolved at once on a server that keeps nothing afterwards: the
    recipient gets the room and what was said, or nothing of use."""
    hs1, hs2, network, _ = net
    resolve(hs1.module.ctx.tunables.update({REPORT_RETENTION_DAYS: 0}))
    hs1.api.clock.advance(7 * DAY_MS)  # until the lower number counts
    network.down.add(THERE)
    about = dm(), room(DM_CAROL, "$carol")
    ids = [submit(hs1, report_body(*about, comment=str(n))) for n in range(2)]
    network.settle()

    def forget(report_id: str) -> Any:
        hs1.admin("PUT", f"/reports/{report_id}/resolution", {"v": 1, "outcome": "no_action"})
        hs1.api.clock.advance(1)
        resolve(hs1.module.ctx.tasks.run_now(PURGE_TASK))
        return details(hs1, report_id)["target"]

    assert forget(ids[0]) == dm()
    network.down.clear()
    after(FIRST_RETRY_MS, hs1, network)
    assert [r["target"] for r in inbound(hs2)] == [dm(), dm()]
    # Picked up, but it comes once more if they did not arrive, until it says they did.
    assert forget(ids[0]) == forget(ids[1]) == dm()
    after(PICKUP_WAIT_MS, hs1, network)
    assert forget(ids[0]) == forget(ids[1]) == {"kind": "dm", "user_id": CAROL}

    network.down.add(THERE)
    late = submit(hs1, report_body(dm(), room(DM_CAROL, "$carol")))
    network.settle()
    after(HAND_OVER_MS - TASK_INTERVAL_MS, hs1, network)
    assert forget(late) == dm()
    after(TASK_INTERVAL_MS, hs1, network)
    assert forget(late) == {"kind": "dm", "user_id": CAROL}


def test_not_forwarded_neither_server_gets_it_the_directory_still_does(net: Any) -> None:
    hs1, hs2, network, directory = net
    community_report = submit(hs1, report_body(community(), forward=False))
    dm_report = submit(hs1, report_body(dm(), forward=False))
    network.settle()
    assert inbound(hs2) == []
    assert [a["report_id"] for a in directory.announced] == [community_report]
    assert handed_over(hs1, community_report) == [("directory", DIRECTORY_NAME, "pending")]
    assert handed_over(hs1, dm_report) == []


def test_reports_that_stay_here_are_not_handed_over(net: Any) -> None:
    hs1, _, network, directory = net
    report_id = submit(hs1, report_body(dm(DM_BOB, f"@bob:{HERE}"), room(DM_BOB, "$bob")))
    network.settle()
    assert network.sent == [] and directory.announced == []
    assert handed_over(hs1, report_id) == []


# ---- The pickup -------------------------------------------------------------------------


def directory_pickup(hs1: World, directory: Directory, index: int = -1) -> tuple[int, Any]:
    announced = directory.announced[index]
    return public(
        hs1,
        pickup_path(announced["report_id"]),
        {"v": 1, "pickup_token": announced["pickup_token"]},
    )


def test_the_directory_is_told_and_its_copy_has_no_keys(net: Any) -> None:
    hs1, _, network, directory = net
    report_id = submit(hs1, report_body(community(), megolm("$a3"), room(OPEN, "$spam")))
    network.settle()
    [announced] = directory.announced
    assert announced == {
        "v": 1,
        "report_id": report_id,
        "from_server": HERE,
        "pickup_token": announced["pickup_token"],
    }
    status, answer = directory_pickup(hs1, directory)
    assert status == 200
    copy = answer["report"]
    assert copy["report_id"] == report_id
    assert copy["from_server"] == HERE
    assert copy["listed"] is True
    assert "reporter" not in copy and ALICE not in json.dumps(copy)
    assert [e["status"] for e in copy["evidence"]] == ["verified", "verified"]
    assert all("message_key" not in e for e in copy["evidence"])
    assert copy["evidence"][0]["content"] == plain(3)["content"]
    assert copy["evidence"][0]["event_type"] == "m.room.message"
    assert handed_over(hs1, report_id)[1] == ("directory", DIRECTORY_NAME, "picked_up")


def test_a_token_works_once(net: Any) -> None:
    hs1, _, network, directory = net
    submit(hs1, report_body(community(), forward=False))
    network.settle()
    assert directory_pickup(hs1, directory)[0] == 200
    status, answer = directory_pickup(hs1, directory)
    assert (status, answer["errcode"]) == (403, USIR_GOVERNANCE_PICKUP_TOKEN_INVALID)


def test_wrong_tokens_old_tokens_and_unknown_reports_answer_alike(net: Any) -> None:
    hs1, _, network, directory = net
    report_id = submit(hs1, report_body(community(), forward=False))
    network.settle()
    token = directory.announced[0]["pickup_token"]
    for path, body in (
        (pickup_path(report_id), {"v": 1, "pickup_token": new_token()}),
        (pickup_path(new_report_id()), {"v": 1, "pickup_token": token}),
        (pickup_path("r_not-a-report"), {"v": 1, "pickup_token": token}),
    ):
        status, answer = public(hs1, path, body)
        assert (status, answer["errcode"]) == (403, USIR_GOVERNANCE_PICKUP_TOKEN_INVALID)
    hs1.api.clock.advance(TTL_MS)
    status, answer = directory_pickup(hs1, directory)
    assert (status, answer["errcode"]) == (403, USIR_GOVERNANCE_PICKUP_TOKEN_INVALID)
    # It is told again, with a token that works, and the old one does not for all that.
    after(0, hs1, network)
    status, answer = directory_pickup(hs1, directory, 0)
    assert (status, answer["errcode"]) == (403, USIR_GOVERNANCE_PICKUP_TOKEN_INVALID)
    assert handed_over(hs1, report_id) == [("directory", DIRECTORY_NAME, "pending")]
    assert directory_pickup(hs1, directory)[0] == 200
    assert handed_over(hs1, report_id) == [("directory", DIRECTORY_NAME, "picked_up")]


@pytest.mark.parametrize(
    "body",
    [{}, {"v": 1}, {"v": 1, "pickup_token": "short"}, {"v": 2, "pickup_token": "a" * 43}],
)
def test_a_pickup_needs_a_token(net: Any, body: dict[str, Any]) -> None:
    hs1, _, _, _ = net
    status, _ = public(hs1, pickup_path(new_report_id()), body)
    assert status == 400


def test_pickups_are_limited_per_address(net: Any, monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(handover, "PICKUP_LIMIT", Limit(per_second=1.0, burst=30))
    hs1, _, _, _ = net
    body = {"v": 1, "pickup_token": new_token()}
    statuses = [public(hs1, pickup_path(new_report_id()), body)[0] for _ in range(31)]
    assert statuses[:30] == [403] * 30
    assert statuses[30] == 429


def test_a_recipient_has_more_pickups_than_others_can_make_it_ask_for() -> None:
    """It asks here for every announcement in this server's name that it takes, forged ones
    too: as many as this module and the directory take in the name of one server."""
    config = ROOT / "server" / "directory" / "config" / "example.toml"
    hourly = tomllib.loads(config.read_text(encoding="utf-8"))["reports"]["per_server_per_hour"]
    directory = Limit(per_second=hourly / 3600, burst=hourly)
    for taken in (handover.INBOUND_SERVER_LIMIT, directory):
        assert handover.PICKUP_LIMIT.burst > taken.burst
        assert handover.PICKUP_LIMIT.per_second > taken.per_second


def test_no_token_is_ever_in_a_path(net: Any) -> None:
    hs1, _, network, _ = net
    submit(hs1, report_body(community(), megolm("$a3")))
    submit(hs1, report_body(dm(), room(DM_CAROL, "$carol")))
    network.settle()
    tokens = [body["pickup_token"] for _, _, _, body in network.sent if "pickup_token" in body]
    assert len(tokens) == 4  # two announcements, two pickups
    assert not any(token in path for token in tokens for _, _, path, _ in network.sent)


# ---- The message keys -------------------------------------------------------------------


def test_keys_go_with_the_pickup_of_the_server_holding_the_room(net: Any) -> None:
    hs1, _, network, directory = net
    report_id = submit(hs1, report_body(community(), megolm("$a3")))
    assert hs1.governance.handovers.holds_keys(report_id)
    network.settle()
    assert not hs1.governance.handovers.holds_keys(report_id)
    # The directory's copy, after that, has none either.
    _, answer = directory_pickup(hs1, directory)
    assert "message_key" not in answer["report"]["evidence"][0]


def test_each_event_is_handed_over_with_its_own_key(net: Any) -> None:
    hs1, hs2, network, _ = net
    # $a4 with the key of $a3: hs1's result is hs2's, too.
    entry = megolm("$a3", "$gone", "$a4", keys={"$a4": key_of(A, 3)})
    submit(hs1, report_body(community(), entry, room(OPEN, "$spam")))
    network.settle()
    [copy] = [answer["report"] for answer in network.answers if "report" in answer]
    assert [e.get("message_key") for e in copy["evidence"]] == [
        key_of(A, 3),
        SOME_KEY,
        key_of(A, 3),
        None,
    ]
    [summary] = inbound(hs2)
    evidence = details(hs2, summary["report_id"])["evidence"]
    assert [(e["status"], e.get("failure"), e["verified_by"]) for e in evidence] == [
        ("verified", None, THERE),
        ("not_found", None, THERE),
        ("failed", "bad_mac", THERE),
        ("verified", None, THERE),
    ]


def test_keys_go_when_the_hour_is_over(net: Any) -> None:
    hs1, hs2, network, _ = net
    network.down.add(THERE)
    report_id = submit(hs1, report_body(community(), megolm("$a3"), forward=True))
    network.settle()
    hs1.api.clock.advance(TTL_MS - 1)
    tick(hs1)  # announced with another token, which lives longer than they do
    assert hs1.governance.handovers.holds_keys(report_id)
    hs1.api.clock.advance(1)
    assert not hs1.governance.handovers.holds_keys(report_id)
    tick(hs1)  # gone, and not only held back
    assert hs1.governance.handovers._pending[report_id].keys == []
    # The report still gets there, and this server's results with it.
    network.down.clear()
    after(SLOW_MS, hs1, network)
    [summary] = inbound(hs2)
    [entry] = details(hs2, summary["report_id"])["evidence"]
    assert (entry["status"], entry["verified_by"]) == ("verified", HERE)


def test_a_late_pickup_does_not_find_the_keys_before_they_are_cleared_away(net: Any) -> None:
    """The task that clears them away runs every half minute."""
    hs1, _, network, _ = net
    network.down.add(HERE)
    submit(hs1, report_body(community(), megolm("$a3")))
    network.settle()
    hs1.api.clock.advance(TTL_MS - 1)
    tick(hs1)  # with a new token, good for another hour
    hs1.api.clock.advance(1)
    network.down.clear()
    [body] = [b for _, to, path, b in network.sent if (to, path) == (THERE, ANNOUNCE)][-1:]
    status, answer = public(
        hs1, pickup_path(body["report_id"]), {"v": 1, "pickup_token": body["pickup_token"]}
    )
    assert status == 200
    [entry] = answer["report"]["evidence"]
    assert entry["status"] == "verified" and "message_key" not in entry


def test_keys_never_reach_the_database(net: Any) -> None:
    hs1, hs2, network, _ = net
    submit(hs1, report_body(community(), megolm("$a3")))
    network.settle()
    for world in (hs1, hs2):
        assert key_of(A, 3) not in world.dump()


# ---- Announcing: retries, giving up, restarts --------------------------------------------


def test_an_unreachable_server_is_asked_again_with_backoff(net: Any) -> None:
    hs1, hs2, network, _ = net
    network.down.add(THERE)
    report_id = submit(hs1, report_body(dm(), room(DM_CAROL, "$carol")))
    network.settle()

    def asked() -> int:
        return sum(1 for _, to, _, _ in network.sent if to == THERE)

    assert asked() == 1
    hs1.api.clock.advance(29_000)
    tick(hs1)
    assert asked() == 1
    hs1.api.clock.advance(1_000)
    tick(hs1)
    assert asked() == 2  # 30 s after the first
    hs1.api.clock.advance(59_000)
    tick(hs1)
    assert asked() == 2
    network.down.clear()
    hs1.api.clock.advance(1_000)
    tick(hs1)
    network.settle()
    assert len(inbound(hs2)) == 1
    assert handed_over(hs1, report_id) == [("peer_server", THERE, "picked_up")]


def announcements(network: Network) -> list[str]:
    """The tokens of the announcements that went to the other server."""
    return [b["pickup_token"] for _, to, path, b in network.sent if (to, path) == (THERE, ANNOUNCE)]


@pytest.mark.parametrize("restarted", ["nobody", HERE, THERE])
def test_a_report_that_was_not_picked_up_is_announced_again(net: Any, restarted: str) -> None:
    """The other server took the announcement, but this one could not be reached when it
    came for the report: it forgets the announcement then, as it does when it restarts."""
    hs1, hs2, network, _ = net
    network.down.add(HERE)
    report_id = submit(hs1, report_body(dm(), room(DM_CAROL, "$carol")))
    network.settle()
    network.down.clear()
    if restarted == HERE:
        hs1.governance.handovers._pending.clear()
    hs1.api.clock.advance(PICKUP_WAIT_MS - 1)
    tick(hs1)
    network.settle()
    assert len(announcements(network)) == 1
    assert handed_over(hs1, report_id) == [("peer_server", THERE, "pending")]
    hs1.api.clock.advance(1)
    tick(hs1)
    network.settle()
    assert len(inbound(hs2)) == 1
    assert handed_over(hs1, report_id) == [("peer_server", THERE, "picked_up")]
    first, second = announcements(network)
    # Only its hash is in the database: a restart takes the token along.
    assert (first == second) is (restarted != HERE)


def fetched(network: Network) -> int:
    """How often the other server was given the details."""
    return sum("report" in answer for answer in network.answers)


def test_who_has_the_report_is_told_once_more_and_does_not_come_again(net: Any) -> None:
    hs1, hs2, network, _ = net
    report_id = submit(hs1, report_body(dm(), room(DM_CAROL, "$carol")))
    network.settle()
    after(PICKUP_WAIT_MS - 1, hs1, network)
    assert len(announcements(network)) == 1
    after(1, hs1, network)
    first, second = announcements(network)
    assert first != second  # the first one was used
    assert [a["known"] for a in network.answers if "known" in a] == [False, True]
    # The second is good for nothing any more.
    status, _ = public(hs1, pickup_path(report_id), {"v": 1, "pickup_token": second})
    assert status == 403
    for _ in range(8 * 24):
        after(SLOW_MS, hs1, network)
    assert len(announcements(network)) == 2
    assert fetched(network) == len(inbound(hs2)) == 1
    assert handed_over(hs1, report_id) == [("peer_server", THERE, "picked_up")]


def test_a_report_whose_answer_got_lost_arrives_all_the_same(
    net: Any, monkeypatch: pytest.MonkeyPatch
) -> None:
    """The recipient came for it and nothing of it arrived: only that server knows."""
    hs1, hs2, network, _ = net
    post = network.post

    async def lossy(origin: str, to: str, path: str, body: dict[str, Any]) -> dict[str, Any]:
        answer = await post(origin, to, path, body)
        if to == HERE:
            raise PeerError(None)
        return answer

    monkeypatch.setattr(network, "post", lossy)
    report_id = submit(hs1, report_body(community(), megolm("$a3"), room(OPEN, "$spam")))
    network.settle()
    assert inbound(hs2) == []
    assert handed_over(hs1, report_id)[0] == ("community_server", THERE, "picked_up")
    monkeypatch.undo()
    after(PICKUP_WAIT_MS, hs1, network)
    [summary] = inbound(hs2)
    evidence = details(hs2, summary["report_id"])["evidence"]
    # The message key went with the copy that got lost: hs1's result stands, as hs1's.
    assert [(e["status"], e["verified_by"]) for e in evidence] == [
        ("verified", HERE),
        ("verified", THERE),
    ]
    after(DAY_MS, hs1, network)
    assert fetched(network) == 2


def test_who_came_in_vain_twice_is_told_until_it_has_the_report(
    net: Any, monkeypatch: pytest.MonkeyPatch
) -> None:
    """The first answer got lost. The second time the recipient did not get through to
    this server at all: it answered the announcement, as it does when all is well."""
    hs1, hs2, network, _ = net
    post = network.post
    lost = ["answer", "request"]

    async def lossy(origin: str, to: str, path: str, body: dict[str, Any]) -> dict[str, Any]:
        if to == THERE or not lost:
            return await post(origin, to, path, body)
        if lost.pop(0) == "answer":
            await post(origin, to, path, body)
        raise PeerError(None)

    monkeypatch.setattr(network, "post", lossy)
    report_id = submit(hs1, report_body(dm(), room(DM_CAROL, "$carol")))
    network.settle()
    after(PICKUP_WAIT_MS, hs1, network)
    assert lost == [] and inbound(hs2) == []
    after(PICKUP_WAIT_MS, hs1, network)
    assert len(inbound(hs2)) == 1
    for _ in range(3):
        after(DAY_MS, hs1, network)
        assert len(announcements(network)) == 4
    assert handed_over(hs1, report_id) == [("peer_server", THERE, "picked_up")]


@pytest.mark.parametrize("room_again_after", [PICKUP_WAIT_MS, 20 * SLOW_MS, None])
def test_a_recipient_that_cannot_keep_the_report_comes_for_it_again(
    net: Any, monkeypatch: pytest.MonkeyPatch, room_again_after: int | None
) -> None:
    """Its disk is full, say: for a day it is told again, less and less often."""
    hs1, hs2, network, _ = net
    insert = hs2.governance.reports.store.insert_inbound
    began = hs1.api.clock.now_ms
    came: list[int] = []

    async def insert_inbound(report: Any) -> bool:
        came.append(hs1.api.clock.now_ms - began)
        if room_again_after is None or came[-1] < room_again_after:
            raise OSError("no space left on device")
        return await insert(report)

    monkeypatch.setattr(hs2.governance.reports.store, "insert_inbound", insert_inbound)
    report_id = submit(hs1, report_body(dm(), room(DM_CAROL, "$carol")))
    network.settle()
    for _ in range(8 * DAY_MS // PICKUP_WAIT_MS):
        after(PICKUP_WAIT_MS, hs1, network)
    asked = [sum(CHECKS_MS[:n]) for n in range(len(CHECKS_MS) + 1)]
    if room_again_after is not None:
        # The first time there is room, and never again.
        asked = asked[: 1 + next(n for n, at in enumerate(asked) if at >= room_again_after)]
    assert came == asked
    assert len(inbound(hs2)) == (room_again_after is not None)
    assert handed_over(hs1, report_id) == [("peer_server", THERE, "picked_up")]


@pytest.mark.parametrize("days", [3, 7])
def test_a_server_that_was_switched_off_for_days_gets_the_report(net: Any, days: int) -> None:
    hs1, hs2, network, _ = net
    network.down.add(THERE)
    report_id = submit(hs1, report_body(community(), megolm("$a3"), room(OPEN, "$spam")))
    network.settle()
    while hs1.api.clock.now_ms < details(hs1, report_id)["received_ts"] + days * DAY_MS:
        after(PICKUP_WAIT_MS, hs1, network)
    # In the first hour it was asked after half a minute and then with longer pauses, after
    # that once an hour.
    first_hour = 1 + (EAGER_MS // PICKUP_WAIT_MS)
    assert days * 24 <= len(announcements(network)) <= days * 24 + first_hour
    network.down.clear()
    after(SLOW_MS, hs1, network)
    came = days < 7
    assert len(inbound(hs2)) == came
    state = "picked_up" if came else "expired"
    assert handed_over(hs1, report_id)[0] == ("community_server", THERE, state)


def test_a_recipient_that_has_the_report_is_believed(net: Any) -> None:
    """This server knows nothing of a pickup, as after a backup of its database was
    restored: the other one is not told for a week that it can come."""
    hs1, _, network, directory = net
    report_id = submit(hs1, report_body(community(), forward=False))
    directory.has.add(report_id)
    network.settle()
    after(DAY_MS, hs1, network)
    assert len(directory.announced) == 1
    assert handed_over(hs1, report_id) == [("directory", DIRECTORY_NAME, "picked_up")]


@pytest.mark.parametrize(
    "answer",
    [
        b'{"v": 1}',
        b'{"v": 1, "known": 1}',
        b'{"v": 1, "known": null}',
        b'["known"]',
        b"",
        b"{",
        b'"\xff"',
        b"[" * 50_000,
    ],
)
def test_what_does_not_say_known_says_nothing(net: Any, answer: bytes) -> None:
    hs1, _, network, directory = net

    async def announce(body: dict[str, Any]) -> bytes:
        directory.announced.append(dict(body))
        return answer

    directory.announce = announce
    report_id = submit(hs1, report_body(community(), forward=False))
    network.settle()
    after(PICKUP_WAIT_MS, hs1, network)
    assert len(directory.announced) == 2
    assert handed_over(hs1, report_id) == [("directory", DIRECTORY_NAME, "pending")]


def test_a_report_that_nobody_picks_up_is_announced_for_a_week(net: Any) -> None:
    hs1, hs2, network, directory = net
    network.down.add(HERE)
    report_id = submit(hs1, report_body(community()))
    network.settle()
    for _ in range(8 * DAY_MS // PICKUP_WAIT_MS):
        after(PICKUP_WAIT_MS, hs1, network)
    times = EAGER_MS // PICKUP_WAIT_MS + HAND_OVER_MS // SLOW_MS - 1
    assert len(announcements(network)) == len(directory.announced) == times
    assert {state for _, _, state in handed_over(hs1, report_id)} == {"expired"}
    assert inbound(hs2) == []
    assert hs1.governance.handovers._pending == {}


def test_a_token_is_announced_while_it_is_good_for_long_enough(net: Any) -> None:
    """Told again, the recipient may be on its way with the token of the last time."""
    hs1, _, network, directory = net
    network.down.add(HERE)
    submit(hs1, report_body(community(), forward=False))
    network.settle()
    for _ in range(EAGER_MS // PICKUP_WAIT_MS):
        after(PICKUP_WAIT_MS, hs1, network)
    tokens = [body["pickup_token"] for body in directory.announced]
    # At 50 minutes the first one has ten minutes left, which is what a recipient may take.
    assert tokens == [tokens[0]] * 6 + [tokens[-1]] and tokens[0] != tokens[-1]


def test_the_token_that_replaced_one_is_used_as_long(net: Any) -> None:
    hs1, _, network, directory = net
    directory.answer = 503
    submit(hs1, report_body(community(), forward=False))
    network.settle()
    for _ in range((EAGER_MS + PICKUP_WAIT_MS) // TASK_INTERVAL_MS):
        after(TASK_INTERVAL_MS, hs1, network)
    tokens = [body["pickup_token"] for body in directory.announced]
    # Replaced in the last minutes of the hour, and announced ten minutes later as well.
    assert tokens == [tokens[0]] * (len(tokens) - 2) + [tokens[-1]] * 2
    assert tokens[0] != tokens[-1]


def test_a_server_that_refuses_is_not_asked_again(net: Any) -> None:
    hs1, hs2, network, _ = net
    resolve(hs2.governance.blocked.put(HERE, None, 1))
    report_id = submit(hs1, report_body(dm(), room(DM_CAROL, "$carol")))
    network.settle()
    for _ in range(3):
        assert handed_over(hs1, report_id) == [("peer_server", THERE, "refused")]
        after(3 * DAY_MS, hs1, network)
    assert len(announcements(network)) == 1
    assert inbound(hs2) == []


@pytest.mark.parametrize(
    ("code", "final"),
    [(400, True), (403, True), *((code, False) for code in (401, 404, 408, 429, 502, None))],
)
def test_only_a_refusal_ends_it(net: Any, code: int | None, final: bool) -> None:
    """Somebody is setting the server up again, or something in front of it answers: that
    says nothing about the report."""
    hs1, _, network, directory = net

    async def announce(body: dict[str, Any]) -> bytes:
        directory.announced.append(dict(body))
        raise PeerError(code)

    directory.announce = announce
    report_id = submit(hs1, report_body(community(), forward=False))
    network.settle()
    after(FIRST_RETRY_MS, hs1, network)
    assert len(directory.announced) == (1 if final else 2)
    state = "refused" if final else "pending"
    assert handed_over(hs1, report_id) == [("directory", DIRECTORY_NAME, state)]


@pytest.mark.parametrize("lost", [True, False])
def test_who_picks_up_before_answering_is_told_once_more(net: Any, lost: bool) -> None:
    hs1, _, network, _ = net

    class Quick(Directory):
        """Picks the report up at once; its answer to the announcement comes later, or is
        lost."""

        async def announce(self, body: dict[str, Any]) -> bytes:
            if body["report_id"] in self.has:
                return await super().announce(body)
            answer = await super().announce(body)
            request = FakeRequest(
                "POST",
                pickup_path(body["report_id"]),
                json_body={"v": 1, "pickup_token": body["pickup_token"]},
                headers={"Content-Type": "application/json"},
                client_address=PEER_ADDRESS,
            )
            status, _ = await hs1.module.ctx.router.dispatch(Group.PUBLIC, request)
            assert status == 200
            self.has.add(body["report_id"])
            if lost:
                raise PeerError(None)
            return answer

    quick = Quick()
    hs1.governance.handovers.directory = quick
    report_id = submit(hs1, report_body(community(), forward=False))
    network.settle()
    [row] = resolve(hs1.governance.handovers.store.of_report(report_id))
    assert row.next_try_ts == hs1.api.clock.now_ms + PICKUP_WAIT_MS
    assert hs1.governance.handovers._pending[report_id].tokens == {}
    after(PICKUP_WAIT_MS - 1, hs1, network)
    assert len(quick.announced) == 1
    for _ in range(3):
        after(DAY_MS, hs1, network)
        assert len(quick.announced) == 2
    assert handed_over(hs1, report_id) == [("directory", DIRECTORY_NAME, "picked_up")]


def test_who_is_away_when_it_is_told_once_more_hears_of_it_later(net: Any) -> None:
    """It may have been switched off before it could keep the report. The pauses begin
    anew, however many it took until it came for it."""
    hs1, hs2, network, _ = net
    network.down.add(THERE)
    submit(hs1, report_body(dm(), room(DM_CAROL, "$carol")))
    network.settle()
    after(FIRST_RETRY_MS, hs1, network)
    network.down.clear()
    after(2 * FIRST_RETRY_MS, hs1, network)
    assert len(announcements(network)) == 3 and len(inbound(hs2)) == 1
    network.down.add(THERE)
    after(PICKUP_WAIT_MS, hs1, network)
    after(FIRST_RETRY_MS, hs1, network)
    after(2 * FIRST_RETRY_MS, hs1, network)
    assert len(announcements(network)) == 6
    network.down.clear()
    for _ in range(3):
        after(DAY_MS, hs1, network)
        assert len(announcements(network)) == 7


def test_a_server_blocked_since_the_report_is_not_told(net: Any) -> None:
    hs1, hs2, network, _ = net
    network.down.add(THERE)
    report_id = submit(hs1, report_body(dm(), room(DM_CAROL, "$carol")))
    network.settle()
    resolve(hs1.governance.blocked.put(THERE, None, 1))
    network.down.clear()
    after(FIRST_RETRY_MS, hs1, network)
    assert sum(1 for _, to, _, _ in network.sent if to == THERE) == 1
    assert inbound(hs2) == []
    assert handed_over(hs1, report_id) == [("peer_server", THERE, "refused")]


def test_after_a_restart_announcements_go_on_with_new_tokens(net: Any) -> None:
    hs1, hs2, network, _ = net
    network.down.add(THERE)
    report_id = submit(hs1, report_body(community(), megolm("$a3"), room(OPEN, "$spam")))
    network.settle()
    old = next(b["pickup_token"] for _, to, _, b in network.sent if to == THERE)
    hs1.governance.handovers._pending.clear()  # what a restart forgets
    network.down.clear()
    hs1.api.clock.advance(30_000)
    tick(hs1)
    network.settle()
    new = [b["pickup_token"] for _, to, path, b in network.sent if to == THERE]
    assert new[-1] != old
    status, _ = public(hs1, pickup_path(report_id), {"v": 1, "pickup_token": old})
    assert status == 403
    [summary] = inbound(hs2)
    evidence = details(hs2, summary["report_id"])["evidence"]
    # No key any more: hs1's result stands, as hs1's; the room event hs2 checked itself.
    assert [(e["status"], e["verified_by"]) for e in evidence] == [
        ("verified", HERE),
        ("verified", THERE),
    ]
    _, shown = hs2.admin("POST", f"/reports/{summary['report_id']}/decrypt")
    assert shown["evidence"][0]["content"] == plain(3)["content"]


def test_what_the_versions_before_gave_up_after_an_hour_is_announced_again() -> None:
    """A report that nobody had come for by then stayed where it was."""
    scripts = package_migrations()
    before = {**scripts, "governance": [s for s in scripts["governance"] if s.version < 16]}
    api = FakeModuleApi()
    resolve(migrate(api, before))

    def write(txn: Any) -> None:
        txn.executemany(
            "INSERT INTO usir_governance_handovers (report_id, ordinal, kind, server_name,"
            " token_hash, created_ts, expires_ts, attempts, next_try_ts, picked_up_ts)"
            " VALUES (?, 0, 'peer_server', ?, NULL, ?, ?, 7, ?, ?)",
            [
                ("given up", "a.test", 1000, 2000, None, None),
                ("picked up", "b.test", 1000, 2000, None, 1500),
                ("waiting", "c.test", 1000, 2000, 1800, None),
            ],
        )

    resolve(api.run_db_interaction("write", write))
    resolve(migrate(api, scripts))
    store = HandoverStore(api)
    rows = [resolve(store.of_report(r))[0] for r in ("given up", "picked up", "waiting")]
    assert [row.next_try_ts for row in rows] == [2000, None, 1800]
    assert [row.state(HAND_OVER_MS) for row in rows] == ["pending", "picked_up", "pending"]
    assert [(row.pickups, row.refused_ts) for row in rows] == [(0, None)] * 3


def test_without_an_evidence_key_the_copy_has_results_only() -> None:
    hs1, hs2, network, directory = servers(evidence_key=None)
    submit(hs1, report_body(community(), megolm("$a3"), room(OPEN, "$spam")))
    network.settle()
    _, answer = directory_pickup(hs1, directory)
    assert all("content" not in e for e in answer["report"]["evidence"])
    # hs2 checked it itself, with the key: it has the results, and no key to keep more.
    [summary] = inbound(hs2)
    assert (summary["verified_count"], summary["verified_here_count"]) == (2, 2)


# ---- Inbound: what the receiving server takes ----------------------------------------------


def announce(world: World, body: dict[str, Any], address: str = PEER_ADDRESS) -> tuple[int, Any]:
    return public(world, ANNOUNCE, body, address)


def announcement(**overrides: Any) -> dict[str, Any]:
    body = {"v": 1, "report_id": new_report_id(), "from_server": HERE, "pickup_token": new_token()}
    body.update(overrides)
    return body


def test_a_forged_announcement_is_dropped(net: Any, caplog: pytest.LogCaptureFixture) -> None:
    _, hs2, network, _ = net
    caplog.set_level(logging.INFO, logger="usir_synapse.governance.handover")
    status, answer = announce(hs2, announcement())
    assert (status, answer) == (200, {"v": 1, "known": False})
    network.settle()
    # hs2 asked hs1, which knows no such token.
    assert [(to, path.endswith("/pickup")) for _, to, path, _ in network.sent] == [(HERE, True)]
    assert inbound(hs2) == []
    assert "its server did not hand it over (answer 403)" in caplog.text


@pytest.mark.parametrize(
    "overrides",
    [
        {"v": 2},
        {"report_id": "r_short"},
        {"report_id": 7},
        {"from_server": "not a server"},
        {"from_server": HERE.upper()},
        {"from_server": THERE},
        {"pickup_token": "short"},
        {"pickup_token": None},
    ],
)
def test_bad_announcements_are_refused(net: Any, overrides: dict[str, Any]) -> None:
    _, hs2, network, _ = net
    status, _ = announce(hs2, announcement(**overrides))
    assert status == 400
    network.settle()
    assert network.sent == []


def test_announcements_of_blocked_servers_are_refused(net: Any) -> None:
    _, hs2, network, _ = net
    resolve(hs2.governance.blocked.put(HERE, None, 1))
    status, answer = announce(hs2, announcement())
    assert (status, answer["errcode"]) == (403, USIR_GOVERNANCE_SERVER_BLOCKED)
    network.settle()
    assert network.sent == []


def test_a_server_blocked_since_its_announcement_is_not_asked(net: Any) -> None:
    _, hs2, network, _ = net
    assert announce(hs2, announcement())[0] == 200
    resolve(hs2.governance.blocked.put(HERE, None, 1))
    network.settle()
    assert network.sent == []


def test_announcements_are_limited_per_address_whatever_they_say(
    net: Any, monkeypatch: pytest.MonkeyPatch
) -> None:
    _, hs2, _, _ = net
    monkeypatch.setattr(handover, "INBOUND_LIMIT", Limit(per_second=1.0, burst=3))
    wrong = announcement(pickup_token="short")
    assert [announce(hs2, wrong)[0] for _ in range(4)] == [400, 400, 400, 429]
    assert announce(hs2, wrong, "203.0.113.66")[0] == 400


def test_a_report_already_here_is_not_fetched_again(net: Any) -> None:
    hs1, hs2, network, _ = net
    report_id = submit(hs1, report_body(dm(), room(DM_CAROL, "$carol")))
    network.settle()
    sent = len(network.sent)
    assert announce(hs2, announcement(report_id=report_id)) == (200, {"v": 1, "known": True})
    network.settle()
    assert len(network.sent) == sent
    assert len(inbound(hs2)) == 1


def test_a_newer_announcement_brings_the_token_that_works(net: Any) -> None:
    hs1, hs2, network, _ = net
    network.down.add(THERE)
    report_id = submit(hs1, report_body(dm(), room(DM_CAROL, "$carol")))
    network.settle()
    network.down.clear()
    # Two announcements wait at hs2: a stale token, then hs1's real one.
    status, _ = announce(hs2, announcement(report_id=report_id))
    assert status == 200
    hs1.api.clock.advance(30_000)
    tick(hs1)
    network.settle()
    assert len(inbound(hs2)) == 1


CALLER = Caller("a caller")


class Canned:
    """A federation that answers every fetch with ``answer``."""

    def __init__(self, answer: Any) -> None:
        self.answer = answer

    async def post(
        self, destination: str, path: str, body: Any, timeout_ms: int, max_bytes: int
    ) -> bytes:
        if isinstance(self.answer, bytes):
            return self.answer
        return json.dumps(self.answer).encode()


def copy_of(report_id: str, **overrides: Any) -> dict[str, Any]:
    report = {
        "report_id": report_id,
        "from_server": HERE,
        "created_ts": 1_700_000_000_000,
        "target": dm(),
        "reason": "harassment",
        "evidence": [],
    }
    report.update(overrides)
    return {"v": 1, "report": report}


@pytest.mark.parametrize(
    "target",
    [
        community(LOCAL_SPACE, HERE),  # hs1's community
        community(rid("w"), THERE),  # no community of hs2
        dm(DM_CAROL, ALICE),  # an account of hs1
        dm(DM_BOB, CAROL),  # a room carol is not in
    ],
)
def test_reports_that_do_not_concern_this_server_are_dropped(
    net: Any, target: dict[str, Any]
) -> None:
    _, hs2, _, _ = net
    report_id = new_report_id()
    hs2.governance.inbound.federation = Canned(copy_of(report_id, target=target))
    assert resolve(hs2.governance.inbound.take(HERE, report_id, new_token(), CALLER)) is None
    assert inbound(hs2) == []


def of_room(room_id: str, event_id: str) -> dict[str, Any]:
    return {"type": "room", "status": "verified", "room_id": room_id, "event_id": event_id}


@pytest.mark.parametrize(
    ("target", "evidence"),
    [
        (community(), of_room(DM_CAROL, "$carol")),  # a private chat
        (community(), of_room(OTHER_ROOM, "$other")),  # another community's
        (community(), {"type": "direct", "status": "unverified", "from": "reported", "ts": 1}),
        (dm(), of_room(OPEN, "$spam")),  # not the reported chat
    ],
)
def test_a_report_whose_evidence_is_from_elsewhere_is_dropped(
    net: Any, caplog: pytest.LogCaptureFixture, target: dict[str, Any], evidence: dict[str, Any]
) -> None:
    """Its server had to refuse that. This one would find the message in its own copy, and
    so tell the operator that it was said where the report says."""
    _, hs2, _, _ = net
    report_id = new_report_id()
    hs2.governance.inbound.federation = Canned(
        copy_of(report_id, target=target, evidence=[evidence])
    )
    with caplog.at_level(logging.INFO):
        assert resolve(hs2.governance.inbound.take(HERE, report_id, new_token(), CALLER)) is None
    assert inbound(hs2) == []
    assert "dropped: its evidence is not from what it reports" in caplog.text


def test_the_receiving_server_trusts_its_own_copy(net: Any) -> None:
    hs1, hs2, network, _ = net
    del hs2.api.events["$spam"]  # hs2 never got it
    submit(hs1, report_body(community(), room(OPEN, "$spam")))
    network.settle()
    [summary] = inbound(hs2)
    [evidence] = details(hs2, summary["report_id"])["evidence"]
    assert (evidence["status"], evidence["verified_by"]) == ("not_found", THERE)


def test_a_stored_copy_keeps_the_results_of_the_other_server_it_cannot_check(net: Any) -> None:
    _, hs2, _, _ = net
    report_id = new_report_id()
    results = [
        {
            "type": "megolm",
            "status": "failed",
            "verified_by": "elsewhere.example",
            "room_id": DM_CAROL,
            "event_id": "$x",
            "failure": "bad_mac",
        },
    ]
    hs2.governance.inbound.federation = Canned(copy_of(report_id, target=dm(), evidence=results))
    report = resolve(hs2.governance.inbound.take(HERE, report_id, new_token(), CALLER))
    assert report is not None
    # Whatever the copy says, the check is hs1's.
    assert report.evidence == [{**results[0], "verified_by": HERE}]


VALID = {
    "type": "megolm",
    "status": "verified",
    "room_id": SPACE,
    "event_id": "$a3",
    "sender": CAROL,
    "origin_server_ts": 1,
    "event_type": "m.room.message",
    "content": {"body": "x"},
}


@pytest.mark.parametrize(
    ("answer", "why"),
    [
        (None, "not a report"),
        ({"v": 2, "report": {}}, "not a report"),
        (copy_of(new_report_id()), "another report"),
        ({"v": 1, "report": {**copy_of("")["report"], "from_server": THERE}}, "another report"),
        ({"v": 1, "report": {**copy_of("")["report"], "created_ts": -1}}, "created_ts"),
        ({"v": 1, "report": {**copy_of("")["report"], "target": {"kind": "x"}}}, "target"),
        ({"v": 1, "report": {**copy_of("")["report"], "reason": "Bad"}}, "reason"),
        ({"v": 1, "report": {**copy_of("")["report"], "comment": "x" * 1001}}, "comment"),
        ({"v": 1, "report": {**copy_of("")["report"], "comment": "\x00"}}, "comment"),
        ({"v": 1, "report": {**copy_of("")["report"], "comment": "\udfff"}}, "comment"),
        ({"v": 1, "report": {**copy_of("")["report"], "listed": "yes"}}, "listed"),
        ({"v": 1, "report": {**copy_of("")["report"], "evidence": [VALID] * 21}}, "evidence"),
        (
            {"v": 1, "report": {**copy_of("")["report"], "evidence": [{**VALID, "type": "x"}]}},
            "evidence",
        ),
        (
            {
                "v": 1,
                "report": {
                    **copy_of("")["report"],
                    "evidence": [{**VALID, "sender": "@carol:HS3.usir.test"}],
                },
            },
            "evidence",
        ),
        (
            {
                "v": 1,
                "report": {
                    **copy_of("")["report"],
                    "evidence": [{**VALID, "status": "unverified"}],
                },
            },
            "evidence",
        ),
        (
            {"v": 1, "report": {**copy_of("")["report"], "evidence": [{**VALID, "event_id": "x"}]}},
            "evidence",
        ),
        (
            {
                "v": 1,
                "report": {**copy_of("")["report"], "evidence": [{**VALID, "sender": "carol"}]},
            },
            "evidence",
        ),
        (
            {
                "v": 1,
                "report": {**copy_of("")["report"], "evidence": [{**VALID, "failure": "Bad word"}]},
            },
            "evidence",
        ),
        (
            {"v": 1, "report": {**copy_of("")["report"], "evidence": [{**VALID, "content": "x"}]}},
            "evidence",
        ),
        (
            {
                "v": 1,
                "report": {
                    **copy_of("")["report"],
                    "evidence": [{**VALID, "content": {"b": "\ud800"}}],
                },
            },
            "evidence",
        ),
        (
            {
                "v": 1,
                "report": {
                    **copy_of("")["report"],
                    "evidence": [{**VALID, "content": {"b": float("inf")}}],
                },
            },
            "evidence",
        ),
        (
            {
                "v": 1,
                "report": {
                    **copy_of("")["report"],
                    "evidence": [{**VALID, "event_type": "x" * 256}],
                },
            },
            "evidence",
        ),
        (
            {
                "v": 1,
                "report": {**copy_of("")["report"], "evidence": [{**VALID, "event_type": ""}]},
            },
            "evidence",
        ),
        (
            {
                "v": 1,
                "report": {
                    **copy_of("")["report"],
                    "evidence": [{**VALID, "type": "room", "message_key": key_of(A, 3)}],
                },
            },
            "evidence",
        ),
        (
            {
                "v": 1,
                "report": {**copy_of("")["report"], "evidence": [{**VALID, "message_key": "AAAA"}]},
            },
            "message_key",
        ),
        (
            {
                "v": 1,
                "report": {
                    **copy_of("")["report"],
                    "evidence": [
                        {"type": "direct", "status": "verified", "from": "reported", "ts": 1}
                    ],
                },
            },
            "evidence",
        ),
        (
            {
                "v": 1,
                "report": {
                    **copy_of("")["report"],
                    "evidence": [{"type": "direct", "status": "unverified", "from": "x", "ts": 1}],
                },
            },
            "evidence",
        ),
        (
            {
                "v": 1,
                "report": {
                    **copy_of("")["report"],
                    "evidence": [
                        {
                            "type": "direct",
                            "status": "unverified",
                            "from": "reported",
                            "ts": 1,
                            "content": {"body": "x" * 4001},
                        }
                    ],
                },
            },
            "evidence",
        ),
    ],
)
def test_copies_are_checked_field_by_field(answer: Any, why: str) -> None:
    with pytest.raises(CopyInvalid) as e:
        parse_copy(answer, report_id="", from_server=HERE)
    assert str(e.value) == why


def test_a_valid_copy_is_read() -> None:
    answer = copy_of(
        "",
        comment="x",
        listed=False,
        evidence=[
            {**VALID, "message_key": key_of(A, 3), "verified_by": HERE, "unknown": 1},
            {
                "type": "direct",
                "status": "unverified",
                "from": "reporter",
                "ts": 5,
                "content": {"body": "b"},
            },
        ],
    )
    copy = parse_copy(answer, report_id="", from_server=HERE)
    assert copy.comment == "x" and copy.listed is False
    assert copy.evidence[0] == VALID
    assert copy.keys[0] is not None and copy.keys[0].to_b64url() == key_of(A, 3)
    assert copy.evidence[1] == {
        "type": "direct",
        "status": "unverified",
        "from": "reporter",
        "ts": 5,
        "content": {"body": "b"},
    }
    assert copy.keys[1] is None


@pytest.mark.parametrize(
    "sender",
    [
        "@Carol Smith:hs3.usir.test",
        "@卡罗:hs3.usir.test:8448",
        "@c!:[::1]",
        "@" + "c" * 243 + ":hs3.usir",
    ],
)
def test_the_sender_may_be_any_matrix_account(sender: str) -> None:
    answer = copy_of("", evidence=[{**VALID, "sender": sender}])
    [evidence] = parse_copy(answer, report_id="", from_server=HERE).evidence
    assert evidence["sender"] == sender


@pytest.mark.parametrize(
    ("content", "read"),
    [
        ({"body": "长" * 21000}, True),  # 63 KB, and twice that written with \\u escapes
        ({"body": "\ufffd" * 48000}, True),
        ({"body": "x" * (CONTENT_MAX - 11)}, True),
        ({"body": "x" * (CONTENT_MAX - 10)}, False),
        ({"body": "长" * (CONTENT_MAX // 3)}, False),
    ],
    ids=["long text", "bad bytes", "at the limit", "past it", "past it in Chinese"],
)
def test_a_content_that_is_too_long_is_left_out_not_the_report(
    content: dict[str, Any], read: bool
) -> None:
    answer = copy_of("", evidence=[{**VALID, "content": content}, VALID])
    first, second = parse_copy(answer, report_id="", from_server=HERE).evidence
    assert first == ({**VALID, "content": content} if read else _without_content(VALID))
    assert second == VALID


def _without_content(item: dict[str, Any]) -> dict[str, Any]:
    return {key: value for key, value in item.items() if key != "content"}


def test_twenty_of_the_longest_messages_are_handed_over(net: Any) -> None:
    hs1, hs2, network, directory = net
    names = [f"$long{i}" for i in range(20)]
    text = "长" * 21000
    for world in (hs1, hs2):
        for name in names:
            world.api.store(
                name, OPEN, CAROL, "m.room.message", {"msgtype": "m.text", "body": text}
            )
    submit(hs1, report_body(community(), room(OPEN, *names)))
    network.settle()
    [summary] = inbound(hs2)
    evidence = details(hs2, summary["report_id"])["evidence"]
    assert [(e["event_id"], e["status"], e["verified_by"]) for e in evidence] == [
        (name, "verified", THERE) for name in names
    ]
    status, copy = directory_pickup(hs1, directory)
    assert status == 200
    assert [e["content"]["body"] for e in copy["report"]["evidence"]] == [text] * 20


@pytest.mark.parametrize("answer", [b"", b"<html>", b"[" * 100_000, b'"\xff"', b"NaN"])
def test_an_answer_that_is_no_json_is_dropped(
    net: Any, answer: bytes, caplog: pytest.LogCaptureFixture
) -> None:
    _, hs2, _, _ = net
    caplog.set_level(logging.INFO, logger="usir_synapse.governance.handover")
    hs2.governance.inbound.federation = Canned(answer)
    assert resolve(hs2.governance.inbound.take(HERE, new_report_id(), new_token(), CALLER)) is None
    assert "its details are not valid (not JSON)" in caplog.text


# ---- Nobody can shut others out ----------------------------------------------------------

EVIL = "evil.example"


def slow(world: World) -> Slow:
    """The servers ``world`` asks from now on answer only when the test says so."""
    federation = Slow()
    world.governance.inbound.federation = federation
    world.governance.handovers.federation = federation
    return federation


def names(federation: Slow) -> list[str]:
    return [server for server, _ in federation.asked]


def test_a_caller_with_slow_servers_keeps_the_others_waiting_for_one_of_them(net: Any) -> None:
    _, hs2, _, _ = net
    federation = slow(hs2)
    for i in range(INBOUND_WAITING_PER_CALLER):
        assert announce(hs2, announcement(from_server=f"s{i}.{EVIL}"), "203.0.113.66")[0] == 200
    start(hs2)
    assert len(federation.asked) == INBOUND_FETCHES
    # The other server's report comes last, and is fetched next.
    assert announce(hs2, announcement())[0] == 200
    start(hs2)
    assert HERE not in names(federation)
    federation.answer(*federation.waiting[0])
    assert names(federation)[-1] == HERE and len(federation.waiting) == INBOUND_FETCHES


def test_a_48_of_slow_callers_counts_as_one_in_turn(net: Any) -> None:
    _, hs2, _, _ = net
    federation = slow(hs2)
    for i in range(12):
        address = f"2001:db8:66:{i:x}::1"
        assert announce(hs2, announcement(from_server=f"s{i}.{EVIL}"), address)[0] == 200
    start(hs2)
    assert announce(hs2, announcement())[0] == 200
    federation.answer(*federation.waiting[0])
    assert names(federation)[-1] == HERE


def test_no_more_than_so_many_reports_are_fetched_at_once(net: Any) -> None:
    _, hs2, _, _ = net
    federation = slow(hs2)
    for i in range(INBOUND_FETCHES + 3):
        assert announce(hs2, announcement(), address=f"198.51.100.{i}")[0] == 200
    start(hs2)
    for left in (3, 2, 1, 0, 0):
        assert len(federation.asked) == INBOUND_FETCHES + 3 - left
        federation.answer(*federation.waiting[0])


def test_a_caller_has_so_many_places_the_others_have_theirs(net: Any) -> None:
    _, hs2, _, _ = net
    federation = slow(hs2)
    first = announcement()
    assert announce(hs2, first)[0] == 200
    for _ in range(INBOUND_WAITING_PER_CALLER - 1):
        assert announce(hs2, announcement())[0] == 200
    start(hs2)  # the ones being fetched keep theirs
    status, answer = announce(hs2, announcement())
    assert (status, answer["errcode"]) == (429, "M_LIMIT_EXCEEDED")
    assert announce(hs2, announcement(), address="203.0.113.8")[0] == 200
    federation.answer(HERE, pickup_path(first["report_id"]))
    assert announce(hs2, announcement())[0] == 200


def test_there_are_so_many_places_in_all(net: Any, monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(handover, "INBOUND_WAITING_MAX", 12)
    _, hs2, _, _ = net
    slow(hs2)
    statuses = [announce(hs2, announcement(), address=f"198.51.100.{i}")[0] for i in range(13)]
    assert statuses == [200] * 12 + [429]


def test_nobody_can_use_up_the_announcements_of_another_server(net: Any) -> None:
    """The name in an announcement is a claim: whoever makes it pays for it. Nor do the
    pickups that hs2 makes for it, with tokens hs1 never gave out, use up those it needs."""
    hs1, hs2, network, _ = net

    def flood() -> int:
        status, _ = announce(hs2, announcement(), address="203.0.113.66")
        network.settle()
        hs2.api.clock.advance(1_000)  # what one address may ask at all
        return status

    statuses = [flood() for _ in range(105)]
    assert statuses[:100] == [200] * 100 and statuses[-1] == 429
    submit(hs1, report_body(dm(), room(DM_CAROL, "$carol")))
    network.settle()
    assert len(inbound(hs2)) == 1


def test_a_server_is_asked_so_often_whoever_announces(
    net: Any, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(handover, "INBOUND_SERVER_LIMIT", Limit(per_second=0.01, burst=5))
    _, hs2, _, _ = net
    statuses = [announce(hs2, announcement(), address=f"198.51.100.{i}")[0] for i in range(6)]
    assert statuses == [200] * 5 + [429]
    assert announce(hs2, announcement(from_server=EVIL), address="198.51.100.6")[0] == 200


def test_asking_again_for_a_waiting_report_counts_once(
    net: Any, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(handover, "INBOUND_CALLER_LIMIT", Limit(per_second=0.01, burst=2))
    _, hs2, _, _ = net
    slow(hs2)
    waiting = announcement()
    for _ in range(5):
        assert announce(hs2, {**waiting, "pickup_token": new_token()})[0] == 200
    assert announce(hs2, announcement())[0] == 200
    assert announce(hs2, announcement())[0] == 429


def test_a_caller_fills_the_database_with_so_much_a_day(
    net: Any, monkeypatch: pytest.MonkeyPatch
) -> None:
    _, hs2, _, _ = net

    def hand_over(comment: str, address: str) -> int:
        body = announcement(from_server=EVIL)
        copy = copy_of(body["report_id"], from_server=EVIL, comment=comment)
        hs2.governance.inbound.federation = Canned(copy)
        status, _ = announce(hs2, body, address)
        hs2.api.advance(0)
        return status

    size = len(json.dumps(copy_of(new_report_id(), from_server=EVIL, comment="x" * 500)))
    monkeypatch.setattr(handover, "INBOUND_BYTES", Budget(2 * size, 24 * 60 * 60 * 1000))
    mine, other = "203.0.113.66", "203.0.113.8"
    # What is dropped takes no room.
    assert [hand_over("\x00", mine) for _ in range(3)] == [200] * 3 and inbound(hs2) == []
    assert [hand_over("x" * 500, mine) for _ in range(3)] == [200, 200, 429]
    assert hand_over("x" * 500, other) == 200
    assert len(inbound(hs2)) == 3
    hs2.api.clock.advance(24 * 60 * 60 * 1000)
    assert hand_over("x" * 500, mine) == 200


def test_reports_are_taken_apart_one_at_a_time(net: Any, monkeypatch: pytest.MonkeyPatch) -> None:
    """Each can take many times its size in memory until it is stored."""
    _, hs2, _, _ = net
    federation = slow(hs2)
    parsed: list[bytes] = []

    def parse(body: bytes) -> Any:
        parsed.append(body)
        return json.loads(body)

    storing: list[defer.Deferred[bool]] = []

    async def insert_inbound(report: Any) -> bool:
        storing.append(defer.Deferred())
        return await storing[-1]

    monkeypatch.setattr(handover.fed, "parse", parse)
    monkeypatch.setattr(hs2.governance.reports.store, "insert_inbound", insert_inbound)
    announced = [announcement() for _ in range(2)]
    for body in announced:
        assert announce(hs2, body)[0] == 200
    start(hs2)
    for body in announced:
        report_id = body["report_id"]
        federation.answer(HERE, pickup_path(report_id), copy_of(report_id))
    assert (len(parsed), len(storing)) == (1, 1)
    storing[0].callback(True)
    assert (len(parsed), len(storing)) == (2, 2)


def test_a_made_up_name_makes_this_server_ask_once(net: Any) -> None:
    """Not its /version as well, which nobody has to limit."""
    _, hs2, network, _ = net
    assert announce(hs2, announcement(from_server=EVIL))[0] == 200
    network.settle()
    assert [(to, path.endswith("/pickup")) for _, to, path, _ in network.sent] == [(EVIL, True)]
    assert hs2.governance.probe.known(EVIL) is None
    assert not any("governance_probe" in (c.desc or "") for c in hs2.api.delayed_calls)


def test_a_slow_recipient_holds_up_its_own_reports_only(net: Any) -> None:
    hs1, _, _, directory = net
    federation = slow(hs1)
    for n in range(3):
        submit(hs1, report_body(community(), room(OPEN, "$spam"), comment=str(n)))
    start(hs1)
    # hs2 has not answered yet: the directory knows of all three, hs2 is asked once.
    assert len(directory.announced) == 3
    assert federation.asked == [(THERE, ANNOUNCE_PATH)]
    tick(hs1)
    assert len(federation.asked) == 1
    for asked in (2, 3, 3):
        federation.answer(THERE, ANNOUNCE_PATH, {"v": 1})
        assert len(federation.asked) == asked


def test_what_is_due_again_reaches_each_recipient_at_once(net: Any) -> None:
    hs1, _, network, directory = net
    network.down.add(THERE)
    directory.answer = 503
    submit(hs1, report_body(community(), room(OPEN, "$spam")))
    network.settle()
    assert len(directory.announced) == 1
    directory.answer = 202
    federation = slow(hs1)
    hs1.api.clock.advance(30_000)
    resolve(hs1.governance.handovers.run())
    start(hs1)
    assert federation.waiting == [(THERE, ANNOUNCE_PATH)] and len(directory.announced) == 2


def test_a_recipient_without_an_answer_has_time_until_it_hears_of_the_others(net: Any) -> None:
    """A server that gives no answer holds one place for ten seconds, whatever waits for
    it. Another report goes first the next time, as it may be this one that it cannot take."""
    hs1, _, _, _ = net
    federation = slow(hs1)
    asked: list[str] = []
    post = federation.post

    async def noted(to: str, path: str, body: dict[str, Any], *limits: int) -> bytes:
        asked.append(body["report_id"])
        return await post(to, path, body, *limits)

    federation.post = noted  # type: ignore[method-assign]
    about = dm(), room(DM_CAROL, "$carol")
    first, second = (submit(hs1, report_body(*about, comment=str(n))) for n in range(2))

    def half_a_minute_later() -> None:
        hs1.api.clock.advance(FIRST_RETRY_MS)
        resolve(hs1.governance.handovers.run())
        start(hs1)

    start(hs1)
    federation.answer(THERE, ANNOUNCE_PATH)
    assert asked == [first] and federation.waiting == []
    half_a_minute_later()
    assert asked == [first, second]
    federation.answer(THERE, ANNOUNCE_PATH)
    half_a_minute_later()
    assert asked == [first, second, first]
    # It is back: the other one follows at once, as soon as it is due.
    federation.answer(THERE, ANNOUNCE_PATH, {"v": 1})
    half_a_minute_later()
    assert asked == [first, second, first, second]


# ---- The log ------------------------------------------------------------------------------


def test_the_log_has_report_ids_kinds_and_counts_only(
    net: Any, caplog: pytest.LogCaptureFixture
) -> None:
    hs1, _, network, directory = net
    caplog.set_level(logging.INFO, logger="usir_synapse.governance")
    submit(hs1, report_body(community(), megolm("$a3"), comment="不要记下这句"))
    network.settle()
    directory_pickup(hs1, directory)
    messages = [r.getMessage() for r in caplog.records if r.name.endswith(".handover")]
    assert any("announced to the community_server" in m for m in messages)
    assert any("picked up by the directory" in m for m in messages)
    assert any(
        "handed over by another server: 1 evidence entries, 1 verified here" in m for m in messages
    )
    tokens = [b["pickup_token"] for _, _, _, b in network.sent if "pickup_token" in b]
    for secret in [HERE, THERE, ALICE, CAROL, "不要记下这句", key_of(A, 3), *tokens]:
        assert not any(secret in m for m in messages), secret
