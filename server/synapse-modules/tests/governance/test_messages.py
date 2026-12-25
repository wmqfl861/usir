# SPDX-License-Identifier: AGPL-3.0-only
"""An operator deletes reported messages from the channels of this server's communities
(admin-governance.yaml, ``deleteReportedMessages``), and whoever wrote one learns why
(client-governance.yaml, ``getMessageDeletion``)."""

from __future__ import annotations

import json
import logging
from typing import Any
from urllib.parse import quote

import pytest
from synapse.api.errors import SynapseError
from wp10_report_fakes import (
    ALICE,
    BOB,
    CAROL,
    DAVE,
    DM_BOB,
    HERE,
    LOCAL_CHAT,
    LOCAL_SPACE,
    OPEN,
    SERVICE_HERE,
    World,
    community,
    dm,
    report_body,
    room,
)

from usir_synapse.common import constants
from usir_synapse.common.router import Group
from usir_synapse.common.testing import FakeRequest

TOLD = {"reason": "spam", "message": "同样的广告发了三遍。\n申诉：写信来"}


class Server(World):
    """hs1, with three messages in the only channel of its own community."""

    def __init__(self) -> None:
        super().__init__()
        self.api.put(LOCAL_CHAT, "m.room.name", "", {"name": "大厅"}, SERVICE_HERE)
        for event_id, sender in (("$ad1", DAVE), ("$ad2", DAVE), ("$far", CAROL)):
            body = f"加我领红包 {event_id}"
            self.api.store(
                event_id, LOCAL_CHAT, sender, "m.room.message", {"msgtype": "m.text", "body": body}
            )
        self.api.store(
            "$name",
            LOCAL_CHAT,
            DAVE,
            "m.room.member",
            {"membership": "join", "displayname": "领红包找我"},
            state_key=DAVE,
        )

    def cite(self, *event_ids: str, **report: Any) -> str:
        """Alice reports the community with these messages in it."""
        body = report_body(community(LOCAL_SPACE, HERE), room(LOCAL_CHAT, *event_ids), **report)
        status, answer = self.report(body)
        assert status == 200, answer
        return str(answer["report_id"])

    def delete(self, report_id: str, *event_ids: str, **words: Any) -> tuple[int, dict[str, Any]]:
        body = {"v": 1, "event_ids": list(event_ids), **words}
        return self.admin("POST", f"/reports/{report_id}/deletions", body)

    def deleted(self, report_id: str) -> list[dict[str, Any]] | None:
        """What the report says of its messages that are deleted."""
        status, answer = self.admin("GET", f"/reports/{report_id}")
        assert status == 200, answer
        return answer["report"].get("deleted_messages")  # type: ignore[no-any-return]

    def asks(
        self, user_id: str, event_id: str = "$ad1", room_id: str = LOCAL_CHAT
    ) -> tuple[int, dict[str, Any]]:
        """What the server tells one of its accounts about a message that is gone."""
        path = f"/messages/{quote(room_id, safe='')}/{quote(event_id, safe='')}/deletion"
        request = FakeRequest(
            "GET", constants.HTTP_CLIENT_V1 + path, access_token=self.tokens[user_id]
        )
        return self._dispatch(Group.CLIENT, request)


@pytest.fixture
def server() -> Server:
    return Server()


# ---- What is deleted ------------------------------------------------------------------------


def test_the_service_account_deletes_what_was_reported(server: Server) -> None:
    report_id = server.cite("$ad1", "$ad2", "$far")
    assert server.deleted(report_id) is None
    server.api.clock.advance(5000)
    status, answer = server.delete(report_id, "$ad1", "$far", note="court order 7")
    assert (status, answer) == (200, {"v": 1, "gone": []})
    assert server.api.sent == [
        {
            "type": "m.room.redaction",
            "room_id": LOCAL_CHAT,
            "sender": SERVICE_HERE,
            "content": {"redacts": event_id},
        }
        for event_id in ("$ad1", "$far")
    ]
    now = server.api.clock.now_ms
    assert server.deleted(report_id) == [
        {"event_id": event_id, "deleted_ts": now, "note": "court order 7"}
        for event_id in ("$ad1", "$far")
    ]
    assert server.actions() == [("ak", "report.delete_messages", report_id, "court order 7")]


def test_every_report_that_cites_a_message_shows_that_it_is_deleted(server: Server) -> None:
    first, second, other = server.cite("$ad1"), server.cite("$ad2", "$ad1"), server.cite("$ad2")
    server.delete(first, "$ad1")
    assert server.deleted(first) == server.deleted(second)
    assert server.deleted(other) is None


def test_what_was_kept_for_the_report_stays(server: Server) -> None:
    report_id = server.cite("$ad1")
    server.delete(report_id, "$ad1")
    _, answer = server.admin("POST", f"/reports/{report_id}/decrypt")
    assert answer["evidence"][0]["content"]["body"] == "加我领红包 $ad1"


def test_a_message_that_somebody_else_deleted_is_gone(server: Server) -> None:
    report_id = server.cite("$ad1", "$ad2", "$far")
    server.api.redact("$ad1", DAVE)
    del server.api.events["$ad2"]  # past its retention
    assert server.delete(report_id, "$ad1", "$ad2", told=TOLD) == (
        200,
        {"v": 1, "gone": ["$ad1", "$ad2"]},
    )
    assert server.api.sent == [] and server.actions() == []
    assert server.deleted(report_id) is None
    assert server.asks(DAVE)[0] == 404


# ---- What cannot be deleted -----------------------------------------------------------------


@pytest.mark.parametrize(
    "event_ids",
    [
        ["$local"],  # there, but nobody reported it
        ["$ad1", "$local"],
        ["$name"],  # reported, but it is who the account is, and no message
        ["$ad1", "$name"],
        [],
        ["ad1"],
        ["$ad1"] * 21,
        [1],
        "$ad1",
        None,
    ],
)
def test_only_messages_that_were_reported(server: Server, event_ids: Any) -> None:
    report_id = server.cite("$ad1", "$name")
    body = {"v": 1, "event_ids": event_ids}
    status, answer = server.admin("POST", f"/reports/{report_id}/deletions", body)
    assert (status, answer["errcode"]) == (400, "M_INVALID_PARAM")
    assert server.api.sent == [] and server.actions() == []


def test_a_message_named_twice_is_deleted_once(server: Server) -> None:
    assert server.delete(server.cite("$ad1"), "$ad1", "$ad1")[0] == 200
    assert len(server.api.sent) == 1


def test_only_what_this_server_found_to_be_real(server: Server) -> None:
    """Another server's word is not enough, as it may well side with its own users."""
    report_id = server.cite("$ad1", "$ad2")
    # As a report that hs2 handed over, of which this server could check the second only.
    evidence = [{"verified_by": "hs2.usir.test"}, {"verified_by": HERE}]
    sql = "SELECT evidence FROM usir_governance_reports"
    kept = json.loads(server.api.db.query(sql)[0][0])
    kept = [{**item, **other} for item, other in zip(kept, evidence, strict=True)]
    server.api.db.query(
        "UPDATE usir_governance_reports SET origin = 'inbound', from_server = 'hs2.usir.test',"
        " evidence = ?",
        (json.dumps(kept),),
    )
    assert server.delete(report_id, "$ad1")[0] == 400
    assert server.delete(report_id, "$ad2")[0] == 200


def test_only_in_the_communities_of_this_server(server: Server) -> None:
    _, answer = server.report(report_body(community(), room(OPEN, "$spam")))
    status, answer = server.delete(answer["report_id"], "$spam")
    assert (status, answer["errcode"]) == (409, "USIR_GOVERNANCE_NOT_LOCAL")
    # Nor in private chats: the service account is in none of them.
    _, answer = server.report(report_body(dm(DM_BOB, BOB), room(DM_BOB, "$bob")))
    status, answer = server.delete(answer["report_id"], "$bob")
    assert (status, answer["errcode"]) == (400, "M_INVALID_PARAM")
    # And not once the community is dissolved, whose channels go a few minutes later: it is no
    # community any more as soon as everybody is out.
    report_id = server.cite("$ad1")
    server.api.put(LOCAL_SPACE, "org.usir.community.dissolved", "", {"v": 1}, SERVICE_HERE)
    status, answer = server.delete(report_id, "$ad1")
    assert (status, answer["errcode"]) == (410, "USIR_COMMUNITY_DISSOLVED")
    server.dissolve(LOCAL_SPACE)
    status, answer = server.delete(report_id, "$ad1")
    assert (status, answer["errcode"]) == (404, "USIR_COMMUNITY_NOT_FOUND")
    assert server.api.sent == [] and server.actions() == []


def test_only_with_the_admin_session(server: Server) -> None:
    path = f"/reports/{server.cite('$ad1')}/deletions"
    body = {"v": 1, "event_ids": ["$ad1"]}
    for cookie in (None, "not-a-session"):
        assert server.admin("POST", path, body, cookie=cookie)[0] == 401
    unknown = f"/reports/r_{'A' * 22}/deletions"
    status, answer = server.admin("POST", unknown, body)
    assert (status, answer["errcode"]) == (404, "USIR_GOVERNANCE_REPORT_NOT_FOUND")
    assert server.admin("POST", path, {"event_ids": ["$ad1"]})[0] == 400  # no v
    assert server.api.sent == []


# ---- What whoever wrote it is told ----------------------------------------------------------


def test_the_sender_learns_why(server: Server) -> None:
    report_id = server.cite("$ad1", "$ad2")
    now = server.api.clock.now_ms
    server.delete(report_id, "$ad1", note="reported by Alice", told=TOLD)
    server.api.clock.advance(5000)
    # And not the note.
    assert server.asks(DAVE) == (200, {"v": 1, "deletion": {"deleted_ts": now, **TOLD}})
    assert server.deleted(report_id) == [
        {"event_id": "$ad1", "deleted_ts": now, "note": "reported by Alice", "told": TOLD}
    ]
    deleted, told = server.actions()
    assert deleted == ("ak", "report.delete_messages", report_id, "reported by Alice")
    assert told[:3] == ("ak", "report.tell_sender", report_id)
    assert json.loads(told[3] or "") == TOLD


def test_an_operator_may_say_nothing(server: Server) -> None:
    now = server.api.clock.now_ms
    server.delete(server.cite("$ad1"), "$ad1")
    assert server.asks(DAVE) == (200, {"v": 1, "deletion": {"deleted_ts": now}})


def test_nobody_else_learns_anything(server: Server) -> None:
    server.delete(server.cite("$ad1", "$far"), "$ad1", "$far", told=TOLD)
    nothing = server.asks(DAVE, "$ad2")  # it is there
    assert (nothing[0], nothing[1]["errcode"]) == (404, "M_NOT_FOUND")
    assert server.asks(ALICE) == nothing  # who reported it
    assert server.asks(BOB, "$far") == nothing
    assert server.asks(DAVE, room_id=OPEN) == nothing
    for room_id, event_id in ((LOCAL_CHAT, "ad1"), ("general", "$ad1")):
        assert server.asks(DAVE, event_id, room_id)[1]["errcode"] == "M_INVALID_PARAM"


def test_what_is_written_can_be_changed_later(server: Server) -> None:
    report_id = server.cite("$ad1", "$ad2")
    now = server.api.clock.now_ms
    server.delete(report_id, "$ad1", "$ad2", note="for us", told=TOLD)
    sent = list(server.api.sent)
    server.api.clock.advance(5000)
    better = {"reason": "scam"}
    assert server.delete(report_id, "$ad2", note="for us", told=better)[0] == 200
    assert server.asks(DAVE, "$ad2") == (200, {"v": 1, "deletion": {"deleted_ts": now, **better}})
    assert server.asks(DAVE, "$ad1")[1]["deletion"] == {"deleted_ts": now, **TOLD}
    assert server.delete(report_id, "$ad1", "$ad2")[0] == 200
    assert server.deleted(report_id) == [
        {"event_id": event_id, "deleted_ts": now} for event_id in ("$ad1", "$ad2")
    ]
    assert server.api.sent == sent  # nothing is deleted twice
    # Once for the two messages, and only what is new.
    assert [action[1::2] for action in server.actions()] == [
        ("report.delete_messages", "for us"),
        ("report.tell_sender", json.dumps(TOLD, ensure_ascii=False)),
        ("report.tell_sender", '{"reason": "scam"}'),
        ("report.note_deletion", None),
        ("report.tell_sender", "{}"),
    ]


def test_it_can_be_written_after_the_message_is_past_its_retention(server: Server) -> None:
    report_id = server.cite("$ad1")
    server.delete(report_id, "$ad1")
    del server.api.events["$ad1"]
    assert server.delete(report_id, "$ad1", told=TOLD) == (200, {"v": 1, "gone": []})
    assert server.asks(DAVE)[1]["deletion"]["reason"] == "spam"


# ---- When something fails -------------------------------------------------------------------


def test_what_synapse_does_not_delete_can_be_tried_again(server: Server) -> None:
    report_id = server.cite("$ad1", "$ad2", "$far")
    synapse = server.api.create_and_send_event_into_room

    async def not_the_second(event_dict: dict[str, Any]) -> None:
        if event_dict["content"]["redacts"] == "$ad2":
            raise SynapseError(500, "the database is full")
        await synapse(event_dict)

    server.api.create_and_send_event_into_room = not_the_second  # type: ignore[method-assign]
    assert server.delete(report_id, "$ad1", "$ad2", "$far", told=TOLD)[0] == 500
    assert [m["event_id"] for m in server.deleted(report_id) or []] == ["$ad1"]
    assert server.asks(DAVE, "$ad1")[0] == 200 and server.asks(DAVE, "$ad2")[0] == 404
    server.api.create_and_send_event_into_room = synapse  # type: ignore[method-assign]
    assert server.delete(report_id, "$ad1", "$ad2", "$far", told=TOLD)[0] == 200
    assert [m["event_id"] for m in server.deleted(report_id) or []] == ["$ad1", "$ad2", "$far"]


def test_what_could_not_be_written_down_can_be_tried_again(server: Server) -> None:
    report_id = server.cite("$ad1")
    table = "usir_governance_deleted_messages"
    server.api.db.conn.execute(
        f"CREATE TRIGGER full BEFORE INSERT ON {table} BEGIN SELECT RAISE(ABORT, 'full'); END"
    )
    with pytest.raises(Exception, match="full"):
        server.delete(report_id, "$ad1", told=TOLD)
    assert server.deleted(report_id) is None and len(server.api.sent) == 1
    server.api.db.conn.execute("DROP TRIGGER full")
    assert server.delete(report_id, "$ad1", told=TOLD) == (200, {"v": 1, "gone": []})
    assert len(server.api.sent) == 1
    assert server.asks(DAVE)[1]["deletion"]["reason"] == "spam"


def test_the_logs_say_nothing_of_the_message(
    server: Server, caplog: pytest.LogCaptureFixture
) -> None:
    caplog.set_level(logging.DEBUG)
    report_id = server.cite("$ad1")
    server.delete(report_id, "$ad1", note="for us", told=TOLD)
    for private in ("红包", "广告", "for us", DAVE, "$ad1"):
        assert private not in caplog.text
    assert f"admin ak: report.delete_messages {report_id}" in caplog.text
