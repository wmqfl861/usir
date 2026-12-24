#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Smoke test of the local development environment (standard library only).

Run it with ``tools/dev/env.sh smoke``, which also starts the echo proxy that the
ingress checks need. Against the running environment it checks:

1. both homeservers: the development login issues login tokens and
   ``m.login.token`` turns them into access tokens; bad input gets a ``USIR_``
   code; ``usir_synapse.UsirModule`` started (its router answers for ``/_usir``
   and its service account exists) and offers email and phone login; password
   login and registration are off;
2. the configuration baseline as a client sees it: no room directory and no
   publishing to it, no user search, the 100 MB upload limit, and the U社
   markers in the state that comes with an invite;
3. on hs1: an encrypted room of the DM template, invite, join, a room event and
   a to-device message;
4. push from hs1 to the push fake: event and room IDs only, no unread count;
5. federation: an account on hs1 invites one on hs2, which joins through the
   ingress proxies, and messages go both ways;
6. the ingress proxies: TLS with the dev CA, ``/.well-known/matrix/server``
   answered by the proxy itself (also with its upstream not Synapse), no
   ``/_synapse/admin``, ``/_usir/internal`` or page of Synapse's own however it is
   spelt, and no script in those that belong to the client API; through the echo
   proxy, the client address only on ``/_usir/client/v1/auth/`` and
   ``/_usir/public/``, and never a forwarding header; every federation request,
   however its path is spelt, only after the module was asked, and refused as the
   module says; no path with ``..`` in it at all; and, where the back end is for
   some addresses only, none of it for the others, however its path is spelt;
7. coturn of both servers: an allocation with TURN REST credentials, refused
   with a wrong password; then the relay credentials of each server's module,
   with that server's addresses, on its own coturn (so both use one secret), and
   data from a relay on one server to a relay on the other and back;
8. the stand-ins: mail through Mailpit, SMS with failures on request, ID tokens
   of both providers (signature checked against the JWKS) and the web flow;
9. email and phone login on hs1, on PostgreSQL: a challenge solved by the
   fakes' helper, the code from Mailpit or the SMS stand-in, a wrong code refused,
   then a new account that logs in with ``m.login.token`` and the device ID the
   module chose;
10. the back end on hs1: a login link from its command line (``env.sh admin``),
   refused from another origin, exchanged once for a session cookie with the
   contract's attributes, the session's actor, and logging out; a server put on
   the block list and taken off again, whose federation requests hs1's ingress
   refuses in between; then its pages
   (web/admin) at ``/admin/`` through both ingress proxies: the security
   headers, ``index.html`` never cached, the hashed files of ``assets/`` cached
   for good, and ``/admin`` redirected to ``/admin/``;
11. the community directory: healthy, offered by both servers (``server_info``
   and the ``listing`` feature of ``/version``), its categories through hs1's
   module and a search through hs2's. Listing a community end to end is WP10's
   test.

The actual end-to-end encryption is done by clients and tested there.

Usage: python3 tools/dev/smoke.py [--local-dir server/deploy/dev/.local]
"""

from __future__ import annotations

import argparse
import base64
import hashlib
import hmac
import http.client
import ipaddress
import json
import re
import secrets
import smtplib
import socket
import ssl
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from collections.abc import Callable
from email.message import EmailMessage
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parent))
import stun

ROOT = Path(__file__).resolve().parents[2]
DEV_LOGIN = "/_usir/client/v1/auth/dev/login"
AUTH = "/_usir/client/v1/auth"
SERVER_INFO = "/_usir/client/v1/server_info"
#: The sender in server/deploy/dev/synapse/common.yaml.
CODE_SENDER = "codes@usir.test"
RELAY_CREDENTIALS = "/_usir/client/v1/relay/credentials"
RELAY_USERNAME = re.compile(r"^([0-9]+):([A-Za-z0-9_-]{22})$")
ADMIN_SESSION = "/_usir/admin/v1/session"
ADMIN_COOKIE = "usir_admin_session"
HS1, HS2 = "http://127.0.0.1:8008", "http://127.0.0.1:8009"
INGRESS = {"hs1.usir.test": 8443, "hs2.usir.test": 8444}
ECHO_PORT, ECHO_NAME = 8445, "echo.usir.test"
TURN = {"hs1.usir.test": 3478, "hs2.usir.test": 3479}
MAILPIT, FAKES = "http://127.0.0.1:8025", "http://127.0.0.1:8090"
DIRECTORY = "http://127.0.0.1:8092"
PUSH_URL = "http://fakes:8090/_matrix/push/v1/notify"
FORWARDING_HEADERS = ("x-forwarded-for", "x-forwarded-proto", "x-forwarded-host", "forwarded")
MAX_UPLOAD = 100 * 1024 * 1024
#: DigestInfo prefix of SHA-256 in PKCS #1 v1.5 signatures.
SHA256_DIGEST_INFO = bytes.fromhex("3031300d060960864801650304020105000420")


class SmokeError(Exception):
    pass


def check(condition: bool, message: str) -> None:
    if not condition:
        raise SmokeError(message)


# Talk to the local services directly even when a proxy is configured.
_OPENER = urllib.request.build_opener(urllib.request.ProxyHandler({}))


def http_json(
    method: str,
    url: str,
    body: Any = None,
    token: str | None = None,
    expect: int | None = 200,
) -> tuple[int, Any]:
    data = None if body is None else json.dumps(body).encode()
    req = urllib.request.Request(url, data=data, method=method)
    req.add_header("Content-Type", "application/json")
    if token:
        req.add_header("Authorization", f"Bearer {token}")
    try:
        with _OPENER.open(req, timeout=30) as resp:
            status, raw = resp.status, resp.read()
    except urllib.error.HTTPError as err:
        status, raw = err.code, err.read()
    try:
        payload = json.loads(raw) if raw else {}
    except ValueError:
        payload = raw.decode(errors="replace")
    if expect is not None and status != expect:
        raise SmokeError(f"{method} {url}: expected {expect}, got {status}: {payload}")
    return status, payload


class Client:
    """A Matrix account on one homeserver."""

    def __init__(self, base_url: str) -> None:
        self.base_url = base_url.rstrip("/")
        self.token: str | None = None
        self.user_id = ""
        self.device_id = ""

    def request(
        self, method: str, path: str, body: dict[str, Any] | None = None, expect: int = 200
    ) -> dict[str, Any]:
        return http_json(method, self.base_url + path, body, self.token, expect)[1]


def wait_until_healthy(base_url: str, timeout_s: float) -> None:
    deadline = time.monotonic() + timeout_s
    while True:
        try:
            with _OPENER.open(base_url.rstrip("/") + "/health", timeout=5) as resp:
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
        check(key in issued, f"dev login response lacks {key!r}: {issued}")
    session = client.request(
        "POST",
        "/_matrix/client/v3/login",
        {"type": "m.login.token", "token": issued["login_token"]},
    )
    check(
        session["user_id"] == issued["user_id"],
        f"logged in as {session['user_id']}, expected {issued['user_id']}",
    )
    client.token = session["access_token"]
    client.user_id = session["user_id"]
    client.device_id = session["device_id"]
    whoami = client.request("GET", "/_matrix/client/v3/account/whoami")
    check(whoami["user_id"] == session["user_id"], f"whoami mismatch: {whoami}")
    return client


def sync_until(
    client: Client, predicate: Callable[[dict[str, Any]], bool], timeout_s: float = 20
) -> dict[str, Any]:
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
    raise SmokeError(f"expected data did not arrive via /sync for {client.user_id}")


def poll(fetch: Callable[[], Any], timeout_s: float, what: str) -> Any:
    deadline = time.monotonic() + timeout_s
    while time.monotonic() < deadline:
        found = fetch()
        if found:
            return found
        time.sleep(0.5)
    raise SmokeError(f"{what} did not arrive within {timeout_s:.0f}s")


def quote(value: str) -> str:
    return urllib.parse.quote(value, safe="")


def create_dm_room(creator: Client, invitee: Client) -> str:
    """An encrypted one-to-one room with the org.usir.dm marker (the DM template)."""
    return creator.request(
        "POST",
        "/_matrix/client/v3/createRoom",
        {
            "preset": "trusted_private_chat",
            "is_direct": True,
            "invite": [invitee.user_id],
            "initial_state": [
                {
                    "type": "m.room.encryption",
                    "state_key": "",
                    "content": {"algorithm": "m.megolm.v1.aes-sha2"},
                },
                {"type": "org.usir.dm", "state_key": "", "content": {"v": 1}},
            ],
        },
    )["room_id"]


def send_encrypted(client: Client, room: str) -> str:
    # The server never looks inside m.room.encrypted; a placeholder is enough here.
    txn = secrets.token_hex(8)
    return client.request(
        "PUT",
        f"/_matrix/client/v3/rooms/{quote(room)}/send/m.room.encrypted/{txn}",
        {"algorithm": "m.megolm.v1.aes-sha2", "ciphertext": "smoke", "session_id": "smoke"},
    )["event_id"]


def has_timeline_event(room: str, event_id: str) -> Callable[[dict[str, Any]], bool]:
    def predicate(result: dict[str, Any]) -> bool:
        timeline = result.get("rooms", {}).get("join", {}).get(room, {}).get("timeline", {})
        return any(e.get("event_id") == event_id for e in timeline.get("events", []))

    return predicate


def has_invite(room: str) -> Callable[[dict[str, Any]], bool]:
    return lambda result: room in result.get("rooms", {}).get("invite", {})


# ---- 1. Both homeservers ---------------------------------------------------------


def check_homeserver(base_url: str, names: tuple[str, str], suffix: str) -> tuple[Client, Client]:
    alice = dev_login(base_url, f"smoke-{names[0]}-{suffix}")
    bob = dev_login(base_url, f"smoke-{names[1]}-{suffix}")
    server_name = alice.user_id.split(":", 1)[1]
    print(f"ok   {server_name}: dev login + m.login.token for two accounts")

    anon = Client(base_url)
    bad = anon.request("POST", DEV_LOGIN, {"localpart": "Not Valid"}, expect=400)
    check(
        bad.get("errcode") == "USIR_DEV_INVALID_LOCALPART",
        f"unexpected error for a bad localpart: {bad}",
    )
    missing = anon.request("GET", "/_usir/public/v1/smoke-missing", expect=404)
    check(
        missing.get("errcode") == "M_UNRECOGNIZED",
        f"/_usir is not served by the usir_synapse router: {missing}",
    )
    service = quote(f"@usir-service:{server_name}")
    profile = alice.request("GET", f"/_matrix/client/v3/profile/{service}")
    check(profile.get("displayname") == "U社", f"the service account is missing: {profile}")
    registration = anon.request("GET", SERVER_INFO).get("registration", {})
    for method, config in (
        ("email", "auth.email"),
        ("phone", "auth.sms"),
        ("google", "auth.google"),
        ("apple", "auth.apple"),
    ):
        check(
            method in registration.get("login_methods", []) and method in registration["methods"],
            f"{method} login is not offered (identity key and {config}): {registration}",
        )
    print(
        f"ok   {server_name}: USIR_ errors, usir_synapse router, service account,"
        " email, SMS, Google, Apple"
    )

    flows = {f["type"] for f in anon.request("GET", "/_matrix/client/v3/login")["flows"]}
    check("m.login.password" not in flows, f"password login must be off, flows: {sorted(flows)}")
    anon.request(
        "POST",
        "/_matrix/client/v3/register",
        {"username": f"smoke-{suffix}", "password": secrets.token_hex(8)},
        expect=403,
    )
    print(f"ok   {server_name}: password login and registration are off")
    return alice, bob


# ---- 2. and 3. The baseline and a DM room on hs1 ------------------------------------


def check_baseline_and_dm(alice: Client, bob: Client) -> str:
    config = alice.request("GET", "/_matrix/client/v1/media/config")
    check(config.get("m.upload.size") == MAX_UPLOAD, f"upload limit is not 100 MB: {config}")
    public = alice.request("GET", "/_matrix/client/v3/publicRooms")
    check(public.get("chunk") == [], f"the room directory must be empty: {public}")
    found = alice.request(
        "POST", "/_matrix/client/v3/user_directory/search", {"search_term": bob.user_id[1:]}
    )
    check(found.get("results") == [], f"user search must find nobody: {found}")

    room = create_dm_room(alice, bob)
    alice.request(
        "PUT",
        f"/_matrix/client/v3/directory/list/room/{quote(room)}",
        {"visibility": "public"},
        expect=403,
    )
    invited = sync_until(bob, has_invite(room))
    stripped = invited["rooms"]["invite"][room]["invite_state"]["events"]
    check(
        any(e.get("type") == "org.usir.dm" for e in stripped),
        f"the invite does not carry org.usir.dm: {[e.get('type') for e in stripped]}",
    )
    print("ok   baseline: no room directory, no user search, 100 MB uploads, markers in invites")

    bob.request("POST", f"/_matrix/client/v3/join/{quote(room)}", {})
    event_id = send_encrypted(alice, room)
    sync_until(bob, has_timeline_event(room, event_id))
    print(f"ok   {room}: DM template, invite, join, room event delivered")

    txn = secrets.token_hex(8)
    alice.request(
        "PUT",
        f"/_matrix/client/v3/sendToDevice/org.usir.smoke/{txn}",
        {"messages": {bob.user_id: {bob.device_id: {"nonce": txn}}}},
    )

    def has_to_device(result: dict[str, Any]) -> bool:
        events = result.get("to_device", {}).get("events", [])
        return any(e.get("content", {}).get("nonce") == txn for e in events)

    sync_until(bob, has_to_device)
    print("ok   to-device message delivered")
    return room


# ---- 4. Push -------------------------------------------------------------------------


def check_push(alice: Client, bob: Client, room: str, suffix: str) -> None:
    pushkey = f"smoke-{suffix}"
    bob.request(
        "POST",
        "/_matrix/client/v3/pushers/set",
        {
            "kind": "http",
            "app_id": "org.usir.smoke",
            "pushkey": pushkey,
            "app_display_name": "smoke",
            "device_display_name": "smoke",
            "lang": "zh-Hans",
            "data": {
                "url": PUSH_URL,
                "format": "event_id_only",
                "org.matrix.msc4076.disable_badge_count": True,
            },
        },
    )
    event_id = send_encrypted(alice, room)

    def pushed() -> dict[str, Any] | None:
        listed = http_json("GET", f"{FAKES}/_fake/push?pushkey={quote(pushkey)}")[1]
        for entry in listed["notifications"]:
            if entry["notification"].get("event_id") == event_id:
                return entry["notification"]
        return None

    notification = poll(pushed, 30, "the push for the new event")
    extra = set(notification) - {"event_id", "room_id", "prio", "devices"}
    check(not extra, f"the push carries more than IDs: {sorted(extra)}")
    check(notification["room_id"] == room, f"push for the wrong room: {notification}")

    # Without read receipts the gateway never learns an unread count. (Any read
    # receipt, public or private, makes Synapse 1.167.0 send a badge-only push
    # with counts despite disable_badge_count: see server/deploy/dev/README.md.)
    event_id = send_encrypted(alice, room)
    poll(pushed, 30, "the push for the second event")
    listed = http_json("GET", f"{FAKES}/_fake/push?pushkey={quote(pushkey)}")[1]
    counts = [e["notification"] for e in listed["notifications"] if "counts" in e["notification"]]
    check(not counts, f"the gateway received unread counts: {counts}")
    print("ok   push to the fake gateway: event and room ID only, no unread count")


# ---- 5. Federation -------------------------------------------------------------------


def check_federation(alice: Client, carol: Client) -> None:
    room = create_dm_room(alice, carol)
    sync_until(carol, has_invite(room), timeout_s=60)
    carol.request("POST", f"/_matrix/client/v3/join/{quote(room)}", {})
    from_alice = send_encrypted(alice, room)
    sync_until(carol, has_timeline_event(room, from_alice), timeout_s=60)
    from_carol = send_encrypted(carol, room)
    sync_until(alice, has_timeline_event(room, from_carol), timeout_s=60)
    print(f"ok   federation: {alice.user_id} and {carol.user_id} in one room, both ways")


# ---- 6. Ingress proxies --------------------------------------------------------------


class _SniConnection(http.client.HTTPSConnection):
    """HTTPS to 127.0.0.1 that presents and verifies a server name."""

    def __init__(self, port: int, server_name: str, context: ssl.SSLContext) -> None:
        super().__init__("127.0.0.1", port, context=context, timeout=10)
        self._server_name = server_name
        self._tls = context

    def connect(self) -> None:
        sock = socket.create_connection((self.host, self.port), self.timeout)
        self.sock = self._tls.wrap_socket(sock, server_hostname=self._server_name)


def ingress_page(
    tls: ssl.SSLContext, port: int, server_name: str, path: str
) -> tuple[int, dict[str, str], bytes]:
    """A GET through an ingress proxy: status, headers (lower-case names) and body."""
    conn = _SniConnection(port, server_name, tls)
    try:
        conn.request("GET", path, headers={"Host": server_name})
        resp = conn.getresponse()
        return resp.status, {k.lower(): v for k, v in resp.getheaders()}, resp.read()
    finally:
        conn.close()


def ingress_get(
    tls: ssl.SSLContext, port: int, server_name: str, path: str, headers: dict[str, str]
) -> tuple[int, Any]:
    conn = _SniConnection(port, server_name, tls)
    try:
        # http.client sends the path exactly as given, without normalising it.
        conn.request("GET", path, headers={"Host": server_name, **headers})
        resp = conn.getresponse()
        raw = resp.read()
    finally:
        conn.close()
    try:
        return resp.status, json.loads(raw) if raw else {}
    except ValueError:
        return resp.status, raw.decode(errors="replace")


def spellings(path: str) -> tuple[str, ...]:
    """Ways to write a path that a proxy might take for another one."""
    _, first, second, rest = path.split("/", 3)
    return (
        path,
        f"/{first}/%{ord(second[0]):02x}{second[1:]}/{rest}",
        f"/{first}//{second}/{rest}",
        f"/{first.upper()}/{second}/{rest}",
        f"/{first}/./{second}/{rest}",
        f"/{first}/x/../{second}/{rest}",
        f"/{first}/{second}/{rest}/..%2f..%2f..%2f..%2f..%2fx",
        f"/{first}%2f{second}/{rest}",
        f"//{first}/{second}/{rest}",
    )


#: What the proxies ask the module before they pass a federation request on.
FEDERATION_CHECK = "/_usir/internal/v1/federation_check"
#: What they answer 404 to, though their upstream has it: two that only the server itself
#: may ask for, and two of Synapse's own web pages.
NOT_FORWARDED = (
    "/_synapse/admin/v1/server_version",
    FEDERATION_CHECK,
    "/_matrix/static/client/login/",
    "/_synapse/client/media_upload_limit_exceeded",
)
#: A page of Synapse's that they do pass on, being part of the client API.
LOGIN_PAGE = "/_matrix/client/v3/auth/m.login.registration_token/fallback/web?session=x"
#: Which takes its scripts and its origin away: the back end has the same address.
SANDBOX = "sandbox; default-src 'none'; frame-ancestors 'none'"


def check_ingress(tls: ssl.SSLContext) -> None:
    for path in NOT_FORWARDED:
        status, _ = http_json("GET", HS1 + path, expect=None)
        check(status == 200, f"{path} should answer on the direct port, to compare with: {status}")
    for server_name, port in INGRESS.items():
        status, versions = ingress_get(tls, port, server_name, "/_matrix/client/versions", {})
        check(status == 200 and "versions" in versions, f"{server_name}: {status} {versions}")
        _, wellknown = ingress_get(tls, port, server_name, "/.well-known/matrix/server", {})
        check(
            wellknown == {"m.server": f"{server_name}:443"},
            f"{server_name}: unexpected /.well-known/matrix/server {wellknown}",
        )
        for path in (spelt for path in NOT_FORWARDED for spelt in spellings(path)):
            status, body = ingress_get(tls, port, server_name, path, {})
            check(status == 404, f"{server_name}{path} must be 404, got {status}: {body}")
        status, headers, _ = ingress_page(tls, port, server_name, LOGIN_PAGE)
        check(
            status == 200 and headers.get("content-type", "").startswith("text/html"),
            f"{server_name}{LOGIN_PAGE}: {status} {headers.get('content-type')}, not a page",
        )
        policy = headers.get("content-security-policy")
        check(policy == SANDBOX, f"{server_name}: a page of Synapse's may do more: {policy!r}")
    print(
        "ok   ingress: TLS with the dev CA, well-known, no /_synapse/admin, no"
        " /_usir/internal and no page of Synapse's however spelt"
    )

    spoofed = {
        "X-Usir-Client-Address": "203.0.113.7",
        "X-Forwarded-For": "203.0.113.8",
        "X-Forwarded-Proto": "http",
        "X-Forwarded-Host": "spoofed.example",
        "Forwarded": "for=203.0.113.9",
        "X-Real-IP": "203.0.113.10",
    }

    def echo(path: str, headers: dict[str, str]) -> tuple[int, Any]:
        try:
            return ingress_get(tls, ECHO_PORT, ECHO_NAME, path, headers)
        except OSError as err:
            raise SmokeError(
                f"echo proxy unreachable ({err}); run the smoke test with tools/dev/env.sh smoke"
            ) from err

    def not_leaked(what: str, headers: dict[str, str]) -> None:
        leaked = [name for name in (*FORWARDING_HEADERS, "x-real-ip") if name in headers]
        check(not leaked, f"{what}: the proxy forwards {leaked}")

    def echoed(path: str) -> dict[str, str]:
        status, body = echo(path, spoofed)
        check(status == 200 and body.get("path") == path, f"echo of {path}: {status} {body}")
        not_leaked(path, body["headers"])
        return body["headers"]

    for path in ("/_usir/client/v1/auth/x", "/_usir/public/v1/x"):
        address = echoed(path).get("x-usir-client-address", "")
        check(address != spoofed["X-Usir-Client-Address"], f"{path}: client could set the address")
        try:
            ipaddress.ip_address(address)
        except ValueError as err:
            raise SmokeError(
                f"{path}: X-Usir-Client-Address is not an address: {address!r}"
            ) from err
    for path in (
        "/_matrix/client/v3/sync",
        "/_matrix/client/v3/%73ync",
        "/_matrix/federation/v1/version",
        "/_usir/client/v1/community/x",
        "/_usir/client/v1/authx",
    ):
        check("x-usir-client-address" not in echoed(path), f"{path}: carries the client address")
    print("ok   ingress: client address only on /auth/ and /_usir/public/, no forwarding headers")

    # Before a federation request the proxy asks its upstream, which here refuses on
    # demand (fakes.py): the refusal comes back as it is and shows what was asked.
    named = {**spoofed, "Authorization": 'X-Matrix origin="blocked.usir.test"'}
    federation = "/_matrix/federation/v1/version"
    for path in spellings(federation):
        status, asked = echo(path, {**named, "X-Fakes-Check-Status": "403"})
        if ".." in path:
            # Resolved it can be another path than the one Synapse sees: not passed on.
            check(
                (status, asked.get("errcode")) == (404, "M_UNRECOGNIZED"),
                f"{path} reaches Synapse: {status} {asked}",
            )
            continue
        check(
            status == 403 and (asked.get("method"), asked.get("path")) == ("GET", FEDERATION_CHECK),
            f"{path} reaches Synapse without the module being asked: {status} {asked}",
        )
        headers = asked["headers"]
        check(
            headers.get("authorization") == named["Authorization"],
            f"{path}: the module is asked without the Authorization header: {sorted(headers)}",
        )
        not_leaked(f"the question before {path}", headers)
        about = ("x-usir-client-address", "x-forwarded-method", "x-forwarded-uri")
        extra = [name for name in about if name in headers]
        check(not extra, f"the question before {path} carries {extra}")
    status, _ = echo(federation, {**named, "X-Fakes-Check-Status": "503"})
    check(status == 503, f"the module being out of service must stay a 503, got {status}")
    status, body = echo("/_matrix/key/v2/server", {**named, "X-Fakes-Check-Status": "403"})
    check(
        status == 200 and body.get("path") == "/_matrix/key/v2/server",
        f"the signing keys must be there for every server: {status} {body}",
    )
    print("ok   ingress: federation only after the module was asked, its refusal passed back")

    # The echo proxy has the back end for one address only (compose.yaml), and this is not
    # it. hs1 and hs2 have it for everybody, as check_admin_pages sees.
    for path in (
        *("/admin", "/admin/", "/%61dmin/", "/_usir/admin", "/_usir/admin/"),
        *spellings("/admin/assets/x"),
        *spellings(ADMIN_SESSION),
    ):
        status, body = echo(path, {})
        check(
            status == 404 and isinstance(body, dict) and body.get("errcode") == "M_UNRECOGNIZED",
            f"{path} is there for an address that may not open the back end: {status} {body}",
        )
    print("ok   ingress: no back end for other addresses than those that may open it")

    # The proxy answers the well-known itself, so that it does not fail while
    # Synapse restarts: the echo proxy's upstream would answer with the request.
    status, headers, raw = ingress_page(tls, ECHO_PORT, ECHO_NAME, "/.well-known/matrix/server")
    check(
        status == 200
        and headers.get("content-type", "").startswith("application/json")
        and json.loads(raw) == {"m.server": f"{ECHO_NAME}:443"},
        f"the ingress passes /.well-known/matrix/server on: {status} {raw[:200]!r}",
    )
    print("ok   ingress: /.well-known/matrix/server answered by the proxy, not by its upstream")


# ---- 7. coturn -----------------------------------------------------------------------


def check_turn(secret: str) -> None:
    for server_name, port in TURN.items():
        username, password = stun.turn_rest_credentials(secret, "smoke")
        allocation = stun.allocate_and_release("127.0.0.1", port, username, password)
        check(allocation.lifetime_s > 0, f"{server_name}: odd allocation {allocation}")
        try:
            stun.allocate_and_release("127.0.0.1", port, username, password + "x")
        except stun.TurnError as err:
            check(err.code == 401, f"{server_name}: wrong password gave {err}")
        else:
            raise SmokeError(f"{server_name}: coturn accepted a wrong password")
    print("ok   coturn on both servers: TURN REST credentials accepted, wrong ones refused")


def relay_uris(port: int) -> list[str]:
    """The relay addresses of common.yaml, with the server's USIR_TURN_PORT."""
    return [f"turn:127.0.0.1:{port}?transport={transport}" for transport in ("udp", "tcp")]


def relay_credentials(server_name: str, port: int, account: Client) -> tuple[str, str]:
    """The module's credentials, checked; error messages name fields, never values."""
    relay = Client(account.base_url).request("GET", SERVER_INFO).get("relay", {})
    check(relay.get("available") is True, f"{server_name}: server_info has no relay: {relay}")
    status, _ = http_json("GET", account.base_url + RELAY_CREDENTIALS, expect=None)
    check(status == 401, f"{server_name}: relay credentials without a token gave {status}")

    day = int(time.time()) // 86_400
    before_ms = int(time.time() * 1000)
    first = account.request("GET", RELAY_CREDENTIALS)
    after_ms = int(time.time() * 1000)
    again = account.request("GET", RELAY_CREDENTIALS)
    username, password = str(first.get("username", "")), first.get("password")
    parts = RELAY_USERNAME.match(username)
    if first.get("v") != 1 or parts is None or not isinstance(password, str):
        raise SmokeError(
            f"{server_name}: the relay credentials do not follow the contract"
            f" (fields {sorted(first)})"
        )
    expiry_ms, label = int(parts.group(1)) * 1000, parts.group(2)
    ttl_ms = first.get("ttl_ms")
    check(
        isinstance(ttl_ms, int)
        and ttl_ms > 0
        and before_ms - 1000 <= expiry_ms - ttl_ms <= after_ms + 1000,
        f"{server_name}: ttl_ms does not match the expiry in the user name",
    )
    check(
        first.get("uris") == relay_uris(port),
        f"{server_name}: relay addresses {first.get('uris')}, expected {relay_uris(port)}",
    )
    check(
        first.get("max_file_bytes") == relay.get("max_file_bytes"),
        f"{server_name}: max_file_bytes differs from server_info's",
    )
    again_parts = RELAY_USERNAME.match(str(again.get("username", "")))
    check(
        day != int(time.time()) // 86_400
        or (again_parts is not None and again_parts.group(2) == label),
        f"{server_name}: the label changed within the day",
    )
    return username, password


def check_relay(accounts: dict[str, Client]) -> None:
    """Each server's credentials on its own coturn, and data between the two relays."""
    (name1, port1), (name2, port2) = TURN.items()
    user1, password1 = relay_credentials(name1, port1, accounts[name1])
    user2, password2 = relay_credentials(name2, port2, accounts[name2])
    try:
        with (
            stun.Relay("127.0.0.1", port1, user1, password1) as relay1,
            stun.Relay("127.0.0.1", port2, user2, password2) as relay2,
        ):
            one, two = relay1.allocate(), relay2.allocate()
            relay1.permit(two.relayed[0])
            relay2.permit(one.relayed[0])
            relay1.send(two.relayed, b"smoke 1")
            got = relay2.receive()
            relay2.send(one.relayed, b"smoke 2")
            back = relay1.receive()
            relay1.release()
            relay2.release()
    except stun.TurnError as err:
        raise SmokeError(f"relaying with the module's credentials: {err}") from err
    check(
        got == (one.relayed, b"smoke 1") and back == (two.relayed, b"smoke 2"),
        f"relayed data went astray: {got[0]} and {back[0]}",
    )
    dev_network = ipaddress.ip_network("10.231.0.0/24")
    check(
        all(ipaddress.ip_address(a.relayed[0]) in dev_network for a in (one, two)),
        f"relay addresses outside the dev network: {one.relayed}, {two.relayed}",
    )
    print("ok   relay credentials from both modules: own coturn, own addresses, data between them")


# ---- 8. Stand-ins for external services -------------------------------------------


def check_mail(suffix: str) -> None:
    address = f"smoke-{suffix}@example.test"
    message = EmailMessage()
    message["From"] = "noreply@hs1.usir.test"
    message["To"] = address
    message["Subject"] = f"smoke {suffix}"
    message.set_content(f"code {suffix}")
    with smtplib.SMTP("127.0.0.1", 1025, timeout=10) as smtp:
        smtp.send_message(message)

    def arrived() -> list[dict[str, Any]]:
        query = urllib.parse.quote(f'to:"{address}"')
        return http_json("GET", f"{MAILPIT}/api/v1/search?query={query}")[1]["messages"]

    messages = poll(arrived, 10, "the mail in Mailpit")
    check(messages[0]["Subject"] == f"smoke {suffix}", f"unexpected mail: {messages[0]}")
    http_json("DELETE", f"{MAILPIT}/api/v1/messages", {"IDs": [m["ID"] for m in messages]})
    print("ok   mail: SMTP to Mailpit, found through its API")


def check_sms() -> None:
    number = "+86138" + "".join(secrets.choice("0123456789") for _ in range(8))
    sent = http_json("POST", f"{FAKES}/sms/v1/send", {"to": number, "text": "smoke 1"})[1]
    listed = http_json("GET", f"{FAKES}/_fake/sms?to={quote(number)}")[1]["messages"]
    check([m["id"] for m in listed] == [sent["id"]], f"SMS not listed: {listed}")
    http_json("PUT", f"{FAKES}/_fake/sms/fail", {"status": 503, "count": 1})
    http_json("POST", f"{FAKES}/sms/v1/send", {"to": number, "text": "smoke 2"}, expect=503)
    http_json("POST", f"{FAKES}/sms/v1/send", {"to": number, "text": "smoke 3"})
    http_json("POST", f"{FAKES}/sms/v1/send", {"to": "13800138000", "text": "x"}, expect=400)
    print("ok   SMS fake: send, list, failure on request, number check")


def _b64url_decode(text: str) -> bytes:
    return base64.urlsafe_b64decode(text + "=" * (-len(text) % 4))


def verify_rs256(token: str, jwks: dict[str, Any]) -> dict[str, Any]:
    """The claims of a JWT whose RS256 signature matches a key of the JWKS."""
    header_b64, claims_b64, signature_b64 = token.split(".")
    header = json.loads(_b64url_decode(header_b64))
    check(header.get("alg") == "RS256", f"unexpected JWT header {header}")
    keys = [k for k in jwks["keys"] if k.get("kid") == header.get("kid")]
    check(len(keys) == 1, f"no key {header.get('kid')} in the JWKS")
    n = int.from_bytes(_b64url_decode(keys[0]["n"]), "big")
    e = int.from_bytes(_b64url_decode(keys[0]["e"]), "big")
    size = (n.bit_length() + 7) // 8
    signature = int.from_bytes(_b64url_decode(signature_b64), "big")
    digest = hashlib.sha256(f"{header_b64}.{claims_b64}".encode()).digest()
    expected = SHA256_DIGEST_INFO + digest
    expected = b"\x00\x01" + b"\xff" * (size - len(expected) - 3) + b"\x00" + expected
    check(
        hmac.compare_digest(pow(signature, e, n).to_bytes(size, "big"), expected),
        "the ID token signature does not verify",
    )
    return json.loads(_b64url_decode(claims_b64))


def fake_authorize(provider: str, params: dict[str, str]) -> dict[str, str]:
    """The fragment of the redirect that the fake's web flow answers with."""
    conn = http.client.HTTPConnection("127.0.0.1", 8090, timeout=10)
    try:
        conn.request("GET", f"/oidc/{provider}/authorize?{urllib.parse.urlencode(params)}")
        resp = conn.getresponse()
        resp.read()
    finally:
        conn.close()
    check(resp.status == 302, f"{provider}: authorize answered {resp.status}")
    location = urllib.parse.urlsplit(resp.headers["Location"])
    return dict(urllib.parse.parse_qsl(location.fragment))


def check_oidc(suffix: str) -> None:
    for provider in ("google", "apple"):
        base = f"{FAKES}/oidc/{provider}"
        discovery = http_json("GET", f"{base}/.well-known/openid-configuration")[1]
        issuer = f"http://fakes:8090/oidc/{provider}"
        check(discovery.get("issuer") == issuer, f"{provider}: unexpected issuer {discovery}")
        jwks = http_json("GET", f"{base}/jwks")[1]
        nonce = secrets.token_urlsafe(16)
        request = {"sub": f"smoke-{suffix}", "aud": "org.usir.smoke", "nonce": nonce}
        token = http_json("POST", f"{FAKES}/_fake/oidc/{provider}/id_token", request)[1]
        claims = verify_rs256(token["id_token"], jwks)
        for name, value in {**request, "iss": issuer}.items():
            check(claims.get(name) == value, f"{provider}: claim {name} is {claims.get(name)!r}")
        check(claims["exp"] > time.time(), f"{provider}: the token has expired already")

        params = {
            "client_id": "org.usir.smoke",
            "redirect_uri": "org.usir.smoke:/callback",
            "response_type": "id_token",
            "nonce": nonce,
            "state": suffix,
        }
        fragment = fake_authorize(provider, params)
        check(fragment.get("state") == suffix, f"{provider}: state lost in {fragment}")
        check(verify_rs256(fragment["id_token"], jwks)["nonce"] == nonce, f"{provider}: nonce")
        # Apple's web flow asks for a code as well; the ID token then carries its c_hash.
        hybrid = {**params, "response_type": "code id_token", "response_mode": "fragment"}
        fragment = fake_authorize(provider, hybrid)
        code = fragment.get("code", "")
        digest = hashlib.sha256(code.encode()).digest()[:16]
        c_hash = base64.urlsafe_b64encode(digest).rstrip(b"=").decode()
        claims = verify_rs256(fragment.get("id_token", ""), jwks)
        check(
            bool(code) and claims.get("c_hash") == c_hash and claims.get("nonce") == nonce,
            f"{provider}: code id_token: {sorted(fragment)}, c_hash {claims.get('c_hash')!r}",
        )
        check(fragment.get("state") == suffix, f"{provider}: state lost in {sorted(fragment)}")
    print("ok   third-party login fakes: discovery, JWKS, ID tokens, web flow, code id_token")


# ---- 9. Email and SMS login on hs1 --------------------------------------------------


def solve_challenge(base_url: str, method: str) -> dict[str, str]:
    """A ChallengeAnswer: a challenge of the module, solved by the fakes' helper."""
    challenge = http_json("POST", f"{base_url}{AUTH}/challenge", {"v": 1, "method": method})[1]
    check(challenge.get("alg") == "argon2id", f"unexpected challenge: {challenge}")
    solved = http_json("POST", f"{FAKES}/_fake/pow", challenge["params"])[1]
    return {"challenge_id": challenge["challenge_id"], "solution": solved["solution"]}


def mail_code(address: str) -> str:
    """The code in the one email to the address, which is deleted afterwards."""

    def arrived() -> list[dict[str, Any]]:
        query = urllib.parse.quote(f'to:"{address}"')
        return http_json("GET", f"{MAILPIT}/api/v1/search?query={query}")[1]["messages"]

    messages = poll(arrived, 10, "the email with the code")
    check(len(messages) == 1, f"expected one email with a code, got {len(messages)}")
    sender = messages[0]["From"]["Address"]
    check(sender == CODE_SENDER, f"the code came from {sender}, not {CODE_SENDER}")
    text = http_json("GET", f"{MAILPIT}/api/v1/message/{messages[0]['ID']}")[1]["Text"]
    http_json("DELETE", f"{MAILPIT}/api/v1/messages", {"IDs": [messages[0]["ID"]]})
    codes = set(re.findall(r"\b[0-9]{6}\b", text))
    check(len(codes) == 1, f"the email carries {len(codes)} different 6-digit codes, not one")
    return codes.pop()


def sms_code(number: str) -> str:
    """The code in the one SMS to the number at the stand-in (kept there until a restart)."""

    def arrived() -> list[dict[str, Any]]:
        return http_json("GET", f"{FAKES}/_fake/sms?to={quote(number)}")[1]["messages"]

    messages = poll(arrived, 10, "the SMS with the code")
    check(len(messages) == 1, f"expected one SMS with a code, got {len(messages)}")
    # Digits next to Chinese text have no word boundary, so no \b here.
    codes = set(re.findall(r"(?<![0-9])[0-9]{6}(?![0-9])", messages[0]["text"]))
    check(len(codes) == 1, f"the SMS carries {len(codes)} different 6-digit codes, not one")
    return codes.pop()


def check_code_login(method: str, address: str, code_for: Callable[[str], str]) -> None:
    """A new account on hs1 with a code sent to the address: email or phone."""
    anon = Client(HS1)
    status, started = http_json(
        "POST",
        f"{HS1}{AUTH}/{method}/start",
        {"v": 1, "address": address, "challenge": solve_challenge(HS1, method)},
        expect=None,
    )
    if status == 429:
        # The SMS to one country within an hour and all of a day are limited. The first
        # are counted in memory, so a restart of hs1 resets them; the budget of the day is
        # in the database (server/deploy/dev/README.md).
        raise SmokeError(
            f"hs1 sends no more codes by {method} for now: restart it with `docker compose -p usir-dev "
            f"restart hs1` and run the smoke test again; the limits are in server/deploy/dev/README.md ({started})"
        )
    check(status == 200, f"{method}/start: expected 200, got {status}: {started}")
    code = code_for(address)

    session_id = started["session_id"]
    wrong = f"{(int(code) + 1) % 1_000_000:06d}"
    refused = anon.request(
        "POST",
        f"{AUTH}/{method}/verify",
        {"v": 1, "session_id": session_id, "code": wrong},
        expect=400,
    )
    check(
        refused.get("errcode") == "USIR_AUTH_CODE_INVALID" and refused.get("attempts_left") == 4,
        f"a wrong code should leave 4 of 5 attempts: {refused}",
    )
    body = {"v": 1, "session_id": session_id, "code": code}
    status, issued = http_json("POST", f"{HS1}{AUTH}/{method}/verify", body, expect=None)
    if status == 429:
        raise SmokeError(
            "hs1 refused to register another account from this client address: restart it with "
            f"`docker compose -p usir-dev restart hs1` and run the smoke test again ({issued})"
        )
    check(status == 200, f"{method}/verify: expected 200, got {status}: {issued}")
    flags = {key: issued.get(key) for key in ("new_account", "takeover_required")}
    check(flags == {"new_account": True, "takeover_required": False}, f"not a new account: {flags}")
    session = anon.request(
        "POST",
        "/_matrix/client/v3/login",
        {"type": "m.login.token", "token": issued["login_token"], "device_id": issued["device_id"]},
    )
    expected = (issued["user_id"], issued["device_id"])
    got = (session["user_id"], session["device_id"])
    check(got == expected, f"logged in as {got}, expected {expected}")
    anon.token = session["access_token"]
    whoami = anon.request("GET", "/_matrix/client/v3/account/whoami")
    check(whoami.get("user_id") == issued["user_id"], f"whoami mismatch: {whoami}")


def check_email_login(suffix: str) -> None:
    check_code_login("email", f"smoke-{suffix}@usir.test", mail_code)
    print("ok   hs1.usir.test: email code via Mailpit, wrong code refused, new account logged in")


def check_phone_login() -> None:
    # A mainland mobile number, new each run (the module sends one SMS a minute to
    # a number); the SMS goes only to the stand-in.
    number = "+86138" + "".join(secrets.choice("0123456789") for _ in range(8))
    check_code_login("phone", number, sms_code)
    print("ok   hs1.usir.test: SMS code via the fakes, wrong code refused, new account logged in")


# ---- 10. The back end on hs1 --------------------------------------------------------


def admin_request(
    method: str,
    body: Any = None,
    cookie: str | None = None,
    origin: str | None = None,
    path: str = ADMIN_SESSION,
) -> tuple[int, Any, list[str]]:
    """A call to hs1's admin API: status, answer and Set-Cookie headers."""
    data = None if body is None else json.dumps(body).encode()
    req = urllib.request.Request(HS1 + path, data=data, method=method)
    if data is not None:
        req.add_header("Content-Type", "application/json")
    if cookie is not None:
        req.add_header("Cookie", f"{ADMIN_COOKIE}={cookie}")
    if origin is not None:
        req.add_header("Origin", origin)
    try:
        with _OPENER.open(req, timeout=30) as resp:
            status, raw, cookies = resp.status, resp.read(), resp.headers.get_all("Set-Cookie")
    except urllib.error.HTTPError as err:
        status, raw, cookies = err.code, err.read(), err.headers.get_all("Set-Cookie")
    return status, json.loads(raw) if raw else {}, cookies or []


def admin_link() -> str:
    """A one-time login link from the back end's command line on hs1."""
    env_sh = ROOT / "tools" / "dev" / "env.sh"
    command = [str(env_sh), "admin", "hs1", "link", "--name", "smoke"]
    done = subprocess.run(command, capture_output=True, text=True, timeout=120, check=False)
    lines = [line for line in done.stdout.splitlines() if "#link=" in line]
    check(
        done.returncode == 0 and len(lines) == 1,
        f"`tools/dev/env.sh admin hs1 link` failed ({done.returncode}): {done.stderr.strip()}",
    )
    return lines[0].strip()


def check_blocked_server(tls: ssl.SSLContext, cookie: str, local: Client, remote: Client) -> None:
    """hs1's ingress refuses a server for as long as it is on hs1's block list."""
    # Nobody's name. Blocking hs2 would make hs1's users leave the rooms they share with
    # it, also those of whoever works with this environment; WP10's
    # tests/e2e/wp10/server_blocking.py does that.
    name = "blocked.usir.test"
    entry = f"/_usir/admin/v1/blocked_servers/{name}"

    def asks() -> tuple[int, Any]:
        header = f'X-Matrix origin="{name}",key="ed25519:smoke",sig="AAAA"'
        path = "/_matrix/federation/v1/version"
        status, body = ingress_get(
            tls, INGRESS["hs1.usir.test"], "hs1.usir.test", path, {"Authorization": header}
        )
        return status, body.get("errcode") if isinstance(body, dict) else body

    unsigned = (401, "M_UNAUTHORIZED")
    check(asks() == unsigned, f"a request nobody signed should reach Synapse: {asks()}")
    try:
        status, answer, _ = admin_request("PUT", {"v": 1}, cookie, path=entry)
        check(status == 200, f"blocking {name}: {status} {answer}")
        check(
            asks() == (403, "USIR_GOVERNANCE_SERVER_BLOCKED"),
            f"a blocked server is not refused at hs1's ingress: {asks()}",
        )
        # A signed request of hs2, through the same ingress.
        remote.request("GET", f"/_matrix/client/v3/profile/{quote(local.user_id)}")
    finally:
        status, answer, _ = admin_request("DELETE", cookie=cookie, path=entry)
    check(status == 200, f"unblocking {name}: {status} {answer}")
    check(asks() == unsigned, f"an unblocked server is still refused: {asks()}")
    print("ok   hs1.usir.test: a server on the block list refused at the ingress, hs2 not")


def check_admin_session(tls: ssl.SSLContext, local: Client, remote: Client) -> None:
    link = admin_link()
    base, _, token = link.partition("#link=")
    check(base == f"{HS1}/admin/", f"the login link points at {base}, not {HS1}/admin/")
    body = {"v": 1, "link_token": token}

    status, refused, _ = admin_request("POST", body, origin="https://elsewhere.example")
    check(
        (status, refused.get("errcode")) == (403, "M_FORBIDDEN"),
        f"a login from another origin was not refused: {status} {refused}",
    )
    status, answer, cookies = admin_request("POST", body)
    check(status == 200, f"exchanging the login link: {status} {answer}")
    session = [c for c in cookies if c.startswith(ADMIN_COOKIE + "=")]
    check(len(session) == 1, f"expected one {ADMIN_COOKIE} cookie, got {len(session)}")
    value, *attributes = (part.strip() for part in session[0].split(";"))
    flags = {a.split("=", 1)[0].lower(): a.split("=", 1)[-1] for a in attributes}
    expected = {"path": "/_usir/admin/", "max-age": "28800", "samesite": "strict"}
    check(
        all(flags.get(k, "").lower() == v for k, v in expected.items())
        and {"secure", "httponly"} <= flags.keys(),
        f"the session cookie lacks the contract's attributes: {sorted(flags)}",
    )
    cookie = value.split("=", 1)[1]

    status, again, _ = admin_request("POST", body)
    check(
        (status, again.get("errcode")) == (401, "USIR_ADMIN_SESSION_INVALID"),
        f"a used login link was accepted again: {status} {again}",
    )
    status, who, _ = admin_request("GET", cookie=cookie)
    check(
        status == 200 and who.get("actor") == "smoke",
        f"the session is not the link's: {status} {who}",
    )
    check_blocked_server(tls, cookie, local, remote)
    status, _, cleared = admin_request("DELETE", cookie=cookie)
    check(status == 200, f"logging out: {status}")
    check(any("max-age=0" in c.lower() for c in cleared), "logging out did not clear the cookie")
    status, gone, _ = admin_request("GET", cookie=cookie)
    check(
        (status, gone.get("errcode")) == (401, "USIR_ADMIN_SESSION_INVALID"),
        f"the session still works after logging out: {status} {gone}",
    )
    print("ok   hs1.usir.test: back end login link, session cookie, other origins refused, logout")


# What usir_synapse.governance.console sends with every page (docs/adr/0007).
ADMIN_PAGE_HEADERS = {
    "x-content-type-options": "nosniff",
    "x-frame-options": "DENY",
    "referrer-policy": "no-referrer",
    "cross-origin-opener-policy": "same-origin",
    "cross-origin-resource-policy": "same-origin",
}
ADMIN_PAGE_CSP = ("default-src 'none'", "script-src 'self'", "frame-ancestors 'none'")


def check_admin_pages(tls: ssl.SSLContext) -> None:
    for server_name, port in INGRESS.items():
        where = f"{server_name}/admin/"
        status, headers, body = ingress_page(tls, port, server_name, "/admin/")
        check(
            status == 200 and headers.get("content-type", "").startswith("text/html"),
            f"{where}: {status} {headers.get('content-type')}; is the admin-ui volume empty?",
        )
        csp = headers.get("content-security-policy", "")
        missing = [part for part in ADMIN_PAGE_CSP if part not in csp]
        check(not missing, f"{where}: Content-Security-Policy lacks {missing}: {csp!r}")
        # governance.directory_console_url: the pages may call the directory's admin API
        # at the address the browser reaches, and nothing else besides their own origin.
        connect = re.search(r"(?:^|;)\s*connect-src ([^;]*)", csp)
        check(
            connect is not None and connect.group(1).split() == ["'self'", DIRECTORY],
            f"{where}: connect-src is not 'self' {DIRECTORY}: {csp!r}",
        )
        wrong = {k: headers.get(k) for k, v in ADMIN_PAGE_HEADERS.items() if headers.get(k) != v}
        check(not wrong, f"{where}: unexpected security headers {wrong}")
        check(
            headers.get("cache-control") == "no-store",
            f"{where}: index.html may be cached: {headers.get('cache-control')}",
        )
        assets = re.findall(rb'(?:src|href)="(/admin/assets/[^"]+)"', body)
        check(bool(assets), f"{where}: the page names no file below /admin/assets/")
        status, headers, _ = ingress_page(tls, port, server_name, assets[0].decode())
        check(
            status == 200 and "immutable" in headers.get("cache-control", ""),
            f"{server_name}{assets[0].decode()}: {status} {headers.get('cache-control')}",
        )
        status, headers, _ = ingress_page(tls, port, server_name, "/admin")
        check(
            status == 308 and headers.get("location") == "/admin/",
            f"{server_name}/admin: {status} to {headers.get('location')}, not 308 to /admin/",
        )
    print(
        "ok   ingress: the back end's pages at /admin/ on both servers, security headers,"
        " connect-src allows the directory"
    )


# ---- 11. The community directory ---------------------------------------------------


def check_directory(accounts: dict[str, Client], suffix: str) -> None:
    status, health = http_json("GET", f"{DIRECTORY}/health", expect=None)
    check(status == 200, f"the directory's /health: {status} {health}")
    for server_name, account in accounts.items():
        anon = Client(account.base_url)
        offered = anon.request("GET", SERVER_INFO).get("directory")
        check(offered is True, f"{server_name}: server_info.directory is {offered!r}")
        version = anon.request("GET", "/_usir/public/v1/version")
        check(
            "listing" in version.get("features", []),
            f"{server_name}: /version lacks the listing feature: {version}",
        )
    (_, first), (_, second) = accounts.items()
    categories = first.request("GET", "/_usir/client/v1/directory/categories")
    entries = categories.get("categories")
    check(
        categories.get("v") == 1
        and isinstance(categories.get("version"), int)
        and isinstance(entries, list)
        and len(entries) > 0
        and all({"zh-Hans", "en"} <= set(entry.get("names", {})) for entry in entries),
        f"directory categories through {first.user_id}'s server: {categories}",
    )
    found = second.request(
        "POST", "/_usir/client/v1/directory/search", {"v": 1, "q": f"smoke {suffix}"}
    )
    check(
        found == {"v": 1, "items": []},
        f"a search for nothing through {second.user_id}'s server: {found}",
    )
    print("ok   directory: healthy, offered by both servers, categories and search via modules")


def run(local_dir: Path, wait_s: float) -> None:
    for base_url in (HS1, HS2):
        wait_until_healthy(base_url, wait_s)
    suffix = secrets.token_hex(4)
    alice, bob = check_homeserver(HS1, ("alice", "bob"), suffix)
    carol, _ = check_homeserver(HS2, ("carol", "dave"), suffix)
    room = check_baseline_and_dm(alice, bob)
    check_push(alice, bob, room, suffix)
    check_federation(alice, carol)

    ca = local_dir / "ca.crt"
    check(ca.is_file(), f"{ca} is missing; start the environment with tools/dev/env.sh up")
    tls = ssl.create_default_context(cafile=str(ca))
    check_ingress(tls)
    secret_file = local_dir / "turn_secret"
    check(secret_file.is_file(), f"{secret_file} is missing; tools/dev/env.sh up makes it")
    check_turn(secret_file.read_text().strip())
    check_relay({"hs1.usir.test": alice, "hs2.usir.test": carol})
    check_mail(suffix)
    check_sms()
    check_oidc(suffix)
    check_email_login(suffix)
    check_phone_login()
    check_admin_session(tls, alice, carol)
    check_admin_pages(tls)
    check_directory({"hs1.usir.test": alice, "hs2.usir.test": carol}, suffix)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument(
        "--local-dir",
        type=Path,
        default=ROOT / "server" / "deploy" / "dev" / ".local",
        help="where tools/dev/env.sh keeps the ingress CA and the TURN secret",
    )
    parser.add_argument("--wait", type=float, default=60, help="seconds to wait for /health")
    args = parser.parse_args()
    try:
        run(args.local_dir, args.wait)
    except SmokeError as err:
        print(f"FAIL {err}", file=sys.stderr)
        return 1
    print("smoke test passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
