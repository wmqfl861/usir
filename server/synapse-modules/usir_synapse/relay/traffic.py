# SPDX-License-Identifier: AGPL-3.0-only
"""Each account's relayed traffic per UTC day, and the daily cap.

coturn reports what every allocation relays to a Valkey (or Redis) on the same machine,
its ``redis-statsdb``. On ``turn/realm/<realm>/user/<user name>/allocation/<id>/traffic``
it publishes the bytes between the phone and the relay since its last report
(``rcvp=…, rcvb=…, sentp=…, sentb=…``), every 2048 packets and when the allocation
ends. Valkey's ACL lets coturn publish nothing else and the module subscribe to nothing
else, so the status keys and status messages, which carry the phone's address, are
neither stored nor seen here. ``StatsListener`` subscribes in a thread of its own and
adds up ``rcvb + sentb`` per label (the user name is ``<expiry>:<label>``);
``Traffic.flush`` turns labels into accounts (``usir_relay_labels``) every
``FLUSH_INTERVAL_MS`` and adds the bytes to the account's row of the UTC day in
``usir_relay_usage``. Reports sent while nobody listens (Synapse restarting) are lost,
which only ever counts too little.

An account at or over its cap (tunable ``relay.daily_mib``, per tier through
``ctx.usage.scale``) gets no credentials until the next UTC day (429
``USIR_RELAY_QUOTA_EXCEEDED`` with ``retry_in_ms``), and its sessions are cancelled
through coturn's command line, which listens on the same machine: ``psp :<label>`` for
each label the account has, then ``cs <id>``. Refusing credentials alone would not do:
coturn checks a credential's expiry only when an allocation is made, and an allocation
relays for as long as the phone refreshes it. Sessions of suspended and deactivated
accounts are cancelled the same way.

Configuration (``relay.traffic``; host defaults to 127.0.0.1, the user to ``usir``)::

    traffic:
      stats: {port: 6390, password_path: /run/usir/turn_stats_password}
      cli: {port: 5766, password_path: /run/usir/turn_cli_password}

The measurements behind this, and the ways not taken, are in ADR 0011.
"""

from __future__ import annotations

import contextlib
import logging
import re
import select
import socket
import threading
from collections.abc import Callable, Collection, Mapping
from dataclasses import dataclass, field
from pathlib import Path
from typing import TYPE_CHECKING, Any

from usir_synapse.common.error_codes import USIR_RELAY_QUOTA_EXCEEDED
from usir_synapse.common.errors import UsirError

if TYPE_CHECKING:
    from usir_synapse.common.context import ModuleContext

logger = logging.getLogger(__name__)

DAILY = "relay.daily_mib"
DAILY_DEFAULT_MIB = 2048
MIB = 1024 * 1024
DAY_MS = 86_400_000
FLUSH_INTERVAL_MS = 10_000
#: While reports keep coming for an account over its cap, cancel its sessions again
#: at most this often.
CUT_AGAIN_MS = 60_000
#: coturn's traffic reports; both Valkey users' ACL names this pattern as it is.
TRAFFIC_PATTERN = "turn/realm/*/user/*/allocation/*/traffic"
CHANNEL_RE = re.compile(
    r"turn/realm/(?P<realm>[^/]+)/user/(?P<user>[^/]+)/allocation/[0-9]+/traffic"
)
USER_RE = re.compile(r"[0-9]+:(?P<label>[A-Za-z0-9_-]{22})")
REPORT_RE = re.compile(
    r"rcvp=[0-9]{1,19}, rcvb=(?P<rcvb>[0-9]{1,19}), sentp=[0-9]{1,19}, sentb=(?P<sentb>[0-9]{1,19})"
)
SESSION_RE = re.compile(rb"id=(?P<id>[0-9]{1,20}), user <(?P<user>[^>\r\n]{0,600})>")
DEFAULT_HOST = "127.0.0.1"
DEFAULT_STATS_PORT = 6390
DEFAULT_CLI_PORT = 5766
DEFAULT_STATS_USER = "usir"
CONNECT_TIMEOUT_S = 5.0
#: A quiet subscription is pinged after this long; no answer by the next time, and it
#: is dropped and made again.
IDLE_S = 60.0
#: The parts of one reply, or the CLI's answer to one command, come within this.
REPLY_TIMEOUT_S = 10.0
RETRY_MAX_S = 60.0
MAX_BUFFER = 8 * 1024 * 1024
_ENDPOINT_KEYS = frozenset({"host", "port", "user", "password", "password_path"})


class ProtocolError(Exception):
    """Valkey or coturn's command line answered something this client does not expect."""


@dataclass(frozen=True)
class Endpoint:
    host: str
    port: int
    password: str = field(repr=False)
    user: str = ""


@dataclass(frozen=True)
class TrafficConfig:
    stats: Endpoint
    cli: Endpoint


def parse_traffic(raw: Any) -> TrafficConfig:
    if not isinstance(raw, Mapping) or sorted(raw) != ["cli", "stats"]:
        raise ValueError(
            "relay.traffic needs stats (coturn's statistics) and cli (its command line)"
        )
    return TrafficConfig(
        stats=_endpoint(raw["stats"], "stats", DEFAULT_STATS_PORT, DEFAULT_STATS_USER),
        cli=_endpoint(raw["cli"], "cli", DEFAULT_CLI_PORT, None),
    )


def _endpoint(raw: Any, name: str, port: int, user: str | None) -> Endpoint:
    where = f"relay.traffic.{name}"
    if not isinstance(raw, Mapping):
        raise ValueError(f"{where} must be a mapping")
    allowed = _ENDPOINT_KEYS if user is not None else _ENDPOINT_KEYS - {"user"}
    unknown = sorted(set(raw) - allowed)
    if unknown:
        raise ValueError(f"{where}: unknown options {unknown}")
    host = raw.get("host", DEFAULT_HOST)
    if not isinstance(host, str) or not re.fullmatch(r"[A-Za-z0-9.:_-]{1,253}", host):
        raise ValueError(f"{where}.host must be a host name or address")
    port = raw.get("port", port)
    if not isinstance(port, int) or isinstance(port, bool) or not 1 <= port <= 65535:
        raise ValueError(f"{where}.port must be a port number")
    name_ = raw.get("user", user) if user is not None else ""
    if user is not None and (
        not isinstance(name_, str) or not re.fullmatch(r"[A-Za-z0-9_-]{1,64}", name_)
    ):
        raise ValueError(f"{where}.user must be a Valkey user name")
    inline, path = raw.get("password"), raw.get("password_path")
    if (inline is None) == (path is None):
        raise ValueError(f"{where}: give password or password_path")
    if path is not None:
        if not isinstance(path, str):
            raise ValueError(f"{where}.password_path must be a path")
        try:
            inline = Path(path).read_text(encoding="utf-8").strip()
        except (OSError, UnicodeDecodeError):
            raise ValueError(f"{where}.password_path cannot be read") from None
    if not isinstance(inline, str) or not re.fullmatch(r"[\x21-\x7e]{16,256}", inline):
        raise ValueError(f"{where}: the password must be 16 to 256 printable ASCII characters")
    return Endpoint(host=host, port=port, password=inline, user=str(name_))


def parse_report(channel: bytes, data: bytes) -> tuple[str, str, int] | None:
    """``(realm, label, bytes)`` of a traffic report, or None for anything else."""
    try:
        channel_text, data_text = channel.decode("ascii"), data.decode("ascii")
    except UnicodeDecodeError:
        return None
    where, numbers = CHANNEL_RE.fullmatch(channel_text), REPORT_RE.fullmatch(data_text)
    user = USER_RE.fullmatch(where.group("user")) if where else None
    if where is None or user is None or numbers is None:
        return None
    return where.group("realm"), user.group("label"), int(numbers["rcvb"]) + int(numbers["sentb"])


class Reader:
    """Buffered reads from a blocking socket that a timeout leaves usable."""

    def __init__(self, sock: socket.socket) -> None:
        self.sock = sock
        self.buffer = bytearray()

    def fill(self) -> None:
        chunk = self.sock.recv(65536)
        if not chunk:
            raise ConnectionError("the connection was closed")
        self.buffer += chunk
        if len(self.buffer) > MAX_BUFFER:
            raise ProtocolError("the answer is too long")

    def line(self) -> bytes:
        while (end := self.buffer.find(b"\r\n")) < 0:
            self.fill()
        line = bytes(self.buffer[:end])
        del self.buffer[: end + 2]
        return line

    def exactly(self, size: int) -> bytes:
        while len(self.buffer) < size + 2:
            self.fill()
        if self.buffer[size : size + 2] != b"\r\n":
            raise ProtocolError("a bulk string without its end")
        data = bytes(self.buffer[:size])
        del self.buffer[: size + 2]
        return data

    def take(self) -> bytes:
        data = bytes(self.buffer)
        self.buffer.clear()
        return data


def command(*args: str) -> bytes:
    """A RESP2 command."""
    parts = [f"*{len(args)}\r\n".encode()]
    for arg in args:
        raw = arg.encode()
        parts.append(b"$%d\r\n%s\r\n" % (len(raw), raw))
    return b"".join(parts)


def read_reply(reader: Reader, depth: int = 0) -> Any:
    """One RESP2 reply: str, int, bytes, None or a list of them. An error raises
    ProtocolError with the error's first word (WRONGPASS, NOPERM, ...) only."""
    line = reader.line()
    kind, rest = line[:1], line[1:]
    if kind == b"+":
        return rest.decode("ascii", "replace")
    if kind == b"-":
        raise ProtocolError(rest.split(b" ", 1)[0].decode("ascii", "replace")[:32])
    if kind == b":":
        return int(rest)
    if kind == b"$":
        size = int(rest)
        return None if size < 0 else reader.exactly(min(size, MAX_BUFFER))
    if kind == b"*" and depth < 2:
        count = int(rest)
        if count > 16:
            raise ProtocolError("an array too long")
        return None if count < 0 else [read_reply(reader, depth + 1) for _ in range(count)]
    raise ProtocolError("an unknown reply")


class StatsListener:
    """Subscribes to coturn's traffic reports in a thread of its own.

    ``on_report(realm, label, bytes)`` is called in that thread. A lost connection is
    made again after 1, 2, 4, ... and at most ``RETRY_MAX_S`` seconds; the first loss of
    a run of failures is logged, by its type only. ``failure`` names the last one.
    """

    def __init__(self, endpoint: Endpoint, on_report: Callable[[str, str, int], None]) -> None:
        self.endpoint = endpoint
        self.on_report = on_report
        self.ignored = 0
        self.failure = ""
        self.connected = threading.Event()
        self._stopped = threading.Event()
        self._sock: socket.socket | None = None
        self._thread: threading.Thread | None = None

    def start(self) -> None:
        self._thread = threading.Thread(target=self._run, name="usir-relay-traffic", daemon=True)
        self._thread.start()

    def stop(self) -> None:
        self._stopped.set()
        sock = self._sock
        if sock is not None:
            with contextlib.suppress(OSError):
                sock.shutdown(socket.SHUT_RDWR)
        if self._thread is not None:
            self._thread.join(timeout=5)

    def _run(self) -> None:
        delay, failing = 1.0, False
        while not self._stopped.is_set():
            self._subscribed = False
            try:
                self._listen()
                return  # stopped
            except (OSError, ProtocolError, ValueError) as e:
                self.connected.clear()
                if self._stopped.is_set():
                    return
                # A ProtocolError says only which step failed or Valkey's first word.
                self.failure = (
                    f"{type(e).__name__}: {e}" if isinstance(e, ProtocolError) else type(e).__name__
                )
                if self._subscribed:  # it worked for a while: a new failure
                    delay, failing = 1.0, False
                if not failing:
                    logger.warning(
                        "relay traffic: no connection to the relay's statistics (%s); trying again",
                        type(e).__name__,
                    )
                    failing = True
                self._stopped.wait(delay)
                delay = min(delay * 2, RETRY_MAX_S)

    _subscribed = False

    def _listen(self) -> None:
        endpoint = self.endpoint
        with socket.create_connection((endpoint.host, endpoint.port), CONNECT_TIMEOUT_S) as sock:
            self._sock = sock
            if self._stopped.is_set():
                return
            sock.settimeout(REPLY_TIMEOUT_S)
            reader = Reader(sock)
            sock.sendall(command("AUTH", endpoint.user, endpoint.password))
            if read_reply(reader) != "OK":
                raise ProtocolError("AUTH")
            sock.sendall(command("PSUBSCRIBE", TRAFFIC_PATTERN))
            answer = read_reply(reader)
            if not (isinstance(answer, list) and answer[:1] == [b"psubscribe"]):
                raise ProtocolError("PSUBSCRIBE")
            self._subscribed = True
            self.connected.set()
            logger.info("relay traffic: listening to the relay's statistics")
            pinged = False
            while not self._stopped.is_set():
                if not reader.buffer:
                    ready, _, _ = select.select([sock], [], [], IDLE_S)
                    if not ready:
                        if pinged:
                            raise TimeoutError("no answer to PING")
                        sock.sendall(command("PING"))
                        pinged = True
                        continue
                message = read_reply(reader)
                pinged = False
                self._handle(message)

    def _handle(self, message: Any) -> None:
        if not (isinstance(message, list) and len(message) == 4 and message[0] == b"pmessage"):
            return  # the answer to PING
        channel, data = message[2], message[3]
        report = (
            parse_report(channel, data)
            if isinstance(channel, bytes) and isinstance(data, bytes)
            else None
        )
        if report is None:
            self.ignored += 1
            return
        self.on_report(*report)


def _until_prompt(reader: Reader) -> bytes:
    """What coturn's command line writes before its next prompt."""
    while not (reader.buffer == b"> " or reader.buffer.endswith(b"\n> ")):
        if reader.buffer.endswith(b"Enter password: \r\n"):
            raise ProtocolError("the relay's command line refused the password")
        reader.fill()
    return reader.take()


def cancel_sessions(endpoint: Endpoint, labels: Collection[str]) -> int:
    """Cancel every coturn session under ``<expiry>:<label>`` for one of ``labels``;
    how many. Blocking: run it in a thread.

    The session listing also shows the phones' addresses: nothing of it is kept or
    logged but the session IDs and user names.
    """
    found: list[bytes] = []
    with socket.create_connection((endpoint.host, endpoint.port), CONNECT_TIMEOUT_S) as sock:
        sock.settimeout(REPLY_TIMEOUT_S)
        reader = Reader(sock)
        while not reader.buffer.endswith(b"Enter password: \r\n"):
            reader.fill()
        reader.take()
        sock.sendall(endpoint.password.encode("ascii") + b"\r\n")
        _until_prompt(reader)
        for label in labels:
            sock.sendall(f"psp :{label}\r\n".encode("ascii"))
            for session in SESSION_RE.finditer(_until_prompt(reader)):
                user = USER_RE.fullmatch(session.group("user").decode("ascii", "replace"))
                if user is not None and user.group("label") == label:
                    found.append(session.group("id"))
        for session_id in found:
            sock.sendall(b"cs " + session_id + b"\r\n")
            _until_prompt(reader)
        sock.sendall(b"quit\r\n")
    return len(found)


class Traffic:
    """Counts relayed traffic per account and day, refuses and cancels over the cap."""

    def __init__(self, ctx: ModuleContext, config: TrafficConfig) -> None:
        self.ctx = ctx
        self.config = config
        self.realm = ctx.api.server_name
        self.listener = StatsListener(config.stats, self.report)
        self._lock = threading.Lock()
        self._pending: dict[str, int] = {}
        self._cut_ts: dict[str, int] = {}
        #: Reports for another realm; reports of labels nobody has are dropped in flush.
        self.other_realm = 0

    def setup(self) -> None:
        self.ctx.tasks.every("relay_traffic", FLUSH_INTERVAL_MS, self.flush)
        if self.ctx.tasks.runs_periodic_tasks:
            self.listener.start()

    def report(self, realm: str, label: str, size: int) -> None:
        """A traffic report (the listener's thread)."""
        with self._lock:
            if realm != self.realm:
                self.other_realm += 1
                return
            self._pending[label] = self._pending.get(label, 0) + size

    async def flush(self) -> None:
        """Add the reports since the last flush to the accounts; cancel over the cap."""
        with self._lock:
            pending, self._pending = self._pending, {}
        now = self.ctx.clock_ms()
        self._cut_ts = {u: ts for u, ts in self._cut_ts.items() if now - ts < CUT_AGAIN_MS}
        if not pending:
            return
        totals = await self.ctx.api.run_db_interaction(
            "usir_relay_count", _count_txn, pending, now // DAY_MS
        )
        for user_id, used in totals.items():
            if used >= await self.cap_bytes(user_id):
                await self.cut(user_id, "over its daily traffic")

    async def cap_bytes(self, user_id: str) -> int:
        normal = int(self.ctx.tunables.get(DAILY))
        return int(await self.ctx.usage.scale(user_id, normal)) * MIB

    async def used(self, user_id: str, day: int) -> int:
        return int(
            await self.ctx.api.run_db_interaction("usir_relay_used", _used_txn, user_id, day)
        )

    async def check(self, user_id: str) -> None:
        """No credentials for an account at or over its cap until the next UTC day."""
        now = self.ctx.clock_ms()
        day = now // DAY_MS
        if await self.used(user_id, day) >= await self.cap_bytes(user_id):
            raise UsirError(USIR_RELAY_QUOTA_EXCEEDED, retry_in_ms=(day + 1) * DAY_MS - now)

    async def cut(self, user_id: str, why: str, *, again: bool = False) -> int:
        """Cancel the account's relay sessions; how many. Over the cap, at most once
        every ``CUT_AGAIN_MS``; ``again`` cancels regardless."""
        now = self.ctx.clock_ms()
        if not again and user_id in self._cut_ts:
            return 0
        self._cut_ts[user_id] = now
        labels = await self.ctx.api.run_db_interaction("usir_relay_labels_of", _labels_txn, user_id)
        if not labels:
            return 0
        try:
            cancelled = int(
                await self.ctx.api.defer_to_thread(cancel_sessions, self.config.cli, labels)
            )
        except (OSError, ProtocolError) as e:
            self._cut_ts.pop(user_id, None)  # the next report tries again
            logger.warning(
                "relay traffic: could not cancel the sessions of an account %s (%s)",
                why,
                type(e).__name__,
            )
            return 0
        if cancelled:
            logger.info("relay traffic: cancelled %d sessions of an account %s", cancelled, why)
        return cancelled


def _count_txn(txn: Any, pending: Mapping[str, int], day: int) -> dict[str, int]:
    """Add each label's bytes to its account's day; the accounts' totals of the day."""
    added: dict[str, int] = {}
    for label, size in pending.items():
        txn.execute("SELECT user_id FROM usir_relay_labels WHERE label = ?", (label,))
        row = txn.fetchone()
        if row is None:
            continue
        txn.execute("UPDATE usir_relay_labels SET last_day = ? WHERE label = ?", (day, label))
        added[str(row[0])] = added.get(str(row[0]), 0) + size
    totals: dict[str, int] = {}
    for user_id, size in added.items():
        txn.execute(
            "INSERT INTO usir_relay_usage (user_id, day, bytes) VALUES (?, ?, ?)"
            " ON CONFLICT (user_id, day) DO UPDATE SET bytes = usir_relay_usage.bytes + ?",
            (user_id, day, size, size),
        )
        totals[user_id] = _used_txn(txn, user_id, day)
    return totals


def _used_txn(txn: Any, user_id: str, day: int) -> int:
    txn.execute("SELECT bytes FROM usir_relay_usage WHERE user_id = ? AND day = ?", (user_id, day))
    row = txn.fetchone()
    return 0 if row is None else int(row[0])


def _labels_txn(txn: Any, user_id: str) -> list[str]:
    txn.execute("SELECT label FROM usir_relay_labels WHERE user_id = ? ORDER BY day", (user_id,))
    return [str(row[0]) for row in txn.fetchall()]
