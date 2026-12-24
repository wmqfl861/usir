# SPDX-License-Identifier: AGPL-3.0-only
"""The configuration baseline inside a real Synapse 1.167, on SQLite.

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
import sqlite3
import time
import urllib.parse
from collections.abc import Iterator, Sequence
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
        probe = next(m for m in settings["modules"] if m["module"] == "probe_module.ProbeModule")
        probe["config"]["forget_visits_every_ms"] = 1000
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


def query(server: Server, sql: str, params: Sequence[str] = ()) -> Any:
    """The first column of the first row, read from the server's SQLite database."""
    database = sqlite3.connect(server.log.parent / "homeserver.db", timeout=10)
    try:
        row = database.execute(sql, params).fetchone()
    finally:
        database.close()
    return None if row is None else row[0]


def directory_rows(server: Server, rooms: list[str]) -> int:
    """Rows of Synapse's user directory about these rooms."""
    marks = ", ".join("?" for _ in rooms)
    return sum(
        int(query(server, f"SELECT COUNT(*) FROM {table} WHERE room_id IN ({marks})", rooms))  # noqa: S608
        for table in ("users_who_share_private_rooms", "users_in_public_rooms")
    )


def test_no_process_updates_the_user_directory(baseline: Server) -> None:
    """``user_directory.enabled: false`` only empties the search results; without
    ``update_user_directory_from_worker`` the main process would still store every pair
    of members of each room that is not public (verification 14)."""
    # A new database fills the directory once, from the rooms that exist when this job
    # gets to them: on a new server none, here the rooms of the tests before. Once it is
    # done, only an updater could write about the rooms made below.
    deadline = time.monotonic() + 60
    populating = (
        "SELECT COUNT(*) FROM background_updates WHERE update_name LIKE 'populate_user_dir%'"
    )
    while query(baseline, populating):
        assert time.monotonic() < deadline, "the first filling of the directory did not finish"
        time.sleep(0.5)
    position = query(baseline, "SELECT stream_id FROM user_directory_stream_pos")
    owner = dev_login(baseline, "directory-owner")
    members = [dev_login(baseline, f"directory{i}") for i in range(3)]
    rooms = community(baseline, owner, channels=2)
    for i, token in enumerate(members):
        for room in rooms:
            status, _, body = baseline.request(
                "POST",
                f"/_matrix/client/v3/rooms/{q(room)}/invite",
                {"user_id": f"@directory{i}:hs1.usir.test"},
                token=owner,
            )
            assert status == 200, body
            status, _, body = baseline.request(
                "POST", f"/_matrix/client/v3/join/{q(room)}", {}, token=token
            )
            assert status == 200, body
    # Every new event wakes the updater, which then needs well under a second here.
    deadline = time.monotonic() + 3
    while time.monotonic() < deadline:
        assert directory_rows(baseline, rooms) == 0
        assert query(baseline, "SELECT stream_id FROM user_directory_stream_pos") == position
        time.sleep(0.5)
    status, _, body = baseline.request(
        "POST",
        "/_matrix/client/v3/user_directory/search",
        {"search_term": "directory"},
        token=owner,
    )
    assert (status, body["results"]) == (200, [])


def test_no_words_are_kept_for_a_search_on_the_server(baseline: Server) -> None:
    """Synapse's index keeps a redacted message until it is purged (issue 654)."""
    token = dev_login(baseline, "searcher")
    room = community(baseline, token, channels=1)[1]
    status, _, body = Sender(baseline, token).text(room)
    assert status == 200, body
    assert query(baseline, "SELECT COUNT(*) FROM event_search") == 0
    status, _, body = baseline.request(
        "POST",
        "/_matrix/client/v3/search",
        {"search_categories": {"room_events": {"search_term": "hi"}}},
        token=token,
    )
    assert status == 400, body


def config_of(server: Server) -> Any:
    """What Synapse made of some settings."""
    token = dev_login(server, "baseline-config")
    status, _, body = server.request("GET", "/_usir/client/v1/probe/config", token=token)
    assert status == 200, body
    return body


def test_synapse_reads_the_settings_for_large_communities(baseline: Server) -> None:
    body = config_of(baseline)
    # A top-level option: Synapse does not read it under caches. It halves it, though:
    # caches.global_factor is 0.5 unless set.
    assert body["event_cache_size"] == 100 * 1024  # 100K
    assert body["events_cached_at_most"] == 50 * 1024
    # No callback here makes Synapse read every room's whole state (common/room_state.py),
    # the probe's included: these tests run what a server runs.
    assert body["state_read_on_demand"] is True
    # Only the queue is longer; one server's requests still run three at a time.
    assert body["rc_federation"] == {"concurrent": 3, "reject_limit": 1000, "sleep_limit": 10}
    assert body["update_user_directory"] is False


def test_nothing_is_kept_of_the_days_on_which_an_account_was_here(baseline: Server) -> None:
    """Synapse writes a row for each device and day and never deletes one
    (common/visits.py). When a token was used last it would keep for four weeks, that of a
    deleted account as well."""
    visit = ("@gone:hs1.usir.test", "PHONE", 1_700_006_400_000, "usir")
    database = sqlite3.connect(baseline.log.parent / "homeserver.db", timeout=10)
    try:
        with database:
            database.execute(
                "INSERT INTO user_daily_visits (user_id, device_id, timestamp, user_agent)"
                " VALUES (?, ?, ?, ?)",
                visit,
            )
    finally:
        database.close()
    deadline = time.monotonic() + 15
    while query(baseline, "SELECT COUNT(*) FROM user_daily_visits"):
        assert time.monotonic() < deadline, "the days are still there"
        time.sleep(0.2)
    assert config_of(baseline)["user_ips_max_age"] == 24 * 3_600_000
