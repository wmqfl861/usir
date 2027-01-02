# SPDX-License-Identifier: AGPL-3.0-only
"""Stand-ins for coturn's statistics database (Valkey), coturn's command line, and coturn
where it answers phones.

They speak just enough of the real protocol for ``usir_synapse.relay.traffic`` and
``usir_synapse.relay.watch``, as measured against coturn 4.19.2 and Valkey 9.2 (ADR 0011).
They run in threads on 127.0.0.1 and record what the module sent.
"""

from __future__ import annotations

import contextlib
import socket
import threading
import time
from collections.abc import Callable
from typing import Any

STATS_PASSWORD = "stats-password-0123456789"
CLI_PASSWORD = "cli-password-0123456789"
PATTERN = "turn/realm/*/user/*/allocation/*/traffic"
BANNER = b"TURN Server\r\nCoturn-4.19.2 'Gorst'\r\n\r\nType '?' for help\r\nEnter password: \r\n"


def wait_until(what: str, check: Callable[[], bool], timeout_s: float = 5.0) -> None:
    """Wait for what a fake records in its own thread, after the client has gone on.

    The module sends ``quit`` to the command line and closes without waiting for an
    answer, so the fake may record it only after the call under test returned.
    """
    deadline = time.monotonic() + timeout_s
    while not check():
        if time.monotonic() > deadline:
            raise AssertionError(f"timed out waiting for {what}")
        time.sleep(0.01)


def bulk(value: str | bytes) -> bytes:
    raw = value.encode() if isinstance(value, str) else value
    return b"$%d\r\n%s\r\n" % (len(raw), raw)


class _Server:
    def __init__(self) -> None:
        self.listener = socket.create_server(("127.0.0.1", 0))
        self.port = self.listener.getsockname()[1]
        self.connections: list[socket.socket] = []
        self.accepted = 0
        self.lock = threading.Lock()
        self.closed = False
        threading.Thread(target=self._accept, daemon=True).start()

    def _accept(self) -> None:
        while True:
            try:
                conn, _ = self.listener.accept()
            except OSError:
                return
            with self.lock:
                self.connections.append(conn)
                self.accepted += 1
            threading.Thread(target=self._serve, args=(conn,), daemon=True).start()

    def _serve(self, conn: socket.socket) -> None:
        try:
            self.serve(conn, conn.makefile("rb"))
        except (OSError, ValueError):
            pass
        finally:
            with contextlib.suppress(OSError):
                conn.close()

    def serve(self, conn: socket.socket, reader: Any) -> None:
        raise NotImplementedError

    def drop(self) -> None:
        """Close every open connection, as a restart would."""
        with self.lock:
            connections, self.connections = self.connections, []
        for conn in connections:
            with contextlib.suppress(OSError):
                conn.shutdown(socket.SHUT_RDWR)
            with contextlib.suppress(OSError):
                conn.close()

    def close(self) -> None:
        self.closed = True
        # A thread blocked in accept() keeps a closed socket listening; shutdown ends it.
        with contextlib.suppress(OSError):
            self.listener.shutdown(socket.SHUT_RDWR)
        with contextlib.suppress(OSError):
            self.listener.close()
        self.drop()


class FakeValkey(_Server):
    """The ACL of install.sh: without AUTH (the default user) only PING; after AUTH
    with the module's user and password, PSUBSCRIBE to the traffic pattern and PING.
    Everything else answers NOPERM, or with ``anonymous`` (no ACL) is allowed."""

    def __init__(
        self, user: str = "usir", password: str = STATS_PASSWORD, *, anonymous: bool = False
    ) -> None:
        self.user, self.password = user, password
        self.anonymous = anonymous
        self.commands: list[list[str]] = []
        self.subscribers: list[socket.socket] = []
        self.pings = 0
        self.subscribed = threading.Event()
        #: Answer nothing to PING (a connection that hangs).
        self.silent = False
        super().__init__()

    def serve(self, conn: socket.socket, reader: Any) -> None:
        authenticated = subscribed = False
        while True:
            header = reader.readline()
            if not header:
                return
            count = int(header[1:])
            args = []
            for _ in range(count):
                size = int(reader.readline()[1:])
                args.append(reader.read(size + 2)[:-2].decode())
            self.commands.append(args)
            name = args[0].upper()
            if name == "AUTH":
                authenticated = args[1:] == [self.user, self.password]
                conn.sendall(
                    b"+OK\r\n"
                    if authenticated
                    else b"-WRONGPASS invalid username-password pair or user is disabled.\r\n"
                )
            elif name == "PSUBSCRIBE" and (
                self.anonymous or (authenticated and args[1:] == [PATTERN])
            ):
                subscribed = True
                # Who has the answer gets all that is published from then on.
                with self.lock:
                    conn.sendall(b"*3\r\n" + bulk("psubscribe") + bulk(args[1]) + b":1\r\n")
                    self.subscribers.append(conn)
                self.subscribed.set()
            elif name == "PING":
                self.pings += 1
                if self.silent:
                    pass
                elif subscribed:
                    conn.sendall(b"*2\r\n" + bulk("pong") + bulk(""))
                else:
                    conn.sendall(b"+PONG\r\n")
            elif self.anonymous:
                conn.sendall(b"*0\r\n" if name == "KEYS" else b":0\r\n")
            else:
                conn.sendall(b"-NOPERM User has no permissions to run the command\r\n")

    def publish(self, channel: str | bytes, data: str | bytes) -> None:
        message = b"*4\r\n" + bulk("pmessage") + bulk(PATTERN) + bulk(channel) + bulk(data)
        with self.lock:
            subscribers = list(self.subscribers)
        for conn in subscribers:
            with contextlib.suppress(OSError):
                conn.sendall(message)

    def drop(self) -> None:
        with self.lock:
            self.subscribers = []
        self.subscribed.clear()
        super().drop()


class FakeCli(_Server):
    """coturn's telnet command line: the password, ``psp``, ``cs`` and ``quit``."""

    def __init__(self, password: str = CLI_PASSWORD) -> None:
        self.password = password
        #: session ID -> user name
        self.sessions: dict[str, str] = {}
        self.commands: list[str] = []
        self.cancelled: list[str] = []
        super().__init__()

    def serve(self, conn: socket.socket, reader: Any) -> None:
        conn.sendall(BANNER)
        while True:
            line = reader.readline()
            if not line:
                return
            if line.rstrip(b"\r\n").decode() == self.password:
                break
            conn.sendall(b"Enter password: \r\n")
        conn.sendall(b"> ")
        while True:
            line = reader.readline()
            if not line:
                return
            text = line.rstrip(b"\r\n").decode()
            self.commands.append(text)
            if text == "quit":
                return
            if text.startswith("psp "):
                part = text[4:]
                found = [(i, u) for i, u in self.sessions.items() if part in u]
                out = b""
                for n, (session_id, user) in enumerate(found, 1):
                    out += (
                        f"\r\n    {n}) id={session_id}, user <{user}>:\r\n"
                        "      realm: hs1.usir.test\r\n"
                        "      started 4 secs ago\r\n"
                        "      client addr 203.0.113.9:53494, server addr 198.51.100.2:3478\r\n"
                        "      usage: rp=2048, rb=2053556, sp=3, sb=188\r\n"
                        "      peers:\r\n          203.0.113.10\r\n"
                    ).encode()
                conn.sendall(out + f"\r\n  Total sessions: {len(found)}\r\n\r\n> ".encode())
            elif text.startswith("cs "):
                session_id = text[3:]
                if self.sessions.pop(session_id, None) is not None:
                    self.cancelled.append(session_id)
                conn.sendall(b"> ")
            else:
                conn.sendall(b"Unknown command\r\n\r\n> ")


class FakeStun:
    """What coturn says to whoever asks for their own address, without credentials: over UDP,
    to one request after the other. ``ignore``: so many are lost on the way."""

    def __init__(self, answer: Callable[[bytes], bytes] | None = None, *, ignore: int = 0) -> None:
        self.asked: list[bytes] = []
        self.ignore = ignore
        self._answer = answer if answer is not None else self.address
        self.sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        self.sock.bind(("127.0.0.1", 0))
        self.port = self.sock.getsockname()[1]
        self._thread = threading.Thread(target=self._serve, daemon=True)
        self._thread.start()

    @staticmethod
    def address(request: bytes) -> bytes:
        """Success, with an XOR-MAPPED-ADDRESS (RFC 8489, 14.2)."""
        attribute = b"\x00\x20\x00\x08\x00\x01" + b"\x00" * 6
        return b"\x01\x01" + len(attribute).to_bytes(2, "big") + request[4:20] + attribute

    def _serve(self) -> None:
        while True:
            request, sender = self.sock.recvfrom(2048)
            if not request:
                return
            self.asked.append(request)
            if len(self.asked) > self.ignore:
                self.sock.sendto(self._answer(request), sender)

    def close(self) -> None:
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as last:
            last.sendto(b"", ("127.0.0.1", self.port))
        self._thread.join(timeout=5)
        self.sock.close()
