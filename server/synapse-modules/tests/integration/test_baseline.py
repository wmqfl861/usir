# SPDX-License-Identifier: AGPL-3.0-only
"""The configuration baseline inside a real Synapse 1.167.0, on SQLite.

Synapse loads server/deploy/dev/synapse/baseline.yaml first and the integration test's
own configuration after it, which sets no rate limit but ``rc_login``, so every other
limit is the baseline's. Checks the acceptance criterion of the baseline: a reviewer
approves ten new members in a row into a community of 30 channels (310 invites, then
310 joins) without a single 429. Messages are limited by the module instead of
``rc_message``: per account, every event that is not a state event, the service
account exempt. Prints how long the approvals took; run with ``-s`` to see it.
"""

from __future__ import annotations

import json
import time
import urllib.parse
from collections.abc import Iterator
from pathlib import Path
from typing import Any

import pytest
from probe_module import COMMUNITY_CHANNELS, SERVICE_MESSAGES
from test_synapse import Server, admin_cookie, dev_login, free_port, run_synapse, write_config

from tests.auth.smtp_sink import SmtpSink
from usir_synapse.common.messages import MESSAGE

pytestmark = pytest.mark.integration

BASELINE = Path(__file__).resolve().parents[3] / "deploy" / "dev" / "synapse" / "baseline.yaml"
APPROVALS = 10


@pytest.fixture(scope="module")
def baseline(tmp_path_factory: pytest.TempPathFactory) -> Iterator[Server]:
    directory = tmp_path_factory.mktemp("baseline")
    port = free_port()
    with SmtpSink() as smtp:
        config = write_config(directory, port, smtp.port)
        settings = json.loads(config.read_text())
        # A deployment of the baseline never has one, and nothing here needs it.
        del settings["registration_shared_secret"]
        assert [key for key in settings if key.startswith("rc_")] == ["rc_login"]
        config.write_text(json.dumps(settings))
        with run_synapse(directory, port, [BASELINE, config]) as server:
            yield server


def q(value: str) -> str:
    return urllib.parse.quote(value, safe="")


def community(server: Server, token: str, channels: int = COMMUNITY_CHANNELS) -> list[str]:
    status, _, body = server.request(
        "POST", "/_usir/client/v1/probe/community", {"channels": channels}, token=token
    )
    assert status == 200, body
    rooms = body["rooms"]
    assert len(rooms) == channels + 1
    return [str(room) for room in rooms]


class Sender:
    def __init__(self, server: Server, token: str) -> None:
        self.server = server
        self.token = token
        self.txn = 0

    def put(self, room: str, what: str, content: dict[str, Any], txn: str | None = None) -> Any:
        if txn is None:
            self.txn += 1
            txn = f"t{self.txn}"
        path = f"/_matrix/client/v3/rooms/{q(room)}/{what}/{txn}"
        return self.server.request("PUT", path, content, token=self.token)

    def text(self, room: str, txn: str | None = None) -> Any:
        return self.put(room, "send/m.room.message", {"msgtype": "m.text", "body": "hi"}, txn)


def test_the_test_runs_on_the_baseline(baseline: Server) -> None:
    token = dev_login(baseline, "baseline-probe")  # /_usir waits until the module started
    assert "usir_synapse started" in baseline.log.read_text()
    # enable_3pid_changes: false, which only the baseline sets.
    status, _, body = baseline.request(
        "POST", "/_matrix/client/v3/account/3pid/add", {}, token=token
    )
    assert (status, body["errcode"]) == (400, "M_FORBIDDEN")
    assert "3PID changes are disabled" in body["error"]


def test_ten_approvals_into_thirty_channels_are_not_rate_limited(baseline: Server) -> None:
    reviewer = dev_login(baseline, "reviewer")
    applicants = {
        f"@applicant{i}:hs1.usir.test": dev_login(baseline, f"applicant{i}")
        for i in range(APPROVALS)
    }
    rooms = community(baseline, reviewer)
    started = time.monotonic()
    invites = [
        baseline.request(
            "POST",
            f"/_matrix/client/v3/rooms/{q(room)}/invite",
            {"user_id": user_id},
            token=reviewer,
        )
        for user_id in applicants
        for room in rooms
    ]
    invited = time.monotonic()
    joins = [
        baseline.request("POST", f"/_matrix/client/v3/join/{q(room)}", {}, token=token)
        for token in applicants.values()
        for room in rooms
    ]
    joined = time.monotonic()
    assert len(invites) == len(joins) == APPROVALS * (COMMUNITY_CHANNELS + 1) == 310
    refused = [(status, body) for status, _, body in invites + joins if status != 200]
    assert refused == []
    for token in applicants.values():
        status, _, body = baseline.request("GET", "/_matrix/client/v3/joined_rooms", token=token)
        assert status == 200 and set(body["joined_rooms"]) == set(rooms)
    print(
        f"\nbaseline: {len(invites)} invites in {invited - started:.1f} s,"
        f" {len(joins)} joins in {joined - invited:.1f} s, no 429"
    )


def test_messages_are_limited_by_the_module(baseline: Server) -> None:
    token = dev_login(baseline, "chatty")
    room = community(baseline, token, channels=1)[1]
    sender = Sender(baseline, token)
    answers = [sender.text(room) for _ in range(11)]
    assert [status for status, _, _ in answers] == [200] * 10 + [429]
    _, headers, body = answers[10]
    assert body["errcode"] == "M_LIMIT_EXCEEDED"
    assert body["error"] == MESSAGE  # the module's count, not Synapse's rc_message
    assert 0 < body["retry_after_ms"] <= 5000
    assert int(headers["Retry-After"]) >= 1
    # State events are not counted (here the account's own member event); reactions
    # and redactions are.
    me = q("@chatty:hs1.usir.test")
    member = {"membership": "join", "displayname": "chatty"}
    status, _, body = sender.put(room, "state/m.room.member", member, txn=me)
    assert status == 200, body
    first = answers[0][2]["event_id"]
    reaction = {"m.relates_to": {"rel_type": "m.annotation", "event_id": first, "key": "+1"}}
    status, _, body = sender.put(room, "send/m.reaction", reaction)
    assert (status, body["errcode"]) == (429, "M_LIMIT_EXCEEDED")
    status, _, body = sender.put(room, f"redact/{q(first)}", {})
    assert (status, body["errcode"]) == (429, "M_LIMIT_EXCEEDED")


def test_a_refused_message_can_be_sent_again_with_the_same_transaction(
    baseline: Server,
) -> None:
    token = dev_login(baseline, "patient")
    room = community(baseline, token, channels=1)[1]
    sender = Sender(baseline, token)
    for _ in range(10):
        assert sender.text(room)[0] == 200
    status, _, body = sender.text(room, txn="again")
    assert status == 429, body
    cookie = admin_cookie(baseline, "baseline-test")
    try:
        # 6000 a minute: the bucket refills within milliseconds, at once for everyone.
        status, _, body = baseline.request(
            "PATCH",
            "/_usir/admin/v1/config",
            {"v": 1, "values": {"common.messages_per_minute": 6000}},
            headers=cookie,
        )
        assert status == 200, body
        time.sleep(0.2)
        status, _, body = sender.text(room, txn="again")
        assert status == 200, body
        event_id = body["event_id"]
        status, _, body = sender.text(room, txn="again")  # Synapse's transaction cache
        assert (status, body["event_id"]) == (200, event_id)
    finally:
        status, _, body = baseline.request(
            "PATCH",
            "/_usir/admin/v1/config",
            {"v": 1, "values": {"common.messages_per_minute": 12}},
            headers=cookie,
        )
        assert status == 200, body


def test_the_service_account_is_not_counted(baseline: Server) -> None:
    token = dev_login(baseline, "watcher")
    room = community(baseline, token, channels=1)[1]
    status, _, body = baseline.request(
        "POST", "/_usir/client/v1/probe/service_messages", {"room_id": room}, token=token
    )
    assert (status, body) == (200, {"sent": SERVICE_MESSAGES})
