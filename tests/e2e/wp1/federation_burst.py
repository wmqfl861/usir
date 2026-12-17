#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Verification 14, finding 5: a burst of device changes on hs1 and joins from hs2.

Members of a large community on hs1 log in again, each login a new device. hs1 tells
hs2, and hs2 fetches each of those members' device lists from hs1, one federation
request per member. Meanwhile ``--joiners`` members on hs2 leave a channel of the
community and join it again through hs1. With Synapse's default ``rc_federation`` hs1
queues at most 50 requests of one server and answers the rest with 429; hs2 then treats
hs1 as unreachable for 10 minutes, and the joins after that fail. The configuration
baseline queues them instead.

Run it on the community that ``resources.py`` left behind; its summary prints
``space_stamp`` and the room ID ``general``::

    python3 tests/e2e/wp1/federation_burst.py --stamp 1234 --room '!…' --out burst.jsonl

The members are ``big<stamp>x<i>`` on hs1 and ``bigr<stamp>x<i>`` on hs2, as WP2's
``scale.py`` names them. hs2 fetches a device list only when it does not know the
member's earlier list; for a second run on the same community, ``--forget`` first stops
hs2, deletes what it keeps of those members' device lists (test accounts only) and
starts it again. The script counts hs1's answers to hs2 from hs1's access log and never
prints a log line.

Exit status 0 when every join succeeded, hs1 answered none of hs2's requests with 429
and hs2 did not back off from hs1.
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from datetime import UTC, datetime
from pathlib import Path
from typing import Any

from resources import Recorder, container, psql, run, wait_healthy

HS1 = ("hs1.usir.test", "http://127.0.0.1:8008")
HS2 = ("hs2.usir.test", "http://127.0.0.1:8009")
#: one line of Synapse's access log, for a request that another server signed
ACCESS = re.compile(
    r"^(?P<ts>\d{4}-\d\d-\d\d \d\d:\d\d:\d\d,\d{3}) - synapse\.access\.\S+ - .*?"
    r"\{(?P<origin>[^}]+)\} Processed request: (?P<seconds>[0-9.]+)sec/.*? "
    r"(?P<status>\d{3}) \"[A-Z]+ (?P<path>\S+)"
)
_OPENER = urllib.request.build_opener(urllib.request.ProxyHandler({}))


def call(
    base: str,
    method: str,
    path: str,
    body: Any = None,
    token: str | None = None,
    timeout: float = 120,
) -> tuple[int, Any]:
    data = json.dumps(body if body is not None else {}).encode() if method == "POST" else None
    request = urllib.request.Request(base + path, data=data, method=method)  # noqa: S310
    request.add_header("Content-Type", "application/json")
    if token:
        request.add_header("Authorization", f"Bearer {token}")
    try:
        with _OPENER.open(request, timeout=timeout) as answer:
            return answer.status, json.loads(answer.read() or b"{}")
    except urllib.error.HTTPError as error:
        try:
            return error.code, json.loads(error.read() or b"{}")
        except ValueError:
            return error.code, {}


def login(base: str, localpart: str) -> str:
    """The development login: a new device each time."""
    status, issued = call(base, "POST", "/_usir/client/v1/auth/dev/login", {"localpart": localpart})
    if status != 200:
        raise RuntimeError(f"dev login on {base}: {status}")
    status, answer = call(
        base,
        "POST",
        "/_matrix/client/v3/login",
        {"type": "m.login.token", "token": issued["login_token"]},
    )
    if status != 200:
        raise RuntimeError(f"token login on {base}: {status}")
    return answer["access_token"]


def backoff_ms() -> int:
    """How long hs2 currently waits before it tries hs1 again (0: it does not)."""
    found = psql(
        container("hs2-db"),
        f"SELECT coalesce(retry_interval, 0) FROM destinations WHERE destination = '{HS1[0]}'",  # noqa: S608
    )
    return int(found or 0)


def forget(stamp: str) -> int:
    """hs2 forgets the device lists of the hs1 members, so that it fetches them again."""
    hs2, db = container("hs2"), container("hs2-db")
    run("docker", "stop", hs2)
    # Only the test accounts of this stamp, which main() checked to be letters and digits.
    pattern = rf"^@big{stamp}x[0-9]+:{re.escape(HS1[0])}$"
    where = f"WHERE user_id ~ '{pattern}'"
    try:
        removed = psql(db, f"SELECT count(*) FROM device_lists_remote_extremeties {where}")  # noqa: S608
        psql(db, f"DELETE FROM device_lists_remote_extremeties {where}")  # noqa: S608
        psql(db, f"DELETE FROM device_lists_remote_cache {where}")  # noqa: S608
    finally:
        run("docker", "start", hs2)
    wait_healthy("hs2")
    return int(removed or 0)


def answers_to_hs2(since: str) -> dict[str, Any]:
    """hs1's answers to hs2's federation requests since then, from hs1's access log."""
    done = subprocess.run(  # noqa: S603
        ("docker", "logs", "--since", since, container("hs1")),  # noqa: S607
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        check=False,
    )
    by_kind: dict[str, int] = {}
    edges: list[tuple[float, int]] = []
    for line in done.stdout.splitlines():
        match = ACCESS.match(line)
        if not match or match["origin"] != HS2[0]:
            continue
        path = match["path"]
        if "/user/devices/" in path:
            kind = "devices"
        elif path.startswith("/_matrix/federation/"):
            kind = path.split("/")[4]
        else:
            kind = "other"
        key = f"{kind} {match['status']}"
        by_kind[key] = by_kind.get(key, 0) + 1
        ended = datetime.strptime(match["ts"], "%Y-%m-%d %H:%M:%S,%f").timestamp()
        edges += [(ended - float(match["seconds"]), 1), (ended, -1)]
    in_flight = peak = 0
    for _, step in sorted(edges):
        in_flight += step
        peak = max(peak, in_flight)
    return {
        "requests": sum(by_kind.values()),
        "rejected_429": sum(n for k, n in by_kind.items() if k.endswith(" 429")),
        "max_in_flight": peak,
        "by_kind": dict(sorted(by_kind.items())),
    }


def settle(since: str, quiet_s: float, limit_s: float) -> dict[str, Any]:
    """Wait until hs2 has sent no new request to hs1 for quiet_s seconds."""
    deadline = time.monotonic() + limit_s
    last = answers_to_hs2(since)
    while time.monotonic() < deadline:
        time.sleep(quiet_s)
        now = answers_to_hs2(since)
        if now["requests"] == last["requests"]:
            return now
        last = now
    return last


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument(
        "--stamp", required=True, help="space_stamp from the summary of resources.py"
    )
    parser.add_argument("--room", required=True, help="a channel of that community, e.g. general")
    parser.add_argument("--start", type=int, default=0, help="first hs1 member to log in again")
    parser.add_argument("--relogins", type=int, default=2000)
    parser.add_argument("--joiners", type=int, default=10, help="hs2 members who join again")
    parser.add_argument("--workers", type=int, default=16, help="logins at the same time")
    parser.add_argument("--forget", action="store_true", help="hs2 forgets the device lists first")
    parser.add_argument("--out", type=Path, help="append every record as a JSON line")
    args = parser.parse_args()
    if not re.fullmatch(r"[0-9a-z]+", args.stamp):
        parser.error("--stamp is the digits that scale.py put in the account names")
    record = Recorder(args.out)

    if args.forget:
        record("forgot", device_lists=forget(args.stamp))
    room = urllib.parse.quote(args.room, safe="")
    via = urllib.parse.quote(HS1[0], safe="")
    joiners = [login(HS2[1], f"bigr{args.stamp}x{i}") for i in range(1, 1 + args.joiners)]
    for token in joiners:
        status, _ = call(HS2[1], "POST", f"/_matrix/client/v3/rooms/{room}/leave", token=token)
        if status != 200:
            raise RuntimeError(f"leave: {status}")
    time.sleep(2)
    since = datetime.now(UTC).strftime("%Y-%m-%dT%H:%M:%SZ")
    record("left", joiners=len(joiners), backoff_ms=backoff_ms())

    started = time.monotonic()
    logged_in: dict[str, Any] = {}

    def one(name: str) -> bool:
        try:
            login(HS1[1], name)
        except (RuntimeError, OSError):
            return False
        return True

    def relogin() -> None:
        names = [f"big{args.stamp}x{i}" for i in range(args.start, args.start + args.relogins)]
        with ThreadPoolExecutor(args.workers) as pool:
            done = list(pool.map(one, names))
        logged_in.update(
            count=sum(done),
            failed=len(done) - sum(done),
            seconds=round(time.monotonic() - started, 1),
        )

    burst = threading.Thread(target=relogin)
    burst.start()
    time.sleep(5)
    joined = []
    for token in joiners:
        began = time.monotonic()
        try:
            status, body = call(
                HS2[1], "POST", f"/_matrix/client/v3/join/{room}?via={via}", token=token
            )
        except OSError:  # a timeout, or no answer at all
            status, body = 0, {}
        joined.append(status == 200)
        record(
            "join",
            at_s=round(began - started, 1),
            status=status,
            errcode=body.get("errcode") if isinstance(body, dict) else None,
            seconds=round(time.monotonic() - began, 2),
            backoff_ms=backoff_ms(),
        )
    burst.join()
    record("relogins", **logged_in)
    answers = settle(since, quiet_s=15, limit_s=600)
    after = backoff_ms()
    result = record(
        "summary",
        joins=len(joined),
        joins_ok=sum(joined),
        backoff_ms_after=after,
        **answers,
    )
    ok = all(joined) and answers["rejected_429"] == 0 and after == 0
    print(json.dumps(result, ensure_ascii=False, indent=2))
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
