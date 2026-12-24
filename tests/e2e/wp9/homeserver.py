#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""What the app's own connection asks of a homeserver, with one account in one room.

    homeserver.py <port> <token>

A phone asks whether there is news. The answer goes out as soon as there is some, or when the
time that the phone gives for it is over. Then the phone looks at what has come.

An emulator on this computer finds it at 10.0.2.2. The test brings the news and sees what the
phone does:

    POST /test/arrive?event=<id>  a message comes that brings a notice
    POST /test/end                the server ends the login
    GET  /test/asked              how many times the phone has asked for news
"""

import json
import select
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlsplit

ROOM = "!room:a.usir.test"
SYNC = "/_matrix/client/unstable/org.matrix.simplified_msc3575/sync"
NOTICES = "/_matrix/client/v3/notifications"


class Homeserver(ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self, port: int, token: str) -> None:
        super().__init__(("127.0.0.1", port), Handler)
        self.token = token
        self.started = time.monotonic()
        self.asked = 0
        # The newest is at the end.
        self.arrived: list[tuple[str, int]] = []
        self.news = threading.Condition()

    def log(self, what: str) -> None:
        print(f"{time.monotonic() - self.started:7.2f} {what}", flush=True)


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    server: Homeserver

    def do_GET(self) -> None:
        address = urlsplit(self.path)
        if address.path == "/test/asked":
            self.answer(200, self.server.asked)
        elif address.path == NOTICES and self.is_logged_in():
            limit = int(parse_qs(address.query)["limit"][0])
            self.server.log(f"looks at the newest {limit}")
            self.answer(200, {"notifications": self.newest(limit)})
        else:
            self.answer(404, {"errcode": "M_UNRECOGNIZED", "error": ""})

    def do_POST(self) -> None:
        self.rfile.read(int(self.headers.get("Content-Length", 0)))
        address = urlsplit(self.path)
        query = parse_qs(address.query)
        if address.path == "/test/arrive":
            with self.server.news:
                self.server.arrived.append((query["event"][0], int(time.time() * 1000)))
                self.server.news.notify_all()
            self.server.log("a message")
            self.answer(200, {})
        elif address.path == "/test/end":
            with self.server.news:
                self.server.token = ""
                self.server.news.notify_all()
            self.server.log("the login ends")
            self.answer(200, {})
        elif address.path == SYNC and self.is_logged_in():
            self.sync(int(query.get("pos", ["-1"])[0]), int(query["timeout"][0]) / 1000)
        else:
            self.answer(404, {"errcode": "M_UNRECOGNIZED", "error": ""})

    def sync(self, position: int, limit: float) -> None:
        server = self.server
        server.asked += 1
        number = server.asked
        server.log(f"asks for {limit:.0f} s from {position}: question {number}")
        until = time.monotonic() + limit
        with server.news:
            # A new connection learns at once what there is.
            while position == len(server.arrived) and server.token:
                left = until - time.monotonic()
                if left <= 0:
                    break
                server.news.wait(min(left, 0.2))
                if select.select([self.connection], [], [], 0)[0]:
                    server.log(f"does not wait for question {number} any more")
                    self.close_connection = True
                    return
            now = len(server.arrived)
        server.log(f"gets the answer to question {number}")
        rooms = {ROOM: {"initial": position < 0, "timeline": []}} if position != now else {}
        rules = [{"type": "m.push_rules", "content": {"global": {}}}] if position < 0 else []
        self.answer(
            200,
            {
                "pos": str(now),
                "lists": {"rooms": {"count": 1}, "invitations": {"count": 0}},
                "rooms": rooms,
                "extensions": {"account_data": {"global": rules}},
            },
        )

    def newest(self, limit: int) -> list[dict[str, object]]:
        with self.server.news:
            newest = self.server.arrived[: -limit - 1 : -1]
        return [
            {
                "actions": ["notify", {"set_tweak": "sound", "value": "default"}],
                "event": {"event_id": event, "type": "m.room.encrypted", "content": {}},
                "read": False,
                "room_id": ROOM,
                "ts": at,
            }
            for event, at in newest
        ]

    def is_logged_in(self) -> bool:
        if self.server.token and self.headers.get("Authorization") == f"Bearer {self.server.token}":
            return True
        self.server.log("is not logged in")
        self.answer(401, {"errcode": "M_UNKNOWN_TOKEN", "error": ""})
        return False

    def answer(self, status: int, body: object) -> None:
        data = json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, format: str, *args: object) -> None:
        pass


if __name__ == "__main__":
    Homeserver(int(sys.argv[1]), sys.argv[2]).serve_forever()
