#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Measure the configuration baseline: ten approvals in a row into 30 channels.

The acceptance criterion of the baseline (WP1): a reviewer approves ten new members in
a row into a community with 30 channels without hitting a rate limit. Approving one
member means 31 invites (the space and 30 channels), and the new member joins the 31
rooms; members on another server join over federation, so the limits of both servers
and their federation limits all apply. This runs exactly those Matrix requests against
``USIR_DEV_LIMITS=baseline tools/dev/env.sh up``, with five of the ten new members on
hs1 and five on hs2:

1. four helper accounts on hs1 create a space and 30 rooms (``rc_room_creation`` lets
   one account create ten at once) and invite the reviewer, who joins all 31;
2. the reviewer invites the ten new members to the 31 rooms, member after member: 310
   invites, 155 of them to hs2;
3. each new member joins the 31 rooms: 310 joins, 155 of them from hs2;
4. one account sends eleven messages at once: the module refuses the eleventh with 429
   ``M_LIMIT_EXCEEDED``, a state event right after it passes.

It prints how long each part took and the slowest requests, and fails on any answer
that is not 200 (step 4 expects its one 429). It uses plain Matrix rooms rather than a
community of WP2, so that what it measures is the rate limits and nothing else; when
ordinary accounts may only create DM rooms (``usir_synapse.dm``, phase 2) step 1 moves
to the community API. Each run uses fresh accounts and leaves its rooms behind; a run
takes about a minute.

Usage (the standard library is enough)::

    USIR_DEV_LIMITS=baseline tools/dev/env.sh up
    python3 tests/e2e/wp1/batch_approvals.py
"""

from __future__ import annotations

import argparse
import json
import secrets
import statistics
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

SERVERS = {"hs1.usir.test": "http://127.0.0.1:8008", "hs2.usir.test": "http://127.0.0.1:8009"}
COMPOSE = Path(__file__).resolve().parents[3] / "server/deploy/dev/compose.yaml"
CHANNELS = 30
APPROVALS = 10
#: Rooms one helper account creates: below the burst of 10 of ``rc_room_creation``.
ROOMS_PER_HELPER = 8
#: What the module answers for the eleventh message (usir_synapse.common.messages).
MESSAGE_LIMIT_ERROR = "Too many messages from this account"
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


@dataclass
class Answer:
    status: int
    body: Any
    seconds: float


def http(base: str, method: str, path: str, body: Any = None, token: str | None = None) -> Answer:
    data = None if body is None else json.dumps(body).encode()
    request = urllib.request.Request(base + path, data=data, method=method)  # noqa: S310
    if data is not None:
        request.add_header("Content-Type", "application/json")
    if token:
        request.add_header("Authorization", f"Bearer {token}")
    started = time.monotonic()
    try:
        with _OPENER.open(request, timeout=120) as response:
            status, raw = response.status, response.read()
    except urllib.error.HTTPError as e:
        status, raw = e.code, e.read()
    seconds = time.monotonic() - started
    try:
        answer = json.loads(raw) if raw else {}
    except ValueError:
        answer = raw.decode(errors="replace")
    return Answer(status, answer, seconds)


@dataclass
class Account:
    user_id: str
    token: str
    base: str
    txn: int = 0

    def call(self, method: str, path: str, body: Any = None) -> Answer:
        return http(self.base, method, path, body, self.token)

    def must(self, method: str, path: str, body: Any = None) -> Any:
        answer = self.call(method, path, body)
        check(answer.status == 200, f"{method} {path}: {answer.status} {answer.body}")
        return answer.body

    def next_txn(self) -> str:
        self.txn += 1
        return f"b{self.txn}"


def login(server_name: str, localpart: str) -> Account:
    """Development login, then the standard token login."""
    base = SERVERS[server_name]
    answer = http(base, "POST", "/_usir/client/v1/auth/dev/login", {"localpart": localpart})
    check(answer.status == 200, f"dev login on {server_name}: {answer.status} {answer.body}")
    token = answer.body["login_token"]
    answer = http(
        base, "POST", "/_matrix/client/v3/login", {"type": "m.login.token", "token": token}
    )
    check(answer.status == 200, f"token login on {server_name}: {answer.status} {answer.body}")
    return Account(answer.body["user_id"], answer.body["access_token"], base)


def limits_mode() -> str:
    """The rate-limit file hs1 was started with: baseline or loose."""
    compose = ["docker", "compose", "-f", str(COMPOSE)]
    result = subprocess.run(  # noqa: S603
        [*compose, "exec", "-T", "hs1", "cat", "/proc/1/cmdline"],
        capture_output=True,
        check=False,
        timeout=60,
    )
    check(result.returncode == 0, f"cannot inspect hs1: {result.stderr.decode()[-500:]}")
    for arg in result.stdout.split(b"\0"):
        if arg.startswith(b"/config/limits-") and arg.endswith(b".yaml"):
            return arg.decode()[len("/config/limits-") : -len(".yaml")]
    raise E2EError("hs1 was started without a limits file")


@dataclass
class Part:
    name: str
    answers: list[tuple[str, Answer]] = field(default_factory=list)
    seconds: float = 0.0

    def report(self) -> None:
        refused = [(what, a.status, a.body) for what, a in self.answers if a.status != 200]
        times = sorted(a.seconds for _, a in self.answers)
        p95 = times[max(0, round(len(times) * 0.95) - 1)]
        print(
            f"     {self.name}: {len(self.answers)} requests in {self.seconds:.1f} s,"
            f" median {statistics.median(times) * 1000:.0f} ms, 95th percentile"
            f" {p95 * 1000:.0f} ms, slowest {times[-1] * 1000:.0f} ms",
            flush=True,
        )
        check(not refused, f"{self.name}: {len(refused)} refused, first {refused[:3]}")


def build_rooms(reviewer: Account, suffix: str) -> list[str]:
    helpers = [login("hs1.usir.test", f"batch-helper{i}-{suffix}") for i in range(4)]
    rooms: list[str] = []
    for i in range(CHANNELS + 1):
        helper = helpers[i // ROOMS_PER_HELPER]
        config: dict[str, Any] = {"preset": "private_chat", "name": f"batch {suffix} {i}"}
        if i == 0:
            config["creation_content"] = {"type": "m.space"}
        room_id = helper.must("POST", "/_matrix/client/v3/createRoom", config)["room_id"]
        helper.must(
            "POST", f"/_matrix/client/v3/rooms/{q(room_id)}/invite", {"user_id": reviewer.user_id}
        )
        rooms.append(room_id)
    for room_id in rooms:
        reviewer.must("POST", f"/_matrix/client/v3/join/{q(room_id)}", {})
    return rooms


def approvals(reviewer: Account, members: list[Account], rooms: list[str]) -> list[Part]:
    invites, local_invites = Part("invites to hs2"), Part("invites on hs1")
    started = time.monotonic()
    for member in members:
        part = local_invites if member.base == reviewer.base else invites
        for room_id in rooms:
            path = f"/_matrix/client/v3/rooms/{q(room_id)}/invite"
            answer = reviewer.call("POST", path, {"user_id": member.user_id})
            part.answers.append((f"invite {member.user_id} to {room_id}", answer))
    elapsed_invites = time.monotonic() - started
    joins, local_joins = Part("joins from hs2"), Part("joins on hs1")
    started = time.monotonic()
    for member in members:
        part = local_joins if member.base == reviewer.base else joins
        for room_id in rooms:
            answer = member.call("POST", f"/_matrix/client/v3/join/{q(room_id)}", {})
            part.answers.append((f"{member.user_id} joins {room_id}", answer))
    elapsed_joins = time.monotonic() - started
    for part in (local_invites, invites):
        part.seconds = sum(a.seconds for _, a in part.answers)
    for part in (local_joins, joins):
        part.seconds = sum(a.seconds for _, a in part.answers)
    print(
        f"     {len(members) * len(rooms)} invites in {elapsed_invites:.1f} s,"
        f" {len(members) * len(rooms)} joins in {elapsed_joins:.1f} s",
        flush=True,
    )
    return [local_invites, invites, local_joins, joins]


def joined_everywhere(members: list[Account], rooms: list[str]) -> None:
    for member in members:
        joined = set(member.must("GET", "/_matrix/client/v3/joined_rooms")["joined_rooms"])
        check(set(rooms) <= joined, f"{member.user_id} is not in every room")


def message_limit(account: Account, room_id: str) -> None:
    answers = []
    for _ in range(11):
        path = f"/_matrix/client/v3/rooms/{q(room_id)}/send/m.room.message/{account.next_txn()}"
        answers.append(account.call("PUT", path, {"msgtype": "m.text", "body": "batch"}))
    statuses = [a.status for a in answers]
    check(statuses == [200] * 10 + [429], f"eleven messages answered {statuses}")
    last = answers[-1].body
    check(last.get("errcode") == "M_LIMIT_EXCEEDED", f"eleventh message: {last}")
    check(last.get("error") == MESSAGE_LIMIT_ERROR, f"not the module's limit: {last}")
    check(isinstance(last.get("retry_after_ms"), int), f"no retry_after_ms: {last}")
    path = f"/_matrix/client/v3/rooms/{q(room_id)}/state/m.room.member/{q(account.user_id)}"
    account.must("PUT", path, {"membership": "join", "displayname": "batch"})


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument(
        "--any-limits",
        action="store_true",
        help="run even if the environment was started with the loose limits",
    )
    args = parser.parse_args()
    started = time.monotonic()
    try:
        mode = limits_mode()
        if mode != "baseline" and not args.any_limits:
            print(
                f"error: the environment runs the {mode} limits; start it with"
                " USIR_DEV_LIMITS=baseline tools/dev/env.sh up",
                file=sys.stderr,
            )
            return 2
        ok(f"hs1 runs the {mode} rate limits")
        suffix = secrets.token_hex(3)
        reviewer = login("hs1.usir.test", f"batch-reviewer-{suffix}")
        members = [
            login(server, f"batch-member{i}-{suffix}")
            for i, server in enumerate(["hs1.usir.test", "hs2.usir.test"] * (APPROVALS // 2))
        ]
        rooms = build_rooms(reviewer, suffix)
        ok(f"a space and {CHANNELS} rooms, the reviewer in all {len(rooms)}")
        for part in approvals(reviewer, members, rooms):
            part.report()
        joined_everywhere(members, rooms)
        ok(f"{APPROVALS} approvals into {CHANNELS} channels: every invite and join answered 200")
        message_limit(members[0], rooms[1])
        ok("the eleventh message at once is refused by the module, a state event passes")
    except E2EError as e:
        print(f"FAIL {e}", file=sys.stderr)
        return 1
    print(f"batch approvals passed in {time.monotonic() - started:.1f}s")
    return 0


if __name__ == "__main__":
    sys.exit(main())
