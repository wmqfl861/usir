#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""The server's DM rules (``usir_synapse.dm``) across the two development servers.

The acceptance criteria of the DM rules (WP1, phase 2), with accounts on hs1 and hs2:

1. ordinary accounts create DM-template rooms only: a public room and a space are
   refused (``USIR_DM_TEMPLATE_REQUIRED``), a DM from hs1 to hs2 goes through and the
   other side accepts it;
2. no third account: inviting one is refused on both servers
   (``USIR_DM_THIRD_ACCOUNT``), also when the other server lets the invite out
   (hs2's switch off, playing a malicious operator); with both switches off a third
   account is invited, and with hs1's back on it cannot join;
3. rooms of neither kind: an invite from hs2 to a plain room is refused by hs1
   (``USIR_ROOM_NOT_ALLOWED``); a user of hs1 who joins such a room anyway, which hs1
   cannot check beforehand, has left it again ``usir_synapse.dm.rules.RECHECK_MS``
   (35 s) later; a community of hs2 is joined and kept;
4. limits: the fourth nudge to the same account within an hour is refused
   (``USIR_DM_NUDGE_LIMIT_EXCEEDED`` with ``retry_in_ms``), and with the loose rate
   limits the 31st DM request of a day too (``USIR_DM_REQUEST_LIMIT_EXCEEDED``); the
   baseline's limit on creating rooms comes first there, so that part is skipped;
5. a list of the other one's devices that misses a new phone does not get into a DM: both
   servers ask for the devices anew at the invite and at the join. Such lists are left
   where the two servers deleted the rooms of a community at different times; here one is
   made by taking a device out of what the server remembers.

The development package's switch (``/_usir/client/v1/auth/dev/dm_rules``) turns both
rules on for the run and puts back what it found afterwards, also when a step fails.
Fresh accounts each run; about a minute, most of it waiting for the second look.

Usage (the standard library is enough)::

    tools/dev/env.sh up
    python3 tests/e2e/wp1/dm_rules.py
"""

from __future__ import annotations

import json
import secrets
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from collections.abc import Callable
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

HS1, HS2 = "hs1.usir.test", "hs2.usir.test"
SERVERS = {HS1: "http://127.0.0.1:8008", HS2: "http://127.0.0.1:8009"}
COMPOSE = Path(__file__).resolve().parents[3] / "server/deploy/dev/compose.yaml"
DM_RULES = "/_usir/client/v1/auth/dev/dm_rules"
MEGOLM = "m.megolm.v1.aes-sha2"
#: usir_synapse.dm.rules.RECHECK_MS, and some time for the leave to travel.
RECHECK_S = 35 + 15
#: WP10's defaults: governance.nudges_per_hour and governance.dm_requests_per_day.
NUDGES_PER_HOUR = 3
DM_REQUESTS_PER_DAY = 30
HOUR_MS, DAY_MS = 3_600_000, 86_400_000
_OPENER = urllib.request.build_opener(urllib.request.ProxyHandler({}))


class E2EError(Exception):
    pass


def check(condition: bool, message: str) -> None:
    if not condition:
        raise E2EError(message)


def ok(message: str) -> None:
    print(f"ok   {message}", flush=True)


def q(value: str) -> str:
    return urllib.parse.quote(value, safe="")


def http(base: str, method: str, path: str, body: Any = None, token: str | None = None) -> Any:
    data = None if body is None else json.dumps(body).encode()
    request = urllib.request.Request(base + path, data=data, method=method)  # noqa: S310
    if data is not None:
        request.add_header("Content-Type", "application/json")
    if token:
        request.add_header("Authorization", f"Bearer {token}")
    try:
        with _OPENER.open(request, timeout=60) as response:
            status, raw = response.status, response.read()
    except urllib.error.HTTPError as e:
        status, raw = e.code, e.read()
    return status, (json.loads(raw) if raw else {})


def wait_for[T](what: str, probe: Callable[[], T | None], timeout_s: float = 30) -> T:
    deadline = time.monotonic() + timeout_s
    while True:
        value = probe()
        if value is not None:
            return value
        if time.monotonic() > deadline:
            raise E2EError(f"timed out waiting for {what}")
        time.sleep(0.5)


@dataclass
class Account:
    name: str
    user_id: str
    device_id: str
    token: str
    base: str
    txn: int = 0
    since: str | None = None
    invites: set[str] = field(default_factory=set)

    def call(self, method: str, path: str, body: Any = None) -> tuple[int, Any]:
        return http(self.base, method, path, body, self.token)  # type: ignore[no-any-return]

    def must(self, method: str, path: str, body: Any = None) -> Any:
        status, answer = self.call(method, path, body)
        check(status == 200, f"{self.name}: {method} {path}: {status} {answer}")
        return answer

    def create(self, body: dict[str, Any]) -> tuple[int, Any]:
        return self.call("POST", "/_matrix/client/v3/createRoom", body)

    def dm(self, other: Account) -> str:
        status, answer = self.create(dm_body(other.user_id))
        check(status == 200, f"{self.name}: a DM with {other.name}: {status} {answer}")
        return str(answer["room_id"])

    def invite(self, room_id: str, other: Account) -> tuple[int, Any]:
        path = f"/_matrix/client/v3/rooms/{q(room_id)}/invite"
        return self.call("POST", path, {"user_id": other.user_id})

    def join(self, room_id: str, via: str | None = None) -> tuple[int, Any]:
        path = f"/_matrix/client/v3/join/{q(room_id)}"
        if via is not None:
            path += f"?server_name={q(via)}"
        return self.call("POST", path, {})

    def send(self, room_id: str, event_type: str, content: dict[str, Any]) -> tuple[int, Any]:
        self.txn += 1
        path = f"/_matrix/client/v3/rooms/{q(room_id)}/send/{event_type}/dm{self.txn}"
        return self.call("PUT", path, content)

    def upload_keys(self) -> None:
        """The keys of this device. Synapse keeps them as they are."""
        kinds = ("curve25519", "ed25519")
        keys = {f"{kind}:{self.device_id}": secrets.token_urlsafe(32) for kind in kinds}
        device = {"user_id": self.user_id, "device_id": self.device_id, "keys": keys}
        device |= {"algorithms": [MEGOLM], "signatures": {}}
        self.must("POST", "/_matrix/client/v3/keys/upload", {"device_keys": device})

    def devices_of(self, other: Account) -> set[str]:
        body = {"device_keys": {other.user_id: []}}
        answer = self.must("POST", "/_matrix/client/v3/keys/query", body)
        return set(answer["device_keys"].get(other.user_id, {}))

    def joined(self) -> set[str]:
        return set(self.must("GET", "/_matrix/client/v3/joined_rooms")["joined_rooms"])

    def invited(self) -> set[str]:
        """Rooms the account is invited to, by incremental syncs: Synapse gives the
        same answer to an initial sync, or one with timeout=0, for two minutes."""
        path = "/_matrix/client/v3/sync"
        if self.since is not None:
            path += f"?since={q(self.since)}&timeout=1000"
        sync = self.must("GET", path)
        self.since = str(sync["next_batch"])
        rooms = sync.get("rooms", {})
        self.invites |= set(rooms.get("invite", {}))
        self.invites -= set(rooms.get("join", {})) | set(rooms.get("leave", {}))
        return set(self.invites)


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


def login(server_name: str, localpart: str) -> Account:
    base = SERVERS[server_name]
    status, answer = http(base, "POST", "/_usir/client/v1/auth/dev/login", {"localpart": localpart})
    check(status == 200, f"dev login on {server_name}: {status} {answer}")
    body = {"type": "m.login.token", "token": answer["login_token"]}
    status, answer = http(base, "POST", "/_matrix/client/v3/login", body)
    check(status == 200, f"token login on {server_name}: {status} {answer}")
    return Account(localpart, answer["user_id"], answer["device_id"], answer["access_token"], base)


def refused(answer: tuple[int, Any], errcode: str, what: str) -> dict[str, Any]:
    status, body = answer
    check(
        status == 403 and isinstance(body, dict) and body.get("errcode") == errcode,
        f"{what}: expected 403 {errcode}, got {status} {body}",
    )
    return dict(body)


def inside(service: str, *command: str, given: str = "") -> bytes:
    """Runs a command in a container of the development environment."""
    compose = ["docker", "compose", "-f", str(COMPOSE)]
    result = subprocess.run(  # noqa: S603
        [*compose, "exec", "-T", service, *command],
        input=given.encode(),
        capture_output=True,
        check=False,
        timeout=60,
    )
    check(result.returncode == 0, f"{service}: {command[0]}: {result.stderr.decode()[-500:]}")
    return result.stdout


def limits_mode() -> str:
    """The rate-limit file hs1 was started with: baseline or loose."""
    for arg in inside("hs1", "cat", "/proc/1/cmdline").split(b"\0"):
        if arg.startswith(b"/config/limits-") and arg.endswith(b".yaml"):
            return arg.decode()[len("/config/limits-") : -len(".yaml")]
    raise E2EError("hs1 was started without a limits file")


class Switches:
    """The development package's switch on both servers; ``restore`` puts back what
    the run found."""

    def __init__(self, hs1: Account, hs2: Account) -> None:
        self.by_server = {HS1: hs1, HS2: hs2}
        self.found = {
            name: account.must("GET", DM_RULES) for name, account in self.by_server.items()
        }

    def set(self, server_name: str, **values: bool) -> None:
        answer = self.by_server[server_name].must("PUT", DM_RULES, {"v": 1, **values})
        for name, value in values.items():
            check(answer[name] is value, f"{server_name}: the switch says {answer}")

    def restore(self) -> None:
        for name, account in self.by_server.items():
            found = self.found[name]
            account.call(
                "PUT",
                DM_RULES,
                {"v": 1, "rooms": found["rooms"], "two_person": found["two_person"]},
            )


def templates(alice: Account, bob: Account) -> str:
    refused(
        alice.create({"preset": "public_chat", "name": "group"}),
        "USIR_DM_TEMPLATE_REQUIRED",
        "a public room",
    )
    space = {"preset": "private_chat", "creation_content": {"type": "m.space"}}
    refused(alice.create(space), "USIR_DM_TEMPLATE_REQUIRED", "a space")
    no_marker = dm_body(bob.user_id)
    no_marker["initial_state"] = no_marker["initial_state"][:1]
    refused(alice.create(no_marker), "USIR_DM_TEMPLATE_REQUIRED", "a DM without org.usir.dm")
    ok("hs1 refuses a public room, a space and a DM without the marker (USIR_DM_TEMPLATE_REQUIRED)")
    room_id = alice.dm(bob)
    wait_for("the invite on hs2", lambda: True if room_id in bob.invited() else None)
    status, answer = bob.join(room_id)
    check(status == 200, f"hs2 accepts the DM: {status} {answer}")
    time.sleep(3)  # hs2 checked the room right after the join
    check(room_id in bob.joined(), "hs2's user left the DM after joining it")
    ok("a DM from hs1 to hs2: created, invited across, accepted and kept")
    return room_id


def third_accounts(
    room_id: str, alice: Account, bob: Account, carol: Account, erin: Account, switches: Switches
) -> None:
    refused(alice.invite(room_id, carol), "USIR_DM_THIRD_ACCOUNT", "hs1 inviting a third account")
    refused(bob.invite(room_id, erin), "USIR_DM_THIRD_ACCOUNT", "hs2 inviting a third account")
    ok("neither server lets its user invite a third account into the DM")
    # hs2 plays the malicious operator: its invite of hs1's carol goes out, hs1 refuses it.
    switches.set(HS2, two_person=False)
    status, answer = bob.invite(room_id, carol)
    check(status != 200, f"hs1 took a third account's invite: {status} {answer}")
    check(room_id not in carol.invited(), "carol was invited as a third account")
    ok(f"with hs2's rule off, hs1 refuses the invite of its user as a third account ({status})")
    switches.set(HS1, two_person=False)
    status, answer = bob.invite(room_id, carol)
    check(status == 200, f"with both rules off a third account is invited: {status} {answer}")
    wait_for("carol's invite", lambda: True if room_id in carol.invited() else None)
    switches.set(HS1, two_person=True)
    refused(carol.join(room_id), "USIR_DM_THIRD_ACCOUNT", "a third account joining")
    switches.set(HS2, two_person=True)
    ok("with both rules off a third account is invited; with hs1's rule on it cannot join")


def room_kinds(dave: Account, erin: Account, switches: Switches) -> None:
    switches.set(HS2, rooms=False)
    status, answer = erin.create({"preset": "public_chat", "name": "plain room"})
    switches.set(HS2, rooms=True)
    check(status == 200, f"hs2 with its room rule off makes a plain room: {status} {answer}")
    plain = str(answer["room_id"])
    status, answer = erin.invite(plain, dave)
    check(status != 200, f"hs1 took an invite to a plain room: {status} {answer}")
    check(plain not in dave.invited(), "dave was invited to a plain room")
    ok(f"hs1 refuses an invite from hs2 to a room that is no DM and no community's ({status})")

    status, answer = erin.call(
        "POST", "/_usir/client/v1/communities", {"v": 1, "name": "跨服读书会", "join_mode": "open"}
    )
    check(status == 200, f"a community on hs2: {status} {answer}")
    space_id = str(answer["space_id"])
    wait_for("the space on hs2", lambda: True if space_id in erin.joined() else None)
    # hs1 cannot check rooms it does not know before the join: both joins go through.
    for room_id, what in ((plain, "the plain room"), (space_id, "the community")):
        status, answer = dave.join(room_id, via=HS2)
        check(status == 200, f"hs1's user joins {what} of hs2: {status} {answer}")
    joined_at = time.monotonic()
    time.sleep(5)
    check(plain in dave.joined(), "hs1's user left the plain room before the second look")
    wait_for(
        "hs1's user to leave the plain room",
        lambda: True if plain not in dave.joined() else None,
        RECHECK_S,
    )
    stayed = time.monotonic() - joined_at
    ok(f"hs1's user joined a plain room of hs2 and left it {stayed:.0f} s later")
    time.sleep(max(0.0, RECHECK_S - (time.monotonic() - joined_at)))
    check(space_id in dave.joined(), "hs1's user left the community of hs2")
    ok("hs1's user joined a community of hs2 and stays in it after the second look")


def limits(room_id: str, alice: Account, requester: Account, carol: Account, mode: str) -> None:
    for i in range(NUDGES_PER_HOUR):
        status, answer = alice.send(room_id, "org.usir.dm.nudge", {"v": 1})
        check(status == 200, f"nudge {i + 1}: {status} {answer}")
    body = refused(
        alice.send(room_id, "org.usir.dm.nudge", {"v": 1}),
        "USIR_DM_NUDGE_LIMIT_EXCEEDED",
        "a fourth nudge",
    )
    check(0 < body.get("retry_in_ms", 0) <= HOUR_MS, f"the retry time of the nudge: {body}")
    ok(f"the fourth nudge within an hour is refused, retry in {body['retry_in_ms'] // 1000} s")
    if mode != "loose":
        print(
            "skip the DM requests of a day: the baseline's room creation limit comes first",
            flush=True,
        )
        return
    for _ in range(DM_REQUESTS_PER_DAY):
        requester.dm(carol)
    body = refused(
        requester.create(dm_body(carol.user_id)),
        "USIR_DM_REQUEST_LIMIT_EXCEEDED",
        "the 31st DM request",
    )
    check(0 < body.get("retry_in_ms", 0) <= DAY_MS, f"the retry time of the request: {body}")
    retry_s = body["retry_in_ms"] // 1000
    ok(f"DM request {DM_REQUESTS_PER_DAY + 1} of the day is refused, retry in {retry_s} s")


def miss(asking: Account, other: Account, new_phone: Account) -> None:
    """Has the server of ``asking`` miss the new phone: its list is without it, and it takes
    the list for current. The list must be fresh from the other server, not yet read again:
    then it is only in the database."""
    psql = ("psql", "-qX", "-U", "synapse", "-d", "synapse", "-v", "ON_ERROR_STOP=1")
    inside(
        {SERVERS[HS1]: "hs1-db", SERVERS[HS2]: "hs2-db"}[asking.base],
        *(*psql, "-v", f"user={other.user_id}", "-v", f"device={new_phone.device_id}"),
        given="DELETE FROM device_lists_remote_cache"
        " WHERE user_id = :'user' AND device_id = :'device';",
    )
    seen = asking.devices_of(other)
    check(seen == {other.device_id}, f"{asking.name}'s server does not miss the new phone")


def new_phones(suffix: str) -> None:
    frank, franks_new = (login(HS1, f"dm-frank-{suffix}") for _ in range(2))
    grace, graces_new = (login(HS2, f"dm-grace-{suffix}") for _ in range(2))
    for device in (frank, franks_new, grace, graces_new):
        device.upload_keys()

    def met(moment: str) -> None:
        for asking, other, new in ((frank, grace, graces_new), (grace, frank, franks_new)):
            missing = {other.device_id, new.device_id} - asking.devices_of(other)
            check(not missing, f"{moment}: {asking.name}'s server still misses the new phone")

    # The room they share already, as the channel that one server has not deleted yet.
    shared = frank.dm(grace)
    check(grace.join(shared, via=HS1)[0] == 200, "hs2 joins the first DM")
    members = f"/_matrix/client/v3/rooms/{q(shared)}/joined_members"
    wait_for("hs1 to see the join", lambda: len(frank.must("GET", members)["joined"]) == 2 or None)

    met("in the first DM")
    miss(frank, grace, graces_new)
    miss(grace, frank, franks_new)
    room_id = frank.dm(grace)
    wait_for("the invite", lambda: room_id in grace.invited() or None)
    met("after the invite")
    miss(frank, grace, graces_new)
    miss(grace, frank, franks_new)
    check(grace.join(room_id, via=HS1)[0] == 200, "hs2 joins the second DM")
    members = f"/_matrix/client/v3/rooms/{q(room_id)}/joined_members"
    wait_for("hs1 to see the join", lambda: len(frank.must("GET", members)["joined"]) == 2 or None)
    met("after the join")
    ok("both servers ask for the devices anew at the invite and at the join of a DM")


def main() -> int:
    suffix = secrets.token_hex(3)
    alice, carol, dave, requester = (
        login(HS1, f"dm-{name}-{suffix}") for name in ("alice", "carol", "dave", "requester")
    )
    bob, erin = (login(HS2, f"dm-{name}-{suffix}") for name in ("bob", "erin"))
    mode = limits_mode()
    switches = Switches(alice, bob)
    print(
        f"     the switches found: hs1 {switches.found[HS1]}, hs2 {switches.found[HS2]}", flush=True
    )
    try:
        for server_name in (HS1, HS2):
            switches.set(server_name, rooms=True, two_person=True)
        room_id = templates(alice, bob)
        third_accounts(room_id, alice, bob, carol, erin, switches)
        room_kinds(dave, erin, switches)
        new_phones(suffix)
        limits(room_id, alice, requester, carol, mode)
    except E2EError as e:
        print(f"FAIL {e}", flush=True)
        return 1
    finally:
        switches.restore()
    print("all DM rules held", flush=True)
    return 0


if __name__ == "__main__":
    sys.exit(main())
