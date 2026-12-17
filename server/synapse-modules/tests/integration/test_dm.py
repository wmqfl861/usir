# SPDX-License-Identifier: AGPL-3.0-only
"""The DM rules (``usir_synapse.dm``) inside a real Synapse 1.167.0, on SQLite.

One server with every sub-package and the development package's switch on for both
rules, as on a release server: the template at /createRoom, two accounts in a DM,
the room kinds a user may join (a community made by WP2's reconciler included), the
template's state, and the limits of DM requests and nudges with their retry time.
What needs two servers (invites from another server, rooms unknown before the join)
is in tests/e2e/wp1/dm_rules.py.
"""

from __future__ import annotations

import json
import time
import urllib.parse
from collections.abc import Callable, Iterator
from typing import Any

import pytest
from test_synapse import Server, dev_login, free_port, run_synapse, write_config

from tests.auth.smtp_sink import SmtpSink

pytestmark = pytest.mark.integration

HERE = "hs1.usir.test"
MEGOLM = "m.megolm.v1.aes-sha2"
DM_RULES = "/_usir/client/v1/auth/dev/dm_rules"
REQUESTS_PER_DAY = 6
DAY_MS = 86_400_000
HOUR_MS = 3_600_000


@pytest.fixture(scope="module")
def server(tmp_path_factory: pytest.TempPathFactory) -> Iterator[Server]:
    directory = tmp_path_factory.mktemp("dm")
    port = free_port()
    with SmtpSink() as smtp:
        config = write_config(directory, port, smtp.port)
        settings = json.loads(config.read_text())
        # Without the probe module: it refuses events by type for the vector tests,
        # org.usir.community among them.
        settings["modules"] = [
            module
            for module in settings["modules"]
            if module["module"] != "probe_module.ProbeModule"
        ]
        for module in settings["modules"]:
            if module["module"] == "usir_synapse_dev.DevLoginModule":
                module["config"] = {"dm_rules": {"rooms": True, "two_person": True}}
            if module["module"] == "usir_synapse.UsirModule":
                module["config"]["tunables"].update(
                    {
                        "governance.dm_requests_per_day": REQUESTS_PER_DAY,
                        "governance.nudges_per_hour": 1,
                    }
                )
        config.write_text(json.dumps(settings))
        with run_synapse(directory, port, [config]) as srv:
            yield srv


def q(value: str) -> str:
    return urllib.parse.quote(value, safe="")


class User:
    def __init__(self, server: Server, localpart: str) -> None:
        self.server = server
        self.user_id = f"@{localpart}:{HERE}"
        self.token = dev_login(server, localpart)
        self._txn = 0

    def call(self, method: str, path: str, body: Any = None) -> tuple[int, Any]:
        status, _, answer = self.server.request(method, path, body, token=self.token)
        return status, answer

    def create(self, body: dict[str, Any]) -> tuple[int, Any]:
        return self.call("POST", "/_matrix/client/v3/createRoom", body)

    def dm(self, other: User) -> str:
        status, body = self.create(dm_body(other.user_id))
        assert status == 200, body
        return str(body["room_id"])

    def invite(self, room_id: str, user: User) -> tuple[int, Any]:
        path = f"/_matrix/client/v3/rooms/{q(room_id)}/invite"
        return self.call("POST", path, {"user_id": user.user_id})

    def join(self, room_id: str) -> tuple[int, Any]:
        return self.call("POST", f"/_matrix/client/v3/join/{q(room_id)}", {})

    def leave(self, room_id: str) -> tuple[int, Any]:
        return self.call("POST", f"/_matrix/client/v3/rooms/{q(room_id)}/leave", {})

    def put_state(self, room_id: str, event_type: str, content: dict[str, Any]) -> tuple[int, Any]:
        path = f"/_matrix/client/v3/rooms/{q(room_id)}/state/{event_type}/"
        return self.call("PUT", path, content)

    def send(self, room_id: str, event_type: str, content: dict[str, Any]) -> tuple[int, Any]:
        self._txn += 1
        path = f"/_matrix/client/v3/rooms/{q(room_id)}/send/{event_type}/t{self._txn}"
        return self.call("PUT", path, content)

    def joined_rooms(self) -> set[str]:
        status, body = self.call("GET", "/_matrix/client/v3/joined_rooms")
        assert status == 200, body
        return set(body["joined_rooms"])

    def rules(self, **values: bool) -> dict[str, Any]:
        status, body = self.call("PUT", DM_RULES, {"v": 1, **values})
        assert status == 200, body
        return dict(body)


def dm_body(invitee: str) -> dict[str, Any]:
    """What the core library sends for a DM: one invite, encrypted, the marker."""
    return {
        "invite": [invitee],
        "is_direct": True,
        "initial_state": [
            {"type": "m.room.encryption", "state_key": "", "content": {"algorithm": MEGOLM}},
            {"type": "org.usir.dm", "state_key": "", "content": {"v": 1}},
        ],
    }


def without_error(body: dict[str, Any]) -> dict[str, Any]:
    return {k: v for k, v in body.items() if k != "error"}


def wait_for[T](what: str, probe: Callable[[], T | None], timeout_s: float = 30) -> T:
    deadline = time.monotonic() + timeout_s
    while True:
        value = probe()
        if value is not None:
            return value
        if time.monotonic() > deadline:
            raise AssertionError(f"timed out waiting for {what}")
        time.sleep(0.2)


def test_the_switch_of_the_development_package(server: Server) -> None:
    alice = User(server, "dm-switch")
    status, body = alice.call("GET", DM_RULES)
    assert (status, body) == (200, {"v": 1, "rooms": True, "two_person": True})
    status, _, body = server.request("GET", DM_RULES)
    assert (status, body["errcode"]) == (401, "M_MISSING_TOKEN")
    status, body = alice.call("PUT", DM_RULES, {"v": 1, "rooms": "no"})
    assert (status, body["errcode"]) == (400, "USIR_DEV_BAD_REQUEST")


def test_ordinary_accounts_create_dms_only(server: Server) -> None:
    alice, bob = User(server, "dm-creator"), User(server, "dm-peer")
    for body in (
        {"preset": "public_chat"},
        {"preset": "private_chat", "name": "group"},
        {"creation_content": {"type": "m.space"}, "invite": [bob.user_id]},
        {**dm_body(bob.user_id), "visibility": "public"},
        {**dm_body(bob.user_id), "initial_state": dm_body(bob.user_id)["initial_state"][:1]},
    ):
        status, answer = alice.create(body)
        assert (status, without_error(answer)) == (403, {"errcode": "USIR_DM_TEMPLATE_REQUIRED"})
    room_id = alice.dm(bob)
    assert bob.join(room_id)[0] == 200
    # Upgrading the room asks the same callback, without an invite.
    path = f"/_matrix/client/v3/rooms/{q(room_id)}/upgrade"
    status, answer = alice.call("POST", path, {"new_version": "12"})
    assert (status, answer["errcode"]) == (403, "USIR_DM_TEMPLATE_REQUIRED")


def test_a_dm_has_two_accounts(server: Server) -> None:
    alice, bob = User(server, "two-alice"), User(server, "two-bob")
    carol, dave = User(server, "two-carol"), User(server, "two-dave")
    room_id = alice.dm(bob)
    status, answer = alice.invite(room_id, carol)
    assert (status, without_error(answer)) == (403, {"errcode": "USIR_DM_THIRD_ACCOUNT"})
    assert bob.join(room_id)[0] == 200
    assert bob.invite(room_id, carol)[1]["errcode"] == "USIR_DM_THIRD_ACCOUNT"
    # Who left still counts: the room is no place for someone new, Bob may come back.
    assert bob.leave(room_id)[0] == 200
    assert alice.invite(room_id, carol)[1]["errcode"] == "USIR_DM_THIRD_ACCOUNT"
    assert alice.invite(room_id, bob)[0] == 200  # asking again
    assert bob.join(room_id)[0] == 200
    # A malicious operator: with the rule off, a third account is invited; with the
    # rule back on, it cannot join, and the room takes nobody in any more.
    assert alice.rules(two_person=False)["two_person"] is False
    try:
        assert alice.invite(room_id, dave)[0] == 200
    finally:
        alice.rules(two_person=True)
    status, answer = dave.join(room_id)
    assert (status, without_error(answer)) == (403, {"errcode": "USIR_DM_THIRD_ACCOUNT"})
    assert bob.leave(room_id)[0] == 200
    assert alice.invite(room_id, bob)[1]["errcode"] == "USIR_DM_THIRD_ACCOUNT"


def test_users_join_dms_and_communities_only(server: Server) -> None:
    alice, bob = User(server, "join-alice"), User(server, "join-bob")
    alice.rules(rooms=False)
    try:
        status, body = alice.create({"preset": "public_chat", "name": "anything"})
        assert status == 200, body
    finally:
        alice.rules(rooms=True)
    status, answer = bob.join(body["room_id"])
    assert (status, without_error(answer)) == (403, {"errcode": "USIR_ROOM_NOT_ALLOWED"})

    # A community: WP2's reconciler joins its owner and a new member into every channel.
    owner, reader = User(server, "join-owner"), User(server, "join-reader")
    status, answer = owner.call(
        "POST", "/_usir/client/v1/communities", {"v": 1, "name": "读书会", "join_mode": "open"}
    )
    assert status == 200, answer
    space_id = str(answer["space_id"])

    def channels() -> set[str] | None:
        status, state = owner.call("GET", f"/_matrix/client/v3/rooms/{q(space_id)}/state")
        if status != 200:
            return None
        found = {e["state_key"] for e in state if e["type"] == "m.space.child" and e["content"]}
        return found if len(found) >= 3 and found <= owner.joined_rooms() else None

    rooms = wait_for("the owner in the three channels", channels)
    status, answer = reader.join(space_id)
    assert status == 200, answer
    wait_for(
        "the reader in every channel", lambda: True if rooms <= reader.joined_rooms() else None
    )


def test_the_template_stays_as_it_is(server: Server) -> None:
    alice, bob = User(server, "state-alice"), User(server, "state-bob")
    room_id = alice.dm(bob)
    assert bob.join(room_id)[0] == 200
    for event_type, content in (
        ("m.room.join_rules", {"join_rule": "public"}),
        ("m.room.encryption", {"algorithm": "none"}),
        ("org.usir.channel", {"v": 1}),
    ):
        status, answer = alice.put_state(room_id, event_type, content)
        assert (status, without_error(answer)) == (403, {"errcode": "USIR_DM_TEMPLATE_REQUIRED"})
    status, answer = bob.put_state(room_id, "org.usir.dm", {"v": 1})
    assert answer.get("errcode") == "USIR_DM_TEMPLATE_REQUIRED"  # the creator's only
    assert alice.put_state(room_id, "m.room.name", {"name": "us"})[0] == 200


def test_nudges_and_dm_requests_are_limited(server: Server) -> None:
    alice, bob, carol = (User(server, f"limit-{name}") for name in ("alice", "bob", "carol"))
    room_id = alice.dm(bob)
    assert bob.join(room_id)[0] == 200
    status, answer = alice.send(room_id, "org.usir.dm.nudge", {"v": 1})
    assert status == 200, answer
    status, answer = alice.send(room_id, "org.usir.dm.nudge", {"v": 1})
    assert (status, answer["errcode"]) == (403, "USIR_DM_NUDGE_LIMIT_EXCEEDED")
    assert 0 < answer["retry_in_ms"] <= HOUR_MS
    assert bob.send(room_id, "org.usir.dm.nudge", {"v": 1})[0] == 200  # Bob's own count
    alice.rules(rooms=False)
    try:
        status, group = alice.create({"preset": "private_chat"})
        assert status == 200, group
    finally:
        alice.rules(rooms=True)
    status, answer = alice.send(group["room_id"], "org.usir.dm.nudge", {"v": 1})
    assert (status, answer["errcode"]) == (403, "M_FORBIDDEN")  # into DMs only

    # The first DM was one request; inviting Bob again after he left is another.
    assert bob.leave(room_id)[0] == 200
    assert alice.invite(room_id, bob)[0] == 200
    for _ in range(REQUESTS_PER_DAY - 2):
        alice.dm(carol)
    status, answer = alice.create(dm_body(carol.user_id))
    assert (status, answer["errcode"]) == (403, "USIR_DM_REQUEST_LIMIT_EXCEEDED")
    assert 0 < answer["retry_in_ms"] <= DAY_MS
    assert bob.leave(room_id)[0] == 200  # declines again
    status, answer = alice.invite(room_id, bob)
    assert (status, answer["errcode"]) == (403, "USIR_DM_REQUEST_LIMIT_EXCEEDED")
    assert carol.dm(alice)  # another account has its own count
