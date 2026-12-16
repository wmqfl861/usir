#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Smoke test of the local development homeserver (standard library only).

Checks, against a running dev environment (``tools/dev/env.sh up``):

1. the development login issues login tokens, and ``m.login.token`` turns them
   into access tokens for two accounts;
2. bad input to the development login gets a ``USIR_`` error code;
3. ``usir_synapse.UsirModule`` started: its router answers for ``/_usir`` (the
   development login waits for the start-up and would answer 503 after a failed
   one) and its service account exists;
4. password login and open registration are disabled;
5. one account can invite the other into an encrypted room, the other joins,
   and both a room event and a to-device message reach the other account.

This covers the server side of what the minimal Matrix wrapper (0B) needs.
The actual end-to-end encryption is done by clients and tested there.

Usage: python3 tools/dev/smoke.py [--base-url http://127.0.0.1:8008]
"""

from __future__ import annotations

import argparse
import json
import secrets
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from typing import Any

DEV_LOGIN = "/_usir/client/v1/auth/dev/login"


class SmokeError(Exception):
    pass


class Client:
    def __init__(self, base_url: str) -> None:
        self.base_url = base_url.rstrip("/")
        self.token: str | None = None
        # Talk to the local server directly even when a proxy is configured.
        self._opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))

    def request(
        self, method: str, path: str, body: dict[str, Any] | None = None, expect: int = 200
    ) -> dict[str, Any]:
        data = None if body is None else json.dumps(body).encode()
        req = urllib.request.Request(self.base_url + path, data=data, method=method)
        req.add_header("Content-Type", "application/json")
        if self.token:
            req.add_header("Authorization", f"Bearer {self.token}")
        try:
            with self._opener.open(req, timeout=30) as resp:
                status, raw = resp.status, resp.read()
        except urllib.error.HTTPError as err:
            status, raw = err.code, err.read()
        payload = json.loads(raw) if raw else {}
        if status != expect:
            raise SmokeError(f"{method} {path}: expected {expect}, got {status}: {payload}")
        return payload


def wait_until_healthy(base_url: str, timeout_s: float) -> None:
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    deadline = time.monotonic() + timeout_s
    while True:
        try:
            with opener.open(base_url.rstrip("/") + "/health", timeout=5) as resp:
                if resp.status == 200:
                    return
        except (urllib.error.URLError, ConnectionError, TimeoutError):
            pass
        if time.monotonic() > deadline:
            raise SmokeError(f"{base_url} did not become healthy within {timeout_s:.0f}s")
        time.sleep(1)


def dev_login(base_url: str, localpart: str) -> Client:
    client = Client(base_url)
    issued = client.request("POST", DEV_LOGIN, {"v": 1, "localpart": localpart})
    for key in ("login_token", "user_id", "new_account", "takeover_required", "expires_in_ms"):
        if key not in issued:
            raise SmokeError(f"dev login response lacks {key!r}: {issued}")
    session = client.request(
        "POST",
        "/_matrix/client/v3/login",
        {"type": "m.login.token", "token": issued["login_token"]},
    )
    if session["user_id"] != issued["user_id"]:
        raise SmokeError(f"logged in as {session['user_id']}, expected {issued['user_id']}")
    client.token = session["access_token"]
    client.user_id = session["user_id"]  # type: ignore[attr-defined]
    client.device_id = session["device_id"]  # type: ignore[attr-defined]
    whoami = client.request("GET", "/_matrix/client/v3/account/whoami")
    if whoami["user_id"] != session["user_id"]:
        raise SmokeError(f"whoami mismatch: {whoami}")
    return client


def sync_until(client: Client, predicate: Any, timeout_s: float = 20) -> dict[str, Any]:
    since = None
    deadline = time.monotonic() + timeout_s
    while time.monotonic() < deadline:
        query = {"timeout": "2000"}
        if since:
            query["since"] = since
        result = client.request("GET", "/_matrix/client/v3/sync?" + urllib.parse.urlencode(query))
        if predicate(result):
            return result
        since = result.get("next_batch")
    raise SmokeError("expected data did not arrive via /sync")


def run(base_url: str) -> None:
    suffix = secrets.token_hex(4)
    alice = dev_login(base_url, f"smoke-alice-{suffix}")
    bob = dev_login(base_url, f"smoke-bob-{suffix}")
    print(f"ok   dev login + m.login.token for {alice.user_id} and {bob.user_id}")  # type: ignore[attr-defined]

    anon = Client(base_url)
    bad = anon.request("POST", DEV_LOGIN, {"localpart": "Not Valid"}, expect=400)
    if bad.get("errcode") != "USIR_DEV_INVALID_LOCALPART":
        raise SmokeError(f"unexpected error for a bad localpart: {bad}")
    print("ok   bad localpart rejected with USIR_DEV_INVALID_LOCALPART")

    missing = anon.request("GET", "/_usir/public/v1/smoke-missing", expect=404)
    if missing.get("errcode") != "M_UNRECOGNIZED":
        raise SmokeError(f"/_usir is not served by the usir_synapse router: {missing}")
    server_name = alice.user_id.split(":", 1)[1]  # type: ignore[attr-defined]
    service = urllib.parse.quote(f"@usir-service:{server_name}")
    profile = alice.request("GET", f"/_matrix/client/v3/profile/{service}")
    if profile.get("displayname") != "U社":
        raise SmokeError(f"the usir_synapse service account is missing: {profile}")
    print("ok   usir_synapse started: router, migrations, service account")

    flows = {f["type"] for f in anon.request("GET", "/_matrix/client/v3/login")["flows"]}
    if "m.login.password" in flows:
        raise SmokeError(f"password login must be disabled, flows: {sorted(flows)}")
    anon.request(
        "POST",
        "/_matrix/client/v3/register",
        {"username": f"smoke-{suffix}", "password": secrets.token_hex(8)},
        expect=403,
    )
    print("ok   password login and open registration are disabled")

    room = alice.request(
        "POST",
        "/_matrix/client/v3/createRoom",
        {
            "preset": "private_chat",
            "is_direct": True,
            "invite": [bob.user_id],  # type: ignore[attr-defined]
            "initial_state": [
                {
                    "type": "m.room.encryption",
                    "state_key": "",
                    "content": {"algorithm": "m.megolm.v1.aes-sha2"},
                }
            ],
        },
    )["room_id"]
    sync_until(bob, lambda r: room in r.get("rooms", {}).get("invite", {}))
    bob.request("POST", f"/_matrix/client/v3/join/{urllib.parse.quote(room)}", {})
    print(f"ok   {room} created encrypted, invite delivered, joined")

    txn = secrets.token_hex(8)
    # The server never looks inside m.room.encrypted; a placeholder payload is enough here.
    alice.request(
        "PUT",
        f"/_matrix/client/v3/rooms/{urllib.parse.quote(room)}/send/m.room.encrypted/{txn}",
        {"algorithm": "m.megolm.v1.aes-sha2", "ciphertext": "smoke", "session_id": "smoke"},
    )

    def has_event(r: dict[str, Any]) -> bool:
        events = r.get("rooms", {}).get("join", {}).get(room, {}).get("timeline", {})
        return any(e.get("type") == "m.room.encrypted" for e in events.get("events", []))

    sync_until(bob, has_event)
    print("ok   room event delivered")

    alice.request(
        "PUT",
        f"/_matrix/client/v3/sendToDevice/org.usir.smoke/{txn}",
        {"messages": {bob.user_id: {bob.device_id: {"nonce": txn}}}},  # type: ignore[attr-defined]
    )

    def has_to_device(r: dict[str, Any]) -> bool:
        events = r.get("to_device", {}).get("events", [])
        return any(e.get("content", {}).get("nonce") == txn for e in events)

    sync_until(bob, has_to_device)
    print("ok   to-device message delivered")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--base-url", default="http://127.0.0.1:8008")
    parser.add_argument("--wait", type=float, default=60, help="seconds to wait for /health")
    args = parser.parse_args()
    try:
        wait_until_healthy(args.base_url, args.wait)
        run(args.base_url)
    except SmokeError as err:
        print(f"FAIL {err}", file=sys.stderr)
        return 1
    print("smoke test passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
