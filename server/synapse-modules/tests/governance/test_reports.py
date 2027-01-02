# SPDX-License-Identifier: AGPL-3.0-only
"""Submitting a report: targets, recipients and the checks of the evidence (R10-04,
R10-05, AC6). The admin side is in test_reports_admin.py."""

from __future__ import annotations

import base64
import json
import logging
from typing import Any

import pytest
from twisted.internet import defer
from wp10_report_fakes import (
    ALICE,
    BOB,
    CAROL,
    CHANNEL,
    CHILD,
    DAVE,
    DM_BOB,
    DM_CAROL,
    EDITS_A3,
    GROUP,
    HERE,
    LOCAL_CHAT,
    LOCAL_ROOM,
    LOCAL_SPACE,
    NOT_A_SPACE,
    OPEN,
    OTHER_ROOM,
    OTHER_SPACE,
    PARENTED,
    SERVICE_HERE,
    SERVICE_THERE,
    SPACE,
    THERE,
    UNKNOWN_SPACE,
    UNLINKED,
    A,
    World,
    community,
    direct,
    dm,
    key_of,
    marker,
    megolm,
    report_body,
    rid,
    room,
)

from usir_synapse.common import constants
from usir_synapse.common.error_codes import (
    USIR_GOVERNANCE_EVIDENCE_INVALID,
    USIR_GOVERNANCE_TARGET_INVALID,
)
from usir_synapse.common.router import Group
from usir_synapse.common.testing import FakeRequest, resolve, started
from usir_synapse.governance.evidence import CONTENT_MAX, EvidenceKey, compact, parse_evidence
from usir_synapse.governance.megolm import MessageKey
from usir_synapse.governance.reports import AGAIN_MS, REPORTS_PER_DAY
from usir_synapse.governance.servers import InteropProbe

DIRECTORY = {"kind": "directory", "server_name": "directory.usir.test"}


@pytest.fixture
def world() -> World:
    return World()


def stored(world: World, report_id: str) -> Any:
    report = resolve(world.governance.reports.store.get(report_id))
    assert report is not None
    return report


def plain(message: dict[str, Any]) -> dict[str, Any]:
    return dict(json.loads(message["plaintext"]))


def count(world: World) -> int:
    return len(world.api.db.query("SELECT report_id FROM usir_governance_reports"))


# ---- AC6: the evidence of an encrypted community is checked, the key dropped -----------


def test_encrypted_messages_are_checked_with_the_keys_handed_over(world: World) -> None:
    status, answer = world.report(report_body(community(), megolm("$a3", "$a4", "$a255")))
    assert status == 200
    assert answer["v"] == 1
    assert answer["recipients"] == [
        {"kind": "this_server"},
        {"kind": "community_server", "server_name": THERE},
        DIRECTORY,
    ]
    assert answer["evidence"] == [
        {"event_id": "$a3", "status": "verified"},
        {"event_id": "$a4", "status": "verified"},
        {"event_id": "$a255", "status": "verified"},
    ]
    report = stored(world, answer["report_id"])
    assert report.origin == "local" and report.reporter == ALICE and report.listed is True
    first = report.evidence[0]
    assert first["type"] == "megolm" and first["verified_by"] == HERE
    assert first["room_id"] == CHANNEL and first["sender"] == CAROL
    assert isinstance(first["origin_server_ts"], int)
    # What the check revealed is sealed: neither it nor a key is stored in the clear.
    dump = world.dump()
    for index in (3, 4, 255):
        message = next(m for m in A["messages"] if m["index"] == index)
        assert message["message_key"] not in dump
        assert plain(message)["content"]["body"] not in dump
    assert "content" not in first and "event_type" not in first
    items = world.governance.reports.content_of(report)
    assert items is not None
    assert items[0] == {
        "event_type": "m.room.message",
        "content": plain(next(m for m in A["messages"] if m["index"] == 3))["content"],
    }


def test_a_key_opens_neither_the_messages_before_nor_after_its_own(world: World) -> None:
    keys = {f"$a{index}": key_of(A, 3) for index in (2, 3, 4)}
    _, answer = world.report(report_body(community(), megolm("$a2", "$a3", "$a4", keys=keys)))
    assert [e["status"] for e in answer["evidence"]] == ["failed", "verified", "failed"]
    report = stored(world, answer["report_id"])
    assert [e.get("failure") for e in report.evidence] == ["bad_mac", None, "bad_mac"]
    items = world.governance.reports.content_of(report)
    assert items is not None
    assert [item is None for item in items] == [True, False, True]


def nested(levels: int, inmost: Any = 0) -> Any:
    """Lists in lists, ``levels`` of them, around a value."""
    for _ in range(levels):
        inmost = [inmost]
    return inmost


@pytest.mark.parametrize(
    ("field", "shown"),
    [
        (b'"\\u0000"', "\x00"),
        (b'"' + b"\xff" * 48000 + b'"', "\ufffd" * 48000),
        (b"[" + b",".join([b"1e15"] * 9600) + b"]", [1e15] * 9600),
        ('"' + "长" * 16000 + '"', "长" * 16000),
        (json.dumps(nested(31, "in")), nested(31, "in")),
        (json.dumps(nested(32, "in")), nested(31, None)),
        (json.dumps(nested(900)), nested(31, None)),
        ("[" * 3000 + "]" * 3000, nested(31, None)),
    ],
    ids=["nul", "bad bytes", "numbers", "long", "31 levels", "32", "900", "3000"],
)
def test_a_message_can_be_reported_whatever_its_sender_put_in(
    world: World, monkeypatch: pytest.MonkeyPatch, field: str | bytes, shown: Any
) -> None:
    field = field if isinstance(field, bytes) else field.encode()
    text = json.dumps({"msgtype": "m.text", "body": "骂人的话"}, ensure_ascii=False).encode()
    event = b'{"type": "m.room.message", "room_id": "%s", "content": %s}' % (
        CHANNEL.encode(),
        text[:-1] + b', "x": ' + field + b"}",
    )
    monkeypatch.setattr(MessageKey, "decrypt", lambda self, message, signer: event)
    status, answer = world.report(report_body(community(), megolm("$a3")))
    assert (status, answer["evidence"]) == (200, [{"event_id": "$a3", "status": "verified"}])
    status, answer = world.admin("POST", f"/reports/{answer['report_id']}/decrypt")
    assert status == 200
    [item] = answer["evidence"]
    assert item["content"] == {"msgtype": "m.text", "body": "骂人的话", "x": shown}
    assert len(compact(item["content"])) <= CONTENT_MAX


def test_an_edited_message_is_two_events_and_the_edit_names_the_original(world: World) -> None:
    _, answer = world.report(report_body(community(), megolm("$a3", "$edit")))
    assert [e["status"] for e in answer["evidence"]] == ["verified", "verified"]
    items = world.governance.reports.content_of(stored(world, answer["report_id"]))
    assert items is not None
    assert "m.relates_to" not in items[0]["content"]
    assert items[1]["content"] == {**plain(A["messages"][5])["content"], **EDITS_A3}


@pytest.mark.parametrize(
    ("evidence", "failure"),
    [
        (megolm("$b0", keys={"$b0": key_of(A, 0)}), "bad_mac"),  # another session's message
        (megolm("$a6"), "other_room"),  # its plaintext names another room
        (megolm("$a7"), "plaintext_not_json"),
        (megolm("$redacted"), "redacted"),
    ],
)
def test_a_check_that_fails_marks_the_evidence_failed(
    world: World, evidence: dict[str, Any], failure: str
) -> None:
    status, answer = world.report(report_body(community(), evidence))
    assert status == 200
    assert answer["evidence"][0]["status"] == "failed"
    report = stored(world, answer["report_id"])
    assert report.evidence[0]["failure"] == failure
    assert report.content is None  # nothing was revealed


def test_events_this_server_does_not_have_are_not_found(world: World) -> None:
    _, answer = world.report(report_body(community(), megolm("$a3", "$gone")))
    assert [e["status"] for e in answer["evidence"]] == ["verified", "not_found"]
    report = stored(world, answer["report_id"])
    assert report.evidence[1] == {
        "type": "megolm",
        "status": "not_found",
        "verified_by": HERE,
        "room_id": CHANNEL,
        "event_id": "$gone",
    }


def test_an_event_of_another_room_is_not_found_in_the_cited_one(world: World) -> None:
    # $spam is in OPEN; Synapse finds events by ID alone, the room must match.
    _, answer = world.report(report_body(community(), room(CHANNEL, "$spam")))
    assert answer["evidence"] == [{"event_id": "$spam", "status": "not_found"}]


def test_an_event_synapse_cannot_serve_counts_as_not_found(
    world: World, caplog: pytest.LogCaptureFixture
) -> None:
    # Such as another server's invite of an account here: Synapse answers 500.
    world.http.respond(
        "GET", r"/v1/rooms/[^/]+/context/%24invite\?.*", 500, {"errcode": "M_UNKNOWN"}
    )
    caplog.set_level(logging.WARNING)
    status, answer = world.report(report_body(dm(), room(DM_CAROL, "$carol", "$invite")))
    assert status == 200
    assert answer["evidence"] == [
        {"event_id": "$carol", "status": "verified"},
        {"event_id": "$invite", "status": "not_found"},
    ]
    assert "could not read a cited event (500)" in caplog.text


def test_unencrypted_rooms_are_read_from_this_servers_copy(world: World) -> None:
    status, answer = world.report(
        report_body(community(), room(OPEN, "$spam", "$spam_name", "$open_encrypted"))
    )
    assert status == 200
    assert [e["status"] for e in answer["evidence"]] == ["verified", "verified", "failed"]
    report = stored(world, answer["report_id"])
    assert report.evidence[2]["failure"] == "encrypted"
    items = world.governance.reports.content_of(report)
    assert items is not None
    assert items[0] == {
        "event_type": "m.room.message",
        "content": {"msgtype": "m.text", "body": "加我领红包"},
    }
    assert items[1]["content"]["displayname"] == "领红包找我"
    assert items[2] is None


def test_direct_messages_are_unverified_leads(world: World) -> None:
    status, answer = world.report(
        report_body(
            dm(),
            room(DM_CAROL, "$carol"),
            direct(
                ("reported", 1_700_000_000_000, "你等着"),
                ("reporter", 1_700_000_100_000, "别骚扰我"),
            ),
        )
    )
    assert status == 200
    assert answer["evidence"] == [
        {"event_id": "$carol", "status": "verified"},
        {"status": "unverified"},
        {"status": "unverified"},
    ]
    report = stored(world, answer["report_id"])
    assert report.evidence[1] == {
        "type": "direct",
        "status": "unverified",
        "from": "reported",
        "ts": 1_700_000_000_000,
    }
    assert "你等着" not in world.dump()
    items = world.governance.reports.content_of(report)
    assert items is not None
    assert items[1] == {"content": {"body": "你等着"}}
    assert items[2] == {"content": {"body": "别骚扰我"}}


def test_a_report_without_evidence_is_taken(world: World) -> None:
    status, answer = world.report(report_body(community(), comment="群主拉人进来骂人"))
    assert status == 200 and answer["evidence"] == []
    report = stored(world, answer["report_id"])
    assert report.comment == "群主拉人进来骂人" and report.content is None


def test_report_ids_follow_the_contract(world: World) -> None:
    bodies = [report_body(community(), comment=str(n)) for n in range(3)]
    ids = {world.report(body)[1]["report_id"] for body in bodies}
    assert len(ids) == 3
    assert all(i.startswith("r_") and len(i) == 24 for i in ids)


def test_without_an_evidence_key_only_the_results_are_kept() -> None:
    world = World(evidence_key=None)
    _, answer = world.report(report_body(community(), megolm("$a3")))
    assert answer["evidence"] == [{"event_id": "$a3", "status": "verified"}]
    report = stored(world, answer["report_id"])
    assert report.evidence[0]["status"] == "verified" and report.content is None


# ---- Errors of the reporter ---------------------------------------------------------------


def evidence_invalid(answer: tuple[int, dict[str, Any]]) -> bool:
    return answer[0] == 400 and answer[1]["errcode"] == USIR_GOVERNANCE_EVIDENCE_INVALID


def target_invalid(answer: tuple[int, dict[str, Any]]) -> bool:
    return answer[0] == 400 and answer[1]["errcode"] == USIR_GOVERNANCE_TARGET_INVALID


def test_the_reporters_own_events_cannot_be_cited(world: World) -> None:
    assert evidence_invalid(world.report(report_body(community(), megolm("$a3", "$own"))))
    assert count(world) == 0


@pytest.mark.parametrize(
    "message_key",
    [None, "", 7, "not base64!", key_of(A, 3)[:-4], key_of(A, 3) + "=", "A" * 220],
)
def test_a_message_key_in_another_format_is_refused(world: World, message_key: Any) -> None:
    entry = megolm("$a4", "$a3", keys={"$a3": message_key})
    status, answer = world.report(report_body(community(), entry))
    assert (status, answer["errcode"]) == (400, USIR_GOVERNANCE_EVIDENCE_INVALID)
    assert answer["error"] == "message_key is not the key of a Megolm message"  # no echo
    assert count(world) == 0


@pytest.mark.parametrize(
    "entry",
    [
        # The first form of the contract: event IDs and one key for them all.
        {"type": "megolm", "room_id": CHANNEL, "event_ids": ["$a3"], "session_key": "AQ"},
        {"type": "megolm", "room_id": CHANNEL, "events": []},
        {"type": "megolm", "room_id": CHANNEL, "events": {"$a3": key_of(A, 3)}},
        {"type": "megolm", "room_id": CHANNEL, "events": ["$a3"]},
        {"type": "megolm", "room_id": CHANNEL, "events": [{"message_key": key_of(A, 3)}]},
        {**megolm("$a3"), "events": megolm("$a3")["events"] * 21},
    ],
)
def test_megolm_evidence_in_another_shape_is_refused(world: World, entry: dict[str, Any]) -> None:
    status, answer = world.report(report_body(community(), entry))
    assert (status, answer["errcode"]) == (400, "M_INVALID_PARAM")
    assert count(world) == 0


@pytest.mark.parametrize(
    ("target", "evidence"),
    [
        (community(), room(OTHER_ROOM, "$other")),  # another community's room
        (community(), room(UNLINKED, "$unlinked")),  # a parent without via
        (community(), room(DM_CAROL, "$carol")),  # a private chat
        (community(), direct(("reported", 1, "x"))),  # direct messages: chats only
        (dm(), room(OPEN, "$spam")),  # not the reported chat
        (community(LOCAL_SPACE, HERE), room(OPEN, "$spam")),
    ],
)
def test_rooms_outside_what_is_reported_are_refused(
    world: World, target: dict[str, Any], evidence: dict[str, Any]
) -> None:
    assert evidence_invalid(world.report(report_body(target, evidence)))
    assert count(world) == 0


@pytest.mark.parametrize("room_id", [CHANNEL, OPEN, PARENTED, CHILD, SPACE])
def test_the_rooms_of_another_servers_community(world: World, room_id: str) -> None:
    event_id = {CHANNEL: "$a3", OPEN: "$spam", PARENTED: "$parented", CHILD: "$child"}.get(
        room_id, "$nothing"
    )
    entry = megolm(event_id) if room_id == CHANNEL else room(room_id, event_id)
    status, _ = world.report(report_body(community(), entry))
    assert status == 200


def test_the_rooms_of_this_servers_community(world: World) -> None:
    status, answer = world.report(
        report_body(community(LOCAL_SPACE, HERE), room(LOCAL_CHAT, "$local"))
    )
    assert status == 200
    assert answer["evidence"] == [{"event_id": "$local", "status": "verified"}]
    assert answer["recipients"] == [{"kind": "this_server"}]  # not listed: invite only


def staged(world: World, creator: str, space_id: str) -> dict[str, Any]:
    """Evidence from a room that ``creator`` made and gave all that a channel of the
    community says of itself."""
    fake = rid("f")
    world.api.create(fake, creator)
    world.api.put(fake, "org.usir.channel", "", marker(space_id), creator)
    world.api.put(fake, "m.space.parent", space_id, {"via": [THERE]}, creator)
    world.api.member(fake, ALICE)
    world.api.store("$staged", fake, CAROL, "m.room.message", {"msgtype": "m.text", "body": "x"})
    return room(fake, "$staged")


@pytest.mark.parametrize(
    ("target", "creator"),
    [
        (community(), ALICE),
        (community(), CAROL),  # on the community's own server
        (community(), "@usir-service:hs3.usir.test"),
        (community(LOCAL_SPACE, HERE), DAVE),
        (community(LOCAL_SPACE, HERE), SERVICE_THERE),
    ],
)
def test_a_room_somebody_made_cannot_be_passed_off_as_a_communitys(
    world: World, target: dict[str, Any], creator: str
) -> None:
    """Or two could say in a chat of their own what is to have a community closed."""
    evidence = staged(world, creator, target["community"]["space_id"])
    assert evidence_invalid(world.report(report_body(target, evidence)))
    assert count(world) == 0


def test_rooms_of_a_community_this_server_has_none_of(world: World) -> None:
    """Its server decides which are its rooms; one that nobody there made is none."""
    evidence = staged(world, SERVICE_THERE, UNKNOWN_SPACE)
    body = report_body(community(UNKNOWN_SPACE, THERE), evidence)
    status, answer = world.report(body)
    assert status == 200
    assert answer["evidence"] == [{"event_id": "$staged", "status": "verified"}]
    staged(world, ALICE, UNKNOWN_SPACE)
    assert evidence_invalid(world.report(body))


@pytest.mark.parametrize(
    "body",
    [
        {"target": community(), "reason": "spam"},  # no v
        report_body(community(), v=2),
        report_body({"kind": "user", "user_id": CAROL}),
        report_body({"kind": "community", "community": {"space_id": SPACE}}),
        report_body(community("not a room")),
        report_body(community(SPACE, "bad server!")),
        report_body(dm(DM_CAROL, "carol")),
        report_body(community(), reason="Spam"),
        report_body(community(), reason="a" * 33),
        report_body(community(), reason=3),
        report_body(community(), comment="x" * 1001),
        report_body(community(), comment="\ud800"),  # half of a surrogate pair
        report_body(community(), comment="a\x00"),  # PostgreSQL has no text with it
        report_body(community(), forward="no"),
        report_body(community(), evidence={"type": "room"}),
        report_body(community(), {"type": "file", "room_id": OPEN}),
        report_body(community(), room(OPEN)),
        report_body(community(), room(OPEN, "not an event")),
        report_body(community(), room(OPEN, "$spam", "$spam")),
        report_body(community(), megolm("$a3", "$a3")),
        report_body(community(), megolm("$a3"), room(CHANNEL, "$a3")),
        report_body(community(), megolm("not an event")),
        report_body(community(), room(OPEN, "$spam"), room(CHANNEL, "$spam")),
        report_body(community(), *[room(OPEN, f"$e{i}") for i in range(21)]),
        report_body(
            community(),
            room(OPEN, *[f"$e{i}" for i in range(15)]),
            room(CHANNEL, *[f"$f{i}" for i in range(6)]),
        ),
        report_body(dm(), direct(("someone", 1, "x"))),
        report_body(dm(), direct(("reported", -1, "x"))),
        report_body(dm(), direct(("reported", True, "x"))),
        report_body(dm(), direct(("reported", 1, "x" * 4001))),
        report_body(dm(), direct(("reported", 1, "\udc00"))),
        report_body(dm(), {"type": "direct", "messages": []}),
    ],
)
def test_bad_requests_are_refused(world: World, body: dict[str, Any]) -> None:
    status, answer = world.report(body)
    assert status == 400, answer
    assert answer["errcode"] in ("M_INVALID_PARAM", "M_MISSING_PARAM", "M_BAD_JSON")
    assert count(world) == 0


def test_twenty_events_and_messages_in_total_are_taken(world: World) -> None:
    body = report_body(
        dm(),
        room(DM_CAROL, "$carol", *[f"$x{i}" for i in range(9)]),
        direct(*[("reported", i, "x") for i in range(10)]),
    )
    status, answer = world.report(body)
    assert status == 200 and len(answer["evidence"]) == 20


def test_long_direct_messages_fit_the_body_limit(world: World) -> None:
    body = report_body(dm(), direct(*[("reported", i, "骚" * 4000) for i in range(20)]))
    status, answer = world.report(body)
    assert status == 200 and len(answer["evidence"]) == 20


# ---- Targets ----------------------------------------------------------------------------


@pytest.mark.parametrize(
    "target",
    [
        community(SPACE, HERE),  # hs2's community named as this server's
        community(SPACE, "hs3.usir.test"),  # created on another server than named
        community(LOCAL_SPACE, THERE),  # this server's community named as hs2's
        community(NOT_A_SPACE, THERE),  # not a space
        community(CHANNEL, THERE),  # a channel
        community(LOCAL_CHAT, HERE),  # a channel of this server
        community(LOCAL_ROOM, HERE),  # a space of this server that is no community
        community(rid("v"), HERE),  # this server has no such community
        dm(DM_CAROL, ALICE),  # the reporter herself
        dm(DM_BOB, CAROL),  # carol is not in it
        dm(OPEN, CAROL),  # a channel
        dm(LOCAL_CHAT, DAVE),
        dm(rid("w"), CAROL),  # a room this server has none of
    ],
)
def test_targets_that_do_not_exist_are_refused(world: World, target: dict[str, Any]) -> None:
    assert target_invalid(world.report(report_body(target)))
    assert count(world) == 0


def test_a_chat_of_others_is_refused(world: World) -> None:
    assert target_invalid(world.report(report_body(dm(DM_BOB, BOB)), user_id=DAVE))


# ---- What happened stays reportable, whatever was done to the room since -----------------

CHAT = rid("k")  # another chat of carol and alice
EVE = f"@eve:{THERE}"
THREAT = [{"event_id": "$threat", "status": "verified"}]


def chat_with_carol(world: World) -> None:
    world.api.invitation(CHAT, ALICE, ("invite", CAROL))
    world.api.create(CHAT, CAROL)
    world.api.member(CHAT, CAROL)
    world.api.member(CHAT, ALICE)
    world.api.store("$threat", CHAT, CAROL, "m.room.message", {"msgtype": "m.text", "body": "等着"})


@pytest.mark.parametrize(
    ("membership", "sender"),
    [("leave", ALICE), ("leave", CAROL), ("ban", CAROL)],
    ids=["left", "put out", "banned"],
)
def test_a_chat_can_be_reported_once_the_reporter_is_out(
    world: World, membership: str, sender: str
) -> None:
    chat_with_carol(world)
    world.api.member(CHAT, ALICE, membership, sender)
    assert CHAT not in world.api.state  # nobody from here is in it
    status, answer = world.report(report_body(dm(CHAT), room(CHAT, "$threat")))
    assert status == 200, answer
    assert answer["evidence"] == THREAT
    assert answer["recipients"] == [
        {"kind": "this_server"},
        {"kind": "peer_server", "server_name": THERE},
    ]
    assert target_invalid(world.report(report_body(dm(CHAT, EVE))))  # was not in it


@pytest.mark.parametrize(
    "steps",
    [
        [("invite", CAROL)],
        [("invite", CAROL), ("leave", ALICE)],
        [("invite", CAROL), ("leave", CAROL)],
        [("invite", CAROL), ("leave", ALICE), ("invite", f"@mallory:{THERE}")],
    ],
    ids=["open", "declined", "taken back", "invited again by another"],
)
def test_whoever_sent_a_chat_request_can_be_reported(
    world: World, steps: list[tuple[str, str]]
) -> None:
    world.api.invitation(CHAT, ALICE, *steps)
    status, answer = world.report(report_body(dm(CHAT), direct(("reported", 1, "加我"))))
    assert status == 200, answer
    assert answer["evidence"] == [{"status": "unverified"}]
    assert target_invalid(world.report(report_body(dm(CHAT, EVE))))
    assert target_invalid(world.report(report_body(dm(CHAT)), user_id=BOB))  # not to him


def test_an_invite_after_the_chat_does_not_hide_the_chat(world: World) -> None:
    chat_with_carol(world)
    world.api.member(CHAT, ALICE, "ban", CAROL)
    world.api.invitation(CHAT, ALICE, ("invite", EVE), ("leave", ALICE))
    status, answer = world.report(report_body(dm(CHAT), room(CHAT, "$threat")))
    assert (status, answer.get("evidence")) == (200, THREAT)


def test_a_chat_on_this_server_that_both_have_left(world: World) -> None:
    world.api.member(DM_BOB, BOB, "leave")
    world.api.member(DM_BOB, ALICE, "leave")
    assert DM_BOB not in world.api.state
    _, answer = world.report(report_body(dm(DM_BOB, BOB), room(DM_BOB, "$bob")))
    assert answer["evidence"] == [{"event_id": "$bob", "status": "verified"}]
    status, _ = world.report(report_body(dm(DM_BOB, ALICE)), user_id=BOB)
    assert status == 200


def test_a_third_account_in_a_chat_changes_nothing(world: World) -> None:
    """Only two belong into one; the app warns of a third (docs/adr/0008)."""
    for other in (BOB, DAVE):  # the other side, and the one who came in
        assert world.report(report_body(dm(GROUP, other)))[0] == 200
    chat_with_carol(world)
    world.api.member(CHAT, EVE)
    world.api.member(CHAT, ALICE, "ban", CAROL)
    assert world.report(report_body(dm(CHAT)))[0] == 200


def test_a_chat_cannot_be_passed_off_as_a_channel(world: World) -> None:
    """Whoever made the room can write a channel's marker into it."""
    chat_with_carol(world)
    world.api.put(CHAT, "org.usir.channel", "", marker(SPACE), CAROL)
    assert resolve(world.module.ctx.rooms.classify(CHAT, remote=True)).is_channel
    assert world.report(report_body(dm(CHAT), room(CHAT, "$threat")))[0] == 200
    # What a community's service account made is no private chat, after a ban either.
    for user_id in (CAROL, ALICE):
        world.api.member(OPEN, user_id)
    world.api.member(OPEN, ALICE, "ban", SERVICE_THERE)
    assert OPEN not in world.api.state
    assert target_invalid(world.report(report_body(dm(OPEN, CAROL))))


def test_a_community_can_be_reported_by_whoever_it_put_out(world: World) -> None:
    for room_id in (SPACE, CHANNEL, CHILD):
        world.api.member(room_id, ALICE)
        world.api.member(room_id, ALICE, "ban", SERVICE_THERE)
        assert room_id not in world.api.state
    status, answer = world.report(
        report_body(community(), megolm("$a3"), room(CHILD, "$child", "$gone"))
    )
    assert status == 200, answer
    assert [e["status"] for e in answer["evidence"]] == ["verified", "verified", "not_found"]
    assert DIRECTORY in answer["recipients"]  # it was listed when alice was put out
    # A room that was never the community's is still none of its rooms.
    assert evidence_invalid(world.report(report_body(community(), room(OTHER_ROOM, "$other"))))


def test_events_of_rooms_that_are_gone_are_not_found(world: World) -> None:
    world.api.purge(OPEN)
    status, answer = world.report(
        report_body(community(), room(OPEN, "$spam"), megolm("$a3"), room(rid("w"), "$w"))
    )
    assert status == 200, answer
    assert answer["evidence"] == [
        {"event_id": "$spam", "status": "not_found"},
        {"event_id": "$a3", "status": "verified"},
        {"event_id": "$w", "status": "not_found"},
    ]


def test_nothing_is_read_from_a_room_the_reporter_never_saw(world: World) -> None:
    """bob's chat with carol, which he has left. Nobody can say any more what the room was,
    so what was said there does not pass for said in the reported community."""
    chat = rid("h")
    world.api.create(chat, CAROL)
    for membership in ("join", "leave"):
        world.api.member(chat, BOB, membership)
    world.api.store("$theirs", chat, CAROL, "m.room.message", {"msgtype": "m.text", "body": "x"})
    _, answer = world.report(report_body(community(), room(chat, "$theirs")))
    assert answer["evidence"] == [{"event_id": "$theirs", "status": "not_found"}]
    # Nor does a made-up room ID get at an event of another room.
    _, answer = world.report(report_body(community(), room(rid("w"), "$other")))
    assert answer["evidence"] == [{"event_id": "$other", "status": "not_found"}]


def test_a_dissolved_community_of_this_server(world: World) -> None:
    world.api.put(LOCAL_CHAT, "org.usir.channel", "", marker(LOCAL_SPACE), SERVICE_HERE)
    body = report_body(community(LOCAL_SPACE, HERE), room(LOCAL_CHAT, "$local"))
    world.dissolve(LOCAL_SPACE)
    for known in (True, False):  # WP2 knows the channel until it starts again
        status, answer = world.report(body)
        assert status == 200, (known, answer)
        assert answer["evidence"] == [{"event_id": "$local", "status": "verified"}]
        world.classes.pop(LOCAL_CHAT, None)
    world.api.purge(LOCAL_CHAT)
    _, answer = world.report(body)
    assert answer["evidence"] == [{"event_id": "$local", "status": "not_found"}]
    assert answer["recipients"] == [{"kind": "this_server"}]
    world.api.purge(LOCAL_SPACE)
    assert target_invalid(world.report(body))


def test_only_what_the_service_account_made_is_a_dissolved_community(world: World) -> None:
    for room_id, creator, space in ((rid("i"), DAVE, True), (rid("j"), SERVICE_HERE, False)):
        world.api.create(room_id, creator, space=space)
        world.api.put(room_id, "org.usir.community.dissolved", "", {"v": 1}, creator)
        assert target_invalid(world.report(report_body(community(room_id, HERE))))
    # Nor does a room somebody made belong to a community because it says so.
    world.api.put(rid("i"), "org.usir.channel", "", marker(LOCAL_SPACE), DAVE)
    body = report_body(community(LOCAL_SPACE, HERE), room(rid("i"), "$local"))
    assert evidence_invalid(world.report(body))


def test_a_community_this_server_has_none_of_goes_to_its_server(world: World) -> None:
    status, answer = world.report(report_body(community(UNKNOWN_SPACE, THERE)))
    assert status == 200
    assert answer["recipients"] == [
        {"kind": "this_server"},
        {"kind": "community_server", "server_name": THERE},
    ]
    assert stored(world, answer["report_id"]).listed is None


def test_a_community_that_is_not_listed_does_not_go_to_the_directory(world: World) -> None:
    _, answer = world.report(report_body(community(OTHER_SPACE, THERE)))
    assert DIRECTORY not in answer["recipients"]
    assert stored(world, answer["report_id"]).listed is False


@pytest.mark.parametrize(
    ("event_type", "content"),
    [
        ("org.usir.community", {"v": 1, "join_mode": "invite"}),
        ("org.usir.community.listing", {"v": 1, "listed": False}),
        ("org.usir.community.dissolved", {"v": 1, "dissolved_ts": 1}),
    ],
)
def test_what_counts_as_listed(world: World, event_type: str, content: dict[str, Any]) -> None:
    world.api.put(SPACE, event_type, "", content)
    _, answer = world.report(report_body(community()))
    assert DIRECTORY not in answer["recipients"]


def test_private_chats_go_to_the_other_accounts_server(world: World) -> None:
    _, answer = world.report(report_body(dm(), room(DM_CAROL, "$carol")))
    assert answer["recipients"] == [
        {"kind": "this_server"},
        {"kind": "peer_server", "server_name": THERE},
    ]
    _, answer = world.report(report_body(dm(DM_BOB, BOB), room(DM_BOB, "$bob")))
    assert answer["recipients"] == [{"kind": "this_server"}]


def test_not_forwarding_still_tells_the_directory(world: World) -> None:
    _, answer = world.report(report_body(community(), forward=False))
    assert answer["recipients"] == [{"kind": "this_server"}, DIRECTORY]
    _, answer = world.report(report_body(dm(), forward=False))
    assert answer["recipients"] == [{"kind": "this_server"}]
    report = stored(world, answer["report_id"])
    assert report.recipients == []


def test_reports_do_not_go_to_servers_this_server_does_not_deal_with(world: World) -> None:
    resolve(world.governance.blocked.put(THERE, None, 1))
    _, answer = world.report(report_body(community()))
    assert answer["recipients"] == [{"kind": "this_server"}, DIRECTORY]
    _, answer = world.report(report_body(dm()))
    assert answer["recipients"] == [{"kind": "this_server"}]


def test_reports_do_not_go_to_servers_without_the_module(world: World) -> None:
    """With interop off (the default), only servers whose /version shows the module."""

    async def plain_synapse(server_name: str) -> Any:
        return {"server": {"name": "Synapse"}}

    world.governance.servers.probe = InteropProbe(plain_synapse, lambda: 0)
    assert resolve(world.governance.servers.probe.probe(THERE)) is False
    _, answer = world.report(report_body(community()))
    assert answer["recipients"] == [{"kind": "this_server"}, DIRECTORY]
    _, answer = world.report(report_body(dm()))
    assert answer["recipients"] == [{"kind": "this_server"}]


def test_without_a_directory_listed_communities_stay_here() -> None:
    world = World(directory_url=None)
    _, answer = world.report(report_body(community()))
    assert answer["recipients"] == [
        {"kind": "this_server"},
        {"kind": "community_server", "server_name": THERE},
    ]


# ---- The recipients before sending (previewReportRecipients) ----------------------------


def preview_body(target: dict[str, Any], **extra: Any) -> dict[str, Any]:
    return {"v": 1, "target": target, **extra}


def asking(world: World, answer: Any) -> list[str]:
    """Probes ``world``'s servers with ``answer`` (an exception is raised); the servers
    asked, in order."""
    asked: list[str] = []

    async def fetch(server_name: str) -> Any:
        asked.append(server_name)
        if isinstance(answer, Exception):
            raise answer
        return answer

    world.governance.servers.probe = InteropProbe(fetch, lambda: 0)
    return asked


USIR = {"v": 1, "module_version": "0.1.0", "features": ["reports"]}
PLAIN_SYNAPSE = {"server": {"name": "Synapse"}}


@pytest.mark.parametrize(
    ("target", "forward"),
    [
        (community(), True),  # listed, created on hs2
        (community(), False),
        (community(OTHER_SPACE, THERE), True),  # not listed
        (community(UNKNOWN_SPACE, THERE), True),  # this server has none of it
        (community(LOCAL_SPACE, HERE), True),  # this server's own
        (dm(), True),  # carol is on hs2
        (dm(), False),
        (dm(DM_BOB, BOB), True),  # bob is on this server
    ],
)
def test_the_preview_lists_the_recipients_the_report_gets(
    world: World, target: dict[str, Any], forward: bool
) -> None:
    asking(world, USIR)
    status, answer = world.preview(preview_body(target, forward=forward))
    assert status == 200, answer
    _, sent = world.report(report_body(target, forward=forward))
    assert answer == {"v": 1, "recipients": sent["recipients"]}


def test_without_forward_the_preview_forwards(world: World) -> None:
    asking(world, USIR)
    _, answer = world.preview(preview_body(community()))
    assert answer["recipients"] == [
        {"kind": "this_server"},
        {"kind": "community_server", "server_name": THERE},
        DIRECTORY,
    ]


def test_the_preview_keeps_hands_over_and_counts_nothing(world: World) -> None:
    asking(world, USIR)
    resolve(world.module.ctx.tunables.update({REPORTS_PER_DAY: 1}))
    for _ in range(5):
        assert world.preview(preview_body(community()))[0] == 200
        assert world.preview(preview_body(dm()))[0] == 200
    assert count(world) == 0
    assert world.api.db.query("SELECT report_id FROM usir_governance_handovers") == []
    assert world.report(report_body(community()))[0] == 200  # the day's one report


def test_the_preview_asks_a_server_it_knows_nothing_of(world: World) -> None:
    """With interop off (the default), a server without the module gets no report: the
    preview finds out before it answers, so the report sent next goes where it said."""
    asked = asking(world, PLAIN_SYNAPSE)
    _, answer = world.preview(preview_body(community()))
    assert answer["recipients"] == [{"kind": "this_server"}, DIRECTORY]
    assert asked == [THERE]
    _, sent = world.report(report_body(community()))
    assert sent["recipients"] == answer["recipients"]
    _, answer = world.preview(preview_body(dm()))
    assert answer["recipients"] == [{"kind": "this_server"}]
    assert asked == [THERE]  # remembered


def test_a_server_the_preview_cannot_reach_still_gets_the_report(world: World) -> None:
    """As when the report is handed over: unreachable is not refused."""
    asking(world, ConnectionRefusedError())
    _, answer = world.preview(preview_body(dm()))
    assert answer["recipients"] == [
        {"kind": "this_server"},
        {"kind": "peer_server", "server_name": THERE},
    ]


def test_the_preview_asks_no_one_it_need_not(world: World) -> None:
    asked = asking(world, USIR)
    world.preview(preview_body(community(), forward=False))
    world.preview(preview_body(dm(DM_BOB, BOB)))  # this server
    resolve(world.governance.blocked.put(THERE, None, 1))
    _, answer = world.preview(preview_body(community()))
    assert answer["recipients"] == [{"kind": "this_server"}, DIRECTORY]
    assert asked == []


@pytest.mark.parametrize(
    "target",
    [
        community(SPACE, HERE),
        community(LOCAL_SPACE, THERE),
        community(rid("v"), HERE),
        dm(DM_CAROL, ALICE),
        dm(rid("w"), CAROL),
    ],
)
def test_the_preview_checks_the_target(world: World, target: dict[str, Any]) -> None:
    assert target_invalid(world.preview(preview_body(target)))


@pytest.mark.parametrize(
    "body",
    [
        {},
        {"v": 2, "target": community()},
        {"v": 1},
        {"v": 1, "target": {"kind": "room"}},
        {"v": 1, "target": community(), "forward": "no"},
    ],
)
def test_bad_previews_are_refused(world: World, body: dict[str, Any]) -> None:
    status, answer = world.preview(body)
    assert status == 400, answer


def test_the_preview_takes_no_evidence(world: World) -> None:
    body = report_body(community(), megolm("$a3", "$a4"), comment="x" * 4000)
    status, answer = world.preview(body)
    assert (status, answer["errcode"]) == (413, "M_TOO_LARGE")


def test_previews_need_an_account_and_are_limited(world: World) -> None:
    asking(world, USIR)
    request = FakeRequest(
        "POST", constants.HTTP_CLIENT_V1 + "/reports/recipients", json_body={"v": 1}
    )
    assert world._dispatch(Group.CLIENT, request)[0] == 401
    world.api.users[ALICE].suspended = True
    status, answer = world.preview(preview_body(community()))
    assert (status, answer["errcode"]) == (403, "M_USER_SUSPENDED")
    world.api.users[ALICE].suspended = False
    for _ in range(30):
        assert world.preview(preview_body(community()))[0] == 200
    status, answer = world.preview(preview_body(community()))
    assert (status, answer["errcode"]) == (429, "M_LIMIT_EXCEEDED")
    assert world.preview(preview_body(community()), user_id=BOB)[0] == 200  # per account
    world.api.clock.advance(1000)
    assert world.preview(preview_body(community()))[0] == 200


# ---- Who may report, and how often ------------------------------------------------------


def test_reports_need_an_account(world: World) -> None:
    request = FakeRequest("POST", constants.HTTP_CLIENT_V1 + "/reports", json_body={"v": 1})
    status, _ = world._dispatch(Group.CLIENT, request)
    assert status == 401


def test_suspended_accounts_cannot_report(world: World) -> None:
    world.api.users[ALICE].suspended = True
    status, answer = world.report(report_body(community()))
    assert (status, answer["errcode"]) == (403, "M_USER_SUSPENDED")
    assert count(world) == 0


def test_each_account_reports_a_limited_number_of_times_a_day(world: World) -> None:
    resolve(world.module.ctx.tunables.update({REPORTS_PER_DAY: 2}))
    assert world.report(report_body(community()))[0] == 200
    assert world.report(report_body(community()))[0] == 200
    status, answer = world.report(report_body(community()))
    assert (status, answer["errcode"]) == (429, "M_LIMIT_EXCEEDED")
    assert answer["retry_after_ms"] > 0
    assert world.report(report_body(community()), user_id=BOB)[0] == 200  # per account
    world.api.clock.advance(12 * 60 * 60 * 1000)  # half a day: one more
    assert world.report(report_body(community()))[0] == 200
    assert world.report(report_body(community()))[0] == 429


def test_the_log_has_counts_only(world: World, caplog: pytest.LogCaptureFixture) -> None:
    caplog.set_level(logging.DEBUG)
    body = report_body(
        dm(),
        room(DM_CAROL, "$carol"),
        direct(("reported", 1, "你等着")),
        comment="对方一直骚扰",
    )
    world.report(body)
    world.report(report_body(community(), megolm("$a3", "$a4")))
    text = "\n".join(r.getMessage() for r in caplog.records)
    assert "taken: 2 evidence entries, 1 verified" in text
    for secret in (ALICE, CAROL, DM_CAROL, CHANNEL, "你等着", "对方一直骚扰", key_of(A, 3)):
        assert secret not in text


# ---- No answer arrived, and the app sends the report again -------------------------------


def test_a_report_sent_again_is_the_same_report(world: World) -> None:
    body = report_body(community(), megolm("$a3"), room(OPEN, "$spam"), comment="群里发辱骂")
    first = world.report(body)
    world.api.clock.advance(AGAIN_MS - 1)
    assert first[0] == 200 and world.report(body) == first
    assert count(world) == 1
    handed_over = world.api.db.query("SELECT COUNT(*) FROM usir_governance_handovers")
    assert handed_over == [(len(first[1]["recipients"]) - 1,)]


@pytest.mark.parametrize(
    "other",
    [
        {"comment": "又发了一条"},
        {"reason": "hate"},
        {"forward": False},
        {"target": dm(DM_BOB, BOB)},
        {"evidence": []},
        {"evidence": [direct(("reported", 1, "你等着瞧"))]},
    ],
)
def test_a_report_that_differs_is_another_one(world: World, other: dict[str, Any]) -> None:
    body = report_body(dm(), direct(("reported", 1, "你等着")))
    world.report(body)
    assert world.report(body | other)[0] == 200
    assert count(world) == 2


def test_the_same_about_another_community_is_another_report(world: World) -> None:
    for space_id in (UNKNOWN_SPACE, rid("v")):
        assert world.report(report_body(community(space_id, THERE)))[0] == 200
    assert count(world) == 2


def test_two_accounts_who_say_the_same_have_two_reports(world: World) -> None:
    body = report_body(community())
    assert world.report(body)[1] != world.report(body, user_id=BOB)[1]
    assert count(world) == 2


def test_sent_again_when_more_can_be_checked_it_is_another_one(world: World) -> None:
    """The message had not arrived here yet."""
    late = world.api.events.pop("$carol")
    body = report_body(dm(), room(DM_CAROL, "$carol"))
    assert [e["status"] for e in world.report(body)[1]["evidence"]] == ["not_found"]
    world.api.events["$carol"] = late
    assert [e["status"] for e in world.report(body)[1]["evidence"]] == ["verified"]
    assert count(world) == 2


def test_later_or_once_it_is_dealt_with_the_same_is_a_new_report(world: World) -> None:
    body = report_body(community())
    ids = []
    for wait in (0, AGAIN_MS, 0):
        world.api.clock.advance(wait)
        ids.append(world.report(body)[1]["report_id"])
        if len(ids) == 2:
            done = {"v": 1, "outcome": "no_action"}
            assert world.admin("PUT", f"/reports/{ids[1]}/resolution", done)[0] == 200
    assert len(set(ids)) == 3 == count(world)
    assert world.report(body)[1]["report_id"] == ids[2]


def test_sent_twice_at_the_same_moment_it_is_taken_once(
    world: World, monkeypatch: pytest.MonkeyPatch
) -> None:
    store = world.governance.reports.store
    insert, written = store.insert, defer.Deferred[None]()

    async def slowly(*args: Any) -> None:
        await written
        await insert(*args)

    monkeypatch.setattr(store, "insert", slowly)
    first, second = (started(world.reporting(report_body(community()))) for _ in range(2))
    assert not first.called and not second.called
    written.callback(None)
    assert first.result == second.result and first.result[0] == 200
    assert count(world) == 1


# ---- Evidence, by itself ----------------------------------------------------------------


def test_evidence_without_entries() -> None:
    assert parse_evidence(None) == [] and parse_evidence([]) == []


def test_the_evidence_key_binds_the_content_to_its_report() -> None:
    from usir_synapse.governance.evidence import EvidenceSealError, Sealed

    key = EvidenceKey(bytes(range(32)))
    sealed = key.seal("r_" + "A" * 22, [Sealed("m.room.message", {"body": "测试"}), None])
    assert key.open("r_" + "A" * 22, sealed) == [
        {"event_type": "m.room.message", "content": {"body": "测试"}},
        None,
    ]
    assert "测试" not in sealed and sealed.startswith("1.")
    with pytest.raises(EvidenceSealError):
        key.open("r_" + "B" * 22, sealed)
    with pytest.raises(EvidenceSealError):
        EvidenceKey(bytes(range(1, 33))).open("r_" + "A" * 22, sealed)
    with pytest.raises(EvidenceSealError):
        key.open("r_" + "A" * 22, sealed[:-2])
    assert key.seal("r_" + "A" * 22, [None]) != key.seal("r_" + "A" * 22, [None])  # nonces


def test_the_evidence_key_from_the_config(tmp_path: Any) -> None:
    secret = base64.b64encode(bytes(range(40))).decode()
    path = tmp_path / "evidence_key"
    path.write_text(secret + "\n", encoding="ascii")
    assert EvidenceKey.from_config({}) is None
    assert EvidenceKey.from_config({"evidence_key": secret}) is not None
    assert EvidenceKey.from_config({"evidence_key_path": str(path)}) is not None
    assert repr(EvidenceKey.from_config({"evidence_key": secret})) == "EvidenceKey(...)"
    for bad in (
        {"evidence_key": secret, "evidence_key_path": str(path)},
        {"evidence_key": base64.b64encode(b"short").decode()},
        {"evidence_key": "not base64 !"},
        {"evidence_key": 3},
        {"evidence_key_path": str(tmp_path / "missing")},
    ):
        with pytest.raises(ValueError) as e:
            EvidenceKey.from_config(bad)
        assert secret not in str(e.value)
