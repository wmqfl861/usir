# SPDX-License-Identifier: AGPL-3.0-only
"""A minimal SMS webhook for tests: takes every ``POST`` and keeps it in memory.

Answers 200 with ``{"id": ...}``, like the development environment's stand-in, or the
status in ``fail_with`` while ``fail_count`` lasts. Runs on 127.0.0.1 in a thread; the
integration test points Synapse at it (``auth.sms`` with ``provider: webhook``).
"""

from __future__ import annotations

import json
import threading
from dataclasses import dataclass
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from typing import Any


@dataclass
class Posted:
    path: str
    headers: dict[str, str]
    body: Any


class _Handler(BaseHTTPRequestHandler):
    server: _Server

    def do_POST(self) -> None:
        length = int(self.headers.get("Content-Length") or 0)
        raw = self.rfile.read(length)
        try:
            body: Any = json.loads(raw)
        except ValueError:
            body = raw
        sink = self.server.sink
        with sink.lock:
            sink.received.append(
                Posted(self.path, {k.lower(): v for k, v in self.headers.items()}, body)
            )
            failing = sink.fail_count > 0
            if failing:
                sink.fail_count -= 1
        status, answer = (sink.fail_with, b"{}") if failing else (200, b'{"id": "1"}')
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(answer)))
        self.end_headers()
        self.wfile.write(answer)

    def log_message(self, format: str, *args: Any) -> None:
        pass


class _Server(ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self, sink: SmsSink) -> None:
        super().__init__(("127.0.0.1", 0), _Handler)
        self.sink = sink


class SmsSink:
    def __init__(self) -> None:
        self.received: list[Posted] = []
        self.fail_with = 503
        self.fail_count = 0
        self.lock = threading.Lock()
        self._server = _Server(self)
        self._thread = threading.Thread(target=self._server.serve_forever, daemon=True)

    @property
    def port(self) -> int:
        return int(self._server.server_address[1])

    def __enter__(self) -> SmsSink:
        self._thread.start()
        return self

    def __exit__(self, *exc: object) -> None:
        self._server.shutdown()
        self._server.server_close()
