#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Verification 03: can a computer on a mainland China network use the server?

The requirement (verification table): measure whether registering, sending and
receiving messages and direct connections work on the main networks in mainland China;
if they do not, tell mainland users so and promise nothing. The first data for G1:
whether the server can be reached, how slow it is, and whether the relay can be
reached. The measurement app of WP9 does the same on phones; this script is for a
computer on the network under test (broadband, or tethered to a phone on 4G or 5G),
with nothing but Python 3.10 or later. docs/verification/03-mainland-connectivity.md
has the method and the tables.

``run`` measures, round after round, ``--gap`` seconds apart, each step on its own so
that a failure shows where it happens:

- ``dns``: the server's name resolves (and to which families of addresses);
- ``tcp`` and ``tls`` for IPv4 and for IPv6 when the name has such addresses: the
  connection to port 443 and the TLS handshake with the system's certificates;
- ``versions`` and ``server_info``: two HTTPS requests on that connection, the Matrix
  client API and the module's;
- ``stun_udp`` and ``stun_tcp``: an address request (STUN binding) to the relay, which
  needs no account, and ``stun_tcp_443`` the same on the port of the web, which more
  networks let out (not with ``--relay``);

With ``--register``, the round starts by registering a new key identity the way the
app does (a puzzle, a signed challenge, a token login; ``--invite`` when the server
asks for an invite code, as a self-hosted server does by default): ``register`` is the
time of the requests, without the time this computer took for the puzzle. This needs
PyNaCl (``pip install pynacl``; in mainland China a mirror such as
``-i https://pypi.tuna.tsinghua.edu.cn/simple``). The first account of the run, or the
one of ``--token`` (the access token of a test account), is then used for

- ``turn_<transport>``: a relay allocation over every address the server hands out
  (UDP and TCP on 3478, TCP on 443), with the module's credentials;
- ``message``: a message sent to a room of the test account, until it comes back in a
  sync on another connection;
- with ``--long-poll``, ``long_poll``: a sync that waits 25 s for new events on an
  idle connection, which some networks cut.

Every step writes one JSON line to ``--out``: the network's label (``--label``, for
example ``电信-宽带-上海``), the round, the step, whether it worked, how long it took in
milliseconds, and when it failed, the kind of failure (``timeout``, ``refused``,
``reset``, ``tls``, ``certificate``, ``http_<status>``, ...). Nothing it writes holds an
IP address: neither the computer's (which the relay's answer contains) nor the
server's, nor the token.

``report`` reads the lines of any number of runs and prints, per network and step, the
attempts, the share that worked, the median and the 90th percentile of the time, and
the kinds of failure; ``--json`` writes the same for the report. It also takes the files
of the measurement app, which has steps of its own for the messages on the phone, for
notices and for direct connections, and says which phones they come from. Direct
connections (verification 02) have a table of their own: how many went straight from
phone to phone and how many came up within three seconds, also for all pairs of phones in
mainland China together.

Usage::

    python3 tests/e2e/wp1/mainland_probe.py run --server https://test.example.org \\
        --label 电信-宽带-上海 --rounds 10 --gap 30 --out shanghai.jsonl
    python3 tests/e2e/wp1/mainland_probe.py run --server https://test.example.org \\
        --label 移动-4G-北京 --register --invite <邀请码> --long-poll --out beijing.jsonl
    python3 tests/e2e/wp1/mainland_probe.py report shanghai.jsonl beijing.jsonl

    # Against the development environment (its own CA, the names resolve to 127.0.0.1):
    python3 tests/e2e/wp1/mainland_probe.py run --server https://hs1.usir.test \\
        --connect 127.0.0.1:8443 --relay 127.0.0.1:3478 \\
        --ca server/deploy/dev/.local/ca.crt --label dev --rounds 2 --gap 1
"""

from __future__ import annotations

import argparse
import base64
import errno
import hashlib
import hmac
import http.client
import json
import math
import secrets
import socket
import ssl
import statistics
import struct
import sys
import time
import urllib.parse
from collections.abc import Callable, Iterable
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

TIMEOUT_S = 10.0
LONG_POLL_MS = 25_000
MESSAGE_WAIT_S = 30.0
USER_AGENT = "usir-mainland-probe/1"

# STUN and TURN (RFC 8489, RFC 8656): just what an address request and an allocation need.
MAGIC = 0x2112A442
BINDING, ALLOCATE, REFRESH = 0x0001, 0x0003, 0x0004
SUCCESS = 0x0100
USERNAME, MESSAGE_INTEGRITY, ERROR_CODE = 0x0006, 0x0008, 0x0009
REALM, NONCE, LIFETIME, REQUESTED_TRANSPORT = 0x0014, 0x0015, 0x000D, 0x0019
XOR_MAPPED_ADDRESS, XOR_RELAYED_ADDRESS = 0x0020, 0x0016
UDP_PROTOCOL = 17


# -- recording -------------------------------------------------------------------------


class Recorder:
    def __init__(self, out: Path | None, label: str) -> None:
        self._file = out.open("a", encoding="utf-8") if out else None
        self.label = label

    def __call__(self, round_: int, step: str, ok: bool, ms: float | None, **extra: Any) -> None:
        entry = {
            "label": self.label,
            "round": round_,
            "step": step,
            "ok": ok,
            "ms": None if ms is None else round(ms, 1),
            "ts": int(time.time() * 1000),
            **extra,
        }
        line = json.dumps(entry, ensure_ascii=False)
        print(line, flush=True)
        if self._file:
            self._file.write(line + "\n")
            self._file.flush()


def failure(error: BaseException) -> str:
    """The kind of failure, without the addresses that error messages may carry."""
    if isinstance(error, ssl.SSLCertVerificationError):
        return "certificate"
    if isinstance(error, ssl.SSLError):
        return "tls"
    if isinstance(error, socket.gaierror):
        return "dns"
    if isinstance(error, TimeoutError):
        return "timeout"
    if isinstance(error, ConnectionRefusedError):
        return "refused"
    if isinstance(error, ConnectionResetError | BrokenPipeError):
        return "reset"
    if isinstance(error, ConnectionError | http.client.RemoteDisconnected):
        return "closed"
    if isinstance(error, HttpError):
        return f"http_{error.status}"
    if isinstance(error, OSError) and error.errno in (errno.ENETUNREACH, errno.EHOSTUNREACH):
        return "unreachable"
    return type(error).__name__


class HttpError(Exception):
    def __init__(self, status: int) -> None:
        super().__init__(f"HTTP {status}")
        self.status = status


def timed(record: Recorder, round_: int, step: str, action: Callable[[], Any], **extra: Any) -> Any:
    """Run ``action`` and record it; its result, or None when it failed."""
    started = time.perf_counter()
    try:
        result = action()
    except Exception as e:  # every failure is a data point
        record(
            round_, step, False, (time.perf_counter() - started) * 1000, error=failure(e), **extra
        )
        return None
    record(round_, step, True, (time.perf_counter() - started) * 1000, **extra)
    return result


# -- HTTPS ---------------------------------------------------------------------------


@dataclass
class Target:
    host: str
    port: int
    #: --connect: where to connect instead of what the name resolves to.
    connect: tuple[str, int] | None
    context: ssl.SSLContext


def tls_context(ca: Path | None) -> ssl.SSLContext:
    context = ssl.create_default_context(cafile=str(ca) if ca else None)
    context.minimum_version = ssl.TLSVersion.TLSv1_2
    return context


def families(target: Target) -> dict[str, list[tuple[str, int]]]:
    """The addresses to connect to, by family."""
    if target.connect is not None:
        host, port = target.connect
        family = "ipv6" if ":" in host else "ipv4"
        return {family: [(host, port)]}
    found: dict[str, list[tuple[str, int]]] = {}
    for family, _, _, _, address in socket.getaddrinfo(
        target.host, target.port, type=socket.SOCK_STREAM
    ):
        name = "ipv6" if family == socket.AF_INET6 else "ipv4"
        found.setdefault(name, []).append((address[0], address[1]))
    if not found:
        raise socket.gaierror("no addresses")
    return found


class Connection(http.client.HTTPSConnection):
    """An HTTPS connection over a TLS socket made beforehand, so each step is timed."""

    def __init__(self, target: Target, sock: ssl.SSLSocket) -> None:
        super().__init__(target.host, target.port, timeout=TIMEOUT_S, context=target.context)
        self.sock = sock

    def connect(self) -> None:  # the socket is there already
        if self.sock is None:
            raise ConnectionError("the connection was closed")

    def call(self, method: str, path: str, body: Any = None, token: str | None = None) -> Any:
        headers = {"User-Agent": USER_AGENT, "Accept": "application/json"}
        data = None
        if body is not None:
            data = json.dumps(body).encode()
            headers["Content-Type"] = "application/json"
        if token:
            headers["Authorization"] = f"Bearer {token}"
        self.request(method, path, body=data, headers=headers)
        response = self.getresponse()
        payload = response.read()
        if response.status >= 400:
            raise HttpError(response.status)
        return json.loads(payload) if payload else {}


def open_tcp(address: tuple[str, int]) -> socket.socket:
    return socket.create_connection(address, timeout=TIMEOUT_S)


def open_tls(target: Target, sock: socket.socket) -> ssl.SSLSocket:
    return target.context.wrap_socket(sock, server_hostname=target.host)


def connection(target: Target) -> Connection:
    """A fresh connection, without timing (for the steps after the first)."""
    address = next(iter(families(target).values()))[0]
    return Connection(target, open_tls(target, open_tcp(address)))


# -- STUN and TURN -------------------------------------------------------------------


@dataclass
class Message:
    kind: int
    attributes: dict[int, bytes] = field(default_factory=dict)

    @property
    def error(self) -> int | None:
        value = self.attributes.get(ERROR_CODE)
        return None if value is None or len(value) < 4 else value[2] * 100 + value[3]


def _attribute(kind: int, value: bytes) -> bytes:
    return struct.pack("!HH", kind, len(value)) + value + b"\0" * (-len(value) % 4)


def encode(method: int, attributes: list[tuple[int, bytes]], key: bytes | None) -> bytes:
    """A request; with ``key`` (long-term credentials) it ends with MESSAGE-INTEGRITY."""
    txid = secrets.token_bytes(12)
    body = b"".join(_attribute(kind, value) for kind, value in attributes)
    if key is None:
        return struct.pack("!HHI", method, len(body), MAGIC) + txid + body
    header = struct.pack("!HHI", method, len(body) + 24, MAGIC) + txid
    digest = hmac.new(key, header + body, hashlib.sha1).digest()
    return header + body + _attribute(MESSAGE_INTEGRITY, digest)


def decode(data: bytes) -> Message:
    kind, length, magic = struct.unpack("!HHI", data[:8])
    if magic != MAGIC or len(data) < 20 + length:
        raise ValueError("not a STUN message")
    attributes: dict[int, bytes] = {}
    offset = 20
    while offset + 4 <= 20 + length:
        attr, size = struct.unpack("!HH", data[offset : offset + 4])
        attributes.setdefault(attr, data[offset + 4 : offset + 4 + size])
        offset += 4 + size + (-size % 4)
    return Message(kind, attributes)


class StunLink:
    """STUN messages over UDP (three tries), TCP, or TLS over TCP."""

    def __init__(self, transport: str, address: tuple[str, int], tls: Target | None) -> None:
        self.transport = transport
        if transport == "udp":
            family = socket.AF_INET6 if ":" in address[0] else socket.AF_INET
            self.sock: socket.socket = socket.socket(family, socket.SOCK_DGRAM)
            self.sock.settimeout(2.0)
            self.sock.connect(address)
        else:
            self.sock = open_tcp(address)
            if tls is not None:
                self.sock = tls.context.wrap_socket(self.sock, server_hostname=tls.host)

    def _read(self, size: int) -> bytes:
        data = b""
        while len(data) < size:
            chunk = self.sock.recv(size - len(data))
            if not chunk:
                raise ConnectionError("the relay closed the connection")
            data += chunk
        return data

    def receive(self) -> Message:
        if self.transport == "udp":
            return decode(self.sock.recv(65535))
        header = self._read(20)
        return decode(header + self._read(struct.unpack("!H", header[2:4])[0]))

    def exchange(self, data: bytes) -> Message:
        if self.transport != "udp":
            self.sock.sendall(data)
            return self.receive()
        for _ in range(3):
            self.sock.send(data)
            try:
                return self.receive()
            except TimeoutError:
                continue
        raise TimeoutError("no answer over UDP")

    def close(self) -> None:
        self.sock.close()


#: The steps that ask the relay for an address: over what, and where.
Relays = dict[str, tuple[str, tuple[str, int]]]


def stun_binding(transport: str, address: tuple[str, int]) -> None:
    link = StunLink(transport, address, None)
    try:
        answer = link.exchange(encode(BINDING, [], None))
        # The answer holds this computer's public address: checked, never recorded.
        if answer.kind != BINDING | SUCCESS or XOR_MAPPED_ADDRESS not in answer.attributes:
            raise ValueError("no address in the answer")
    finally:
        link.close()


def parse_turn_uri(uri: str) -> tuple[str, str, int, str]:
    """``(scheme, host, port, transport)`` of ``turn[s]:host[:port][?transport=...]``."""
    scheme, _, rest = uri.partition(":")
    if scheme not in ("turn", "turns"):
        raise ValueError("not a TURN URI")
    hostport, _, query = rest.partition("?")
    default = "udp" if scheme == "turn" else "tcp"
    transport = urllib.parse.parse_qs(query).get("transport", [default])[0]
    host, port = parse_hostport(hostport, 5349 if scheme == "turns" else 3478)
    return scheme, host, port, transport


def turn_step(uri: str) -> str:
    """The name of the step: ``turn_udp_3478``, ``turn_tcp_3478``, ``turns_tcp_443``..."""
    scheme, _, port, transport = parse_turn_uri(uri)
    return f"{scheme}_{transport}_{port}"


def turn_allocate(uri: str, username: str, password: str, target: Target) -> None:
    scheme, host, port, transport = parse_turn_uri(uri)
    tls = Target(host, port, None, target.context) if scheme == "turns" else None
    # --connect stands in for the names of the server, the relay's included.
    address = (target.connect[0], port) if target.connect else (host, port)
    link = StunLink("udp" if transport == "udp" and tls is None else "tcp", address, tls)
    want = [(REQUESTED_TRANSPORT, struct.pack("!B3x", UDP_PROTOCOL))]
    try:
        first = link.exchange(encode(ALLOCATE, want, None))
        realm, nonce = first.attributes.get(REALM, b""), first.attributes.get(NONCE, b"")
        if first.error != 401 or not nonce:
            raise ValueError(f"the relay did not ask for credentials ({first.error})")
        key = hashlib.md5(f"{username}:{realm.decode()}:{password}".encode()).digest()  # noqa: S324
        auth = [(USERNAME, username.encode()), (REALM, realm), (NONCE, nonce)]
        answer = link.exchange(encode(ALLOCATE, [*want, *auth], key))
        if answer.kind != ALLOCATE | SUCCESS or XOR_RELAYED_ADDRESS not in answer.attributes:
            raise ValueError(f"the relay refused the allocation ({answer.error})")
        link.exchange(encode(REFRESH, [(LIFETIME, struct.pack("!I", 0)), *auth], key))
    finally:
        link.close()


# -- registering a key identity -------------------------------------------------------

POW_LABEL = b"usir:pow:v1"


def b64url(data: bytes) -> str:
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode()


def b64url_decode(text: str) -> bytes:
    return base64.urlsafe_b64decode(text + "=" * (-len(text) % 4))


def leading_zero_bits(data: bytes) -> int:
    value = int.from_bytes(data, "big")
    return len(data) * 8 - value.bit_length()


def solve(params: dict[str, Any]) -> str:
    """The answer to a puzzle (client-auth.yaml, schema Challenge), counting up."""
    import nacl.pwhash

    salt = b64url_decode(params["salt"])
    for counter in range(1 << 24):
        solution = counter.to_bytes(8, "big")
        digest = nacl.pwhash.argon2id.kdf(
            32,
            POW_LABEL + solution,
            salt,
            opslimit=int(params["iterations"]),
            memlimit=int(params["memory_kib"]) * 1024,
        )
        if leading_zero_bits(digest) >= int(params["difficulty"]):
            return b64url(solution)
    raise RuntimeError("no solution found")


def register(conn: Connection, server_name: str, invite: str | None) -> tuple[str, float]:
    """A new key identity and its access token; and the seconds the puzzle took here."""
    import nacl.signing

    auth = "/_usir/client/v1/auth"
    puzzle = conn.call("POST", f"{auth}/challenge", {"v": 1, "method": "key"})
    started = time.perf_counter()
    solution = solve(puzzle["params"])
    solving = time.perf_counter() - started
    challenge = conn.call("POST", f"{auth}/key/challenge", {"v": 1})["challenge"]
    key = nacl.signing.SigningKey.generate()
    unsigned = {
        "v": 1,
        "ctx": "usir:key-login:v1",
        "server_name": server_name,
        "challenge": challenge,
        "ts": int(time.time() * 1000),
    }
    # Canonical JSON (contracts/formats/signing.md): for these ASCII strings and integers
    # it is the sorted, compact form.
    message = json.dumps(unsigned, sort_keys=True, separators=(",", ":")).encode()
    body: dict[str, Any] = {
        "v": 1,
        "public_key": b64url(bytes(key.verify_key)),
        "signature": {**unsigned, "sig": b64url(key.sign(message).signature)},
        "challenge": {"challenge_id": puzzle["challenge_id"], "solution": solution},
    }
    if invite:
        body["invite_code"] = invite
    result = conn.call("POST", f"{auth}/key/verify", body)
    login = conn.call(
        "POST",
        "/_matrix/client/v3/login",
        {"type": "m.login.token", "token": result["login_token"], "device_id": result["device_id"]},
    )
    return str(login["access_token"]), solving


# -- one round -----------------------------------------------------------------------


@dataclass
class Account:
    token: str
    room_id: str | None = None
    since: str | None = None
    sent: int = 0


def http_steps(record: Recorder, round_: int, target: Target) -> None:
    if target.connect is not None:  # nothing resolved, nothing to measure
        found = families(target)
        record(round_, "dns", True, None, skipped="connect")
    else:
        found = timed(record, round_, "dns", lambda: families(target))
        if found is None:
            return
    record(round_, "dns_families", True, None, families=sorted(found))
    for family, addresses in sorted(found.items()):
        sock = timed(record, round_, "tcp", lambda a=addresses[0]: open_tcp(a), family=family)
        if sock is None:
            continue
        tls_sock = timed(record, round_, "tls", lambda s=sock: open_tls(target, s), family=family)
        if tls_sock is None:
            sock.close()
            continue
        conn = Connection(target, tls_sock)
        try:
            for step, path in (
                ("versions", "/_matrix/client/versions"),
                ("server_info", "/_usir/client/v1/server_info"),
            ):
                fetched = timed(
                    record, round_, step, lambda c=conn, p=path: c.call("GET", p), family=family
                )
                if fetched is None:
                    break
        finally:
            conn.close()


def relay_steps(record: Recorder, round_: int, relays: Relays) -> None:
    for step, (transport, address) in relays.items():
        timed(record, round_, step, lambda t=transport, a=address: stun_binding(t, a))


def register_step(record: Recorder, round_: int, target: Target, invite: str | None) -> str | None:
    """Register a new key identity; its access token, or None when that failed."""
    conn = connection(target)
    try:
        server_name = conn.call("GET", "/_usir/client/v1/server_info")["server_name"]
        started = time.perf_counter()
        try:
            token, solving = register(conn, server_name, invite)
        except Exception as e:  # every failure is a data point
            took = (time.perf_counter() - started) * 1000
            record(round_, "register", False, took, error=failure(e))
            return None
        took = (time.perf_counter() - started - solving) * 1000
        record(round_, "register", True, took, solve_ms=round(solving * 1000))
        return token
    finally:
        conn.close()


def account_steps(
    record: Recorder, round_: int, target: Target, account: Account, long_poll: bool
) -> None:
    conn = connection(target)
    try:
        creds = timed(
            record,
            round_,
            "relay_credentials",
            lambda: conn.call("GET", "/_usir/client/v1/relay/credentials", token=account.token),
        )
        for uri in (creds or {}).get("uris", []):
            timed(
                record,
                round_,
                turn_step(uri),
                lambda u=uri: turn_allocate(u, creds["username"], creds["password"], target),
            )
        prepare(conn, account)
        sync = connection(target)  # the app keeps one open for its syncs
        try:
            sync.sock.settimeout(LONG_POLL_MS / 1000 + TIMEOUT_S)  # type: ignore[union-attr]
            timed(record, round_, "message", lambda: message_round_trip(conn, sync, account))
            if long_poll:
                timed(record, round_, "long_poll", lambda: long_poll_sync(sync, account))
        finally:
            sync.close()
    finally:
        conn.close()


def prepare(conn: Connection, account: Account) -> None:
    """Once: a room of the test account to send to, and where its syncs stand."""
    if account.room_id is None:
        room = conn.call(
            "POST",
            "/_matrix/client/v3/createRoom",
            {"preset": "private_chat", "name": "usir-mainland-probe"},
            token=account.token,
        )
        account.room_id = room["room_id"]
    if account.since is None:
        account.since = conn.call("GET", sync_path(None, 0), token=account.token)["next_batch"]


def message_round_trip(conn: Connection, sync: Connection, account: Account) -> None:
    """Send a message on one connection; return once a sync on the other has it."""
    assert account.room_id is not None
    account.sent += 1
    marker = f"probe-{secrets.token_hex(8)}"
    room = urllib.parse.quote(account.room_id, safe="")
    txn = f"{int(time.time() * 1000)}-{account.sent}"
    conn.call(
        "PUT",
        f"/_matrix/client/v3/rooms/{room}/send/m.room.message/{txn}",
        {"msgtype": "m.notice", "body": marker},
        token=account.token,
    )
    deadline = time.monotonic() + MESSAGE_WAIT_S
    while time.monotonic() < deadline:
        answer = sync.call("GET", sync_path(account.since, 10_000), token=account.token)
        account.since = answer["next_batch"]
        if marker in json.dumps(answer.get("rooms", {})):
            return
    raise TimeoutError("the message did not come back")


def long_poll_sync(sync: Connection, account: Account) -> None:
    """A sync with nothing new waits LONG_POLL_MS on the connection, which some networks
    cut while it is idle; an answer of any kind means the connection held."""
    account.since = sync.call("GET", sync_path(account.since, LONG_POLL_MS), token=account.token)[
        "next_batch"
    ]


def sync_path(since: str | None, timeout_ms: int) -> str:
    # Only the probe's room matters: no presence, no account data, little state.
    sync_filter = json.dumps(
        {
            "presence": {"types": []},
            "account_data": {"types": []},
            "room": {"state": {"lazy_load_members": True}, "timeline": {"limit": 10}},
        },
        separators=(",", ":"),
    )
    query = {"timeout": str(timeout_ms), "filter": sync_filter}
    if since:
        query["since"] = since
    return "/_matrix/client/v3/sync?" + urllib.parse.urlencode(query)


def parse_hostport(value: str, default_port: int) -> tuple[str, int]:
    if value.startswith("["):
        host, _, port = value[1:].partition("]")
        return host, int(port.lstrip(":") or default_port)
    host, _, port = value.rpartition(":") if value.count(":") == 1 else (value, "", "")
    return (host, int(port)) if port else (value, default_port)


def cmd_run(args: argparse.Namespace) -> int:
    url = urllib.parse.urlsplit(args.server)
    if url.scheme != "https" or not url.hostname:
        raise SystemExit("--server must be an https URL")
    target = Target(
        url.hostname,
        url.port or 443,
        parse_hostport(args.connect, 443) if args.connect else None,
        tls_context(args.ca),
    )
    relay = parse_hostport(args.relay, 3478) if args.relay else (url.hostname, 3478)
    relays: Relays = {"stun_udp": ("udp", relay), "stun_tcp": ("tcp", relay)}
    if not args.relay:
        relays["stun_tcp_443"] = ("tcp", (url.hostname, 443))
    record = Recorder(args.out, args.label)
    account = Account(args.token) if args.token else None
    for round_ in range(1, args.rounds + 1):
        started = time.monotonic()
        http_steps(record, round_, target)
        relay_steps(record, round_, relays)
        if args.register:
            try:
                token = register_step(record, round_, target, args.invite)
            except Exception as e:  # the server could not be reached at all
                record(round_, "register", False, None, error=failure(e))
                token = None
            if account is None and token is not None:
                account = Account(token)
        if account is not None:
            try:
                account_steps(record, round_, target, account, args.long_poll)
            except Exception as e:  # the server could not be reached for the account steps
                record(round_, "account", False, None, error=failure(e))
        if round_ < args.rounds:
            time.sleep(max(0.0, args.gap - (time.monotonic() - started)))
    return 0


# -- the report ----------------------------------------------------------------------


def percentile(values: list[float], share: float) -> float:
    """The smallest value that at least this share of them stays within."""
    return sorted(values)[max(0, math.ceil(share * len(values)) - 1)]


def read(paths: Iterable[Path]) -> list[dict[str, Any]]:
    entries = []
    for path in paths:
        for line in path.read_text(encoding="utf-8").splitlines():
            if line.strip():
                entries.append(json.loads(line))
    return entries


#: The steps in the order a round takes them, for the report.
STEP_ORDER = (
    "dns",
    "tcp",
    "tls",
    "versions",
    "server_info",
    "stun_udp",
    "stun_tcp",
    "stun_tcp_443",
    "register",
    "relay_credentials",
    "turn_",
    "turns_",
    "message",
    "long_poll",
    "account",
    # Only on phones: app/lib/features/measure/step_rows.dart.
    "archive_fill",
    "archive_fill_slowest",
    "archive_receive",
    "app_start",
    "archive_open",
    "archive_list",
    "archive_other_previews",
    "archive_first_chat",
    "archive_first_page",
    "archive_chat",
    "archive_page",
    "archive_jump",
    "archive_export",
    "archive_delete_chat",
    "notice_apple",
    "notice_google",
    "notice_unified_push",
    "notice_own_connection",
    "p2p_answer",
    "p2p_candidates",
    "p2p_handshake",
    "p2p_direct",
    "p2p_direct_rtt",
    "p2p_relayed",
    "p2p_relayed_rtt",
)

#: How a direct connection ended: straight, through a relay, or not at all.
CONNECTIONS = ("p2p_direct", "p2p_relayed", "p2p")

#: How fast it has to be there (R15-19).
CONNECTED_WITHIN_MS = 3000

#: Lines that say something about the network or the phone and are not attempts.
NOTES = ("dns_families", "phone")


def step_rank(step: str) -> int:
    for rank, name in enumerate(STEP_ORDER):
        if step == name or (name.endswith("_") and step.startswith(name)):
            return rank
    return len(STEP_ORDER)


def summarize(entries: list[dict[str, Any]]) -> list[dict[str, Any]]:
    groups: dict[tuple[str, str, str], list[dict[str, Any]]] = {}
    for entry in entries:
        # A connection that failed is in the table of `connections`.
        if entry["step"] in (*NOTES, "p2p") or entry.get("skipped"):
            continue
        key = (entry["label"], entry["step"], entry.get("family", ""))
        groups.setdefault(key, []).append(entry)
    rows = []
    ordered = sorted(groups.items(), key=lambda g: (g[0][0], step_rank(g[0][1]), g[0][1:]))
    for (label, step, family), group in ordered:
        times = [e["ms"] for e in group if e["ok"] and e["ms"] is not None]
        rows.append(
            {
                "label": label,
                "step": step + (f"/{family}" if family else ""),
                "attempts": len(group),
                "ok": len(times),
                "share_ok": len(times) / len(group),
                "median_ms": round(statistics.median(times), 1) if times else None,
                "p90_ms": round(percentile(times, 0.9), 1) if times else None,
                "errors": count_errors(group),
            }
        )
    return rows


def count_errors(entries: Iterable[dict[str, Any]]) -> dict[str, int]:
    errors: dict[str, int] = {}
    for entry in entries:
        if not entry["ok"]:
            error = entry.get("error", "?")
            errors[error] = errors.get(error, 0) + 1
    return errors


def connections(entries: list[dict[str, Any]]) -> list[dict[str, Any]]:
    """How often two phones connected: for each pair of networks, for all pairs in mainland
    China together, and for all pairs."""
    made = [entry for entry in entries if entry["step"] in CONNECTIONS]
    if not made:
        return []
    groups: dict[str, list[dict[str, Any]]] = {}
    for entry in sorted(made, key=lambda e: e["label"]):
        groups.setdefault(entry["label"], []).append(entry)
    if mainland := [entry for entry in made if entry.get("mainland")]:
        groups["两端都在中国大陆"] = mainland
    groups["全部"] = made
    return [
        {
            "label": label,
            "attempts": len(group),
            "direct": sum(e["step"] == "p2p_direct" for e in group),
            "relayed": sum(e["step"] == "p2p_relayed" for e in group),
            "in_time": sum(
                e["ok"] and e["ms"] is not None and e["ms"] <= CONNECTED_WITHIN_MS for e in group
            ),
            "errors": count_errors(group),
        }
        for label, group in groups.items()
    ]


def listed(errors: dict[str, int]) -> str:
    return "，".join(f"{kind} {count}" for kind, count in sorted(errors.items()))


def cmd_report(args: argparse.Namespace) -> int:
    entries = read(args.files)
    rows = summarize(entries)
    print("| 网络 | 步骤 | 次数 | 成功 | 成功率 | 中位数（毫秒） | 第 90 百分位（毫秒） | 失败 |")
    print("| --- | --- | --- | --- | --- | --- | --- | --- |")
    for row in rows:
        print(
            f"| {row['label']} | {row['step']} | {row['attempts']} | {row['ok']} "
            f"| {row['share_ok']:.0%} | {row['median_ms'] if row['median_ms'] is not None else ''} "
            f"| {row['p90_ms'] if row['p90_ms'] is not None else ''} | {listed(row['errors'])} |"
        )
    pairs = connections(entries)
    if pairs:
        print("\n| 两端的网络 | 连接 | 直连 | 经中继 | 3 秒内连上 | 失败 |")
        print("| --- | --- | --- | --- | --- | --- |")
    for pair in pairs:
        shares = (
            f"{pair[k]}（{pair[k] / pair['attempts']:.0%}）"
            for k in ("direct", "relayed", "in_time")
        )
        print(
            f"| {pair['label']} | {pair['attempts']} | {' | '.join(shares)} | {listed(pair['errors'])} |"
        )
    # The first line of each file from the measurement app.
    phones = [entry for entry in entries if entry["step"] == "phone"]
    if phones:
        print("\n| 网络 | 手机 | 系统 | 内核 |\n| --- | --- | --- | --- |")
    for phone in phones:
        print(f"| {phone['label']} | {phone['model']} | {phone['system']} | {phone['kernel']} |")
    if args.json:
        text = json.dumps(rows + pairs, ensure_ascii=False, indent=2)
        args.json.write_text(text + "\n", "utf-8")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    sub = parser.add_subparsers(dest="command", required=True)
    run = sub.add_parser("run", help="measure from this computer")
    run.add_argument("--server", required=True, help="the client URL, https://...")
    run.add_argument("--label", required=True, help="the network, e.g. 电信-宽带-上海")
    run.add_argument("--rounds", type=int, default=10)
    run.add_argument("--gap", type=float, default=30.0, help="seconds from round to round")
    run.add_argument("--relay", help="host[:port] of the relay (default: the server, 3478)")
    run.add_argument("--token", help="access token of a test account")
    run.add_argument("--register", action="store_true", help="register a key identity each round")
    run.add_argument("--invite", help="invite code for --register")
    run.add_argument("--long-poll", action="store_true", help="also a 25-second sync")
    run.add_argument("--connect", help="host:port to connect to instead of the server's name")
    run.add_argument("--ca", type=Path, help="CA certificates instead of the system's")
    run.add_argument("--out", type=Path, help="append the results here, one JSON line each")
    report = sub.add_parser("report", help="sum up the results of runs")
    report.add_argument("files", type=Path, nargs="+")
    report.add_argument("--json", type=Path)
    args = parser.parse_args()
    if args.command == "run":
        if args.rounds < 1 or args.gap < 0:
            parser.error("--rounds must be at least 1 and --gap not negative")
        if args.register:
            try:
                import nacl.pwhash  # noqa: F401
            except ImportError:
                parser.error("--register needs PyNaCl: pip install pynacl")
        return cmd_run(args)
    return cmd_report(args)


if __name__ == "__main__":
    sys.exit(main())
