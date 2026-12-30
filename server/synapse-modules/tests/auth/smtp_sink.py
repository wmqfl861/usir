# SPDX-License-Identifier: AGPL-3.0-only
"""A minimal SMTP server for tests: takes every email and keeps it in memory.

Speaks enough SMTP for smtplib: EHLO/HELO, AUTH PLAIN, MAIL, RCPT, DATA, RSET, NOOP and
QUIT. With a ``certificate`` it speaks TLS, from the first byte on (``security`` "tls") or once
the client asks for it with STARTTLS ("starttls"); without one it offers none. ``refuse_rcpt``
makes it refuse every recipient, and ``answers`` has it answer a command, or a whole email
(``.``), in another way. Runs on 127.0.0.1 in a thread; also used by the integration test,
where Synapse connects to it from its own process.
"""

from __future__ import annotations

import base64
import re
import socketserver
import ssl
import threading
from dataclasses import dataclass, field
from typing import Any


@dataclass
class Envelope:
    helo: str
    mail_from: str
    rcpt_to: list[str]
    data: bytes


@dataclass
class _Session:
    helo: str = ""
    mail_from: str | None = None
    rcpt_to: list[str] = field(default_factory=list)


_PATH = re.compile(rb"^(?:MAIL FROM|RCPT TO):\s*<([^>]*)>", re.IGNORECASE)


class _Handler(socketserver.StreamRequestHandler):
    server: _Server

    def reply(self, line: str) -> None:
        self.wfile.write(line.encode("ascii") + b"\r\n")
        self.wfile.flush()

    def encrypt(self) -> bool:
        """False when the client does not trust the certificate, and hangs up."""
        assert self.server.sink.certificate is not None
        try:
            self.connection = self.server.sink.certificate.wrap_socket(
                self.connection, server_side=True
            )
        except OSError:
            return False
        self.rfile, self.wfile = self.connection.makefile("rb"), self.connection.makefile("wb")
        return True

    def handle(self) -> None:
        sink = self.server.sink
        session = _Session()
        encrypted = sink.certificate is not None and sink.security == "tls"
        if encrypted and not self.encrypt():
            return
        self.reply("220 sink.test ESMTP")
        while True:
            raw = self.rfile.readline(65536)
            if not raw:
                return
            line = raw.rstrip(b"\r\n")
            verb = line.split(b" ", 1)[0].upper()
            sink.commands.append(verb.decode("ascii", "replace"))
            if not encrypted:
                sink.readable.append(sink.commands[-1])
            if (answer := sink.answers.get(sink.commands[-1])) is not None:
                if not answer:
                    return  # hangs up
                self.reply(answer)
            elif verb in (b"EHLO", b"HELO"):
                session = _Session(helo=line[5:].decode("ascii", "replace").strip())
                if verb == b"EHLO":
                    self.reply("250-sink.test")
                    if sink.certificate is not None and not encrypted:
                        self.reply("250-STARTTLS")
                    self.reply("250-AUTH PLAIN")
                    self.reply("250 8BITMIME")
                else:
                    self.reply("250 sink.test")
            elif verb == b"STARTTLS" and sink.certificate is not None and not encrypted:
                self.reply("220 2.0.0 go ahead")
                if not self.encrypt():
                    return
                encrypted = True
            elif verb == b"AUTH":
                parts = line.split()
                if len(parts) != 3 or parts[1].upper() != b"PLAIN":
                    self.reply("504 5.5.4 unrecognized authentication type")
                    continue
                _, user, password = base64.b64decode(parts[2]).split(b"\x00")
                sink.logins.append((user.decode(), password.decode()))
                self.reply("235 2.7.0 Authentication successful")
            elif verb == b"MAIL":
                match = _PATH.match(line)
                session.mail_from = match.group(1).decode() if match else ""
                session.rcpt_to = []
                self.reply("250 2.1.0 OK")
            elif verb == b"RCPT":
                if sink.refuse_rcpt:
                    self.reply("550 5.1.1 no such user")
                    continue
                match = _PATH.match(line)
                session.rcpt_to.append(match.group(1).decode() if match else "")
                self.reply("250 2.1.5 OK")
            elif verb == b"DATA":
                self.reply("354 end with <CRLF>.<CRLF>")
                lines = []
                while True:
                    data_line = self.rfile.readline(65536)
                    if not data_line or data_line in (b".\r\n", b".\n"):
                        break
                    if data_line.startswith(b".."):
                        data_line = data_line[1:]
                    lines.append(data_line)
                if "." in sink.answers:
                    self.reply(sink.answers["."])
                    continue
                with sink.lock:
                    sink.received.append(
                        Envelope(
                            session.helo, session.mail_from or "", session.rcpt_to, b"".join(lines)
                        )
                    )
                self.reply("250 2.0.0 queued")
            elif verb in (b"RSET", b"NOOP"):
                self.reply("250 2.0.0 OK")
            elif verb == b"QUIT":
                self.reply("221 2.0.0 bye")
                return
            else:
                self.reply("502 5.5.2 command not recognized")


class _Server(socketserver.ThreadingTCPServer):
    daemon_threads = True
    allow_reuse_address = True
    sink: SmtpSink


class SmtpSink:
    def __init__(
        self, certificate: ssl.SSLContext | None = None, security: str = "starttls"
    ) -> None:
        self.certificate, self.security = certificate, security
        self.received: list[Envelope] = []
        self.logins: list[tuple[str, str]] = []
        self.refuse_rcpt = False
        #: By the command, "." for the end of an email; "" to hang up.
        self.answers: dict[str, str] = {}
        self.commands: list[str] = []
        #: Those of them that anybody on the way could read.
        self.readable: list[str] = []
        self.lock = threading.Lock()
        self._server = _Server(("127.0.0.1", 0), _Handler)
        self._server.sink = self
        self.port: int = self._server.server_address[1]
        self._thread = threading.Thread(target=self._server.serve_forever, daemon=True)

    def __enter__(self) -> SmtpSink:
        self._thread.start()
        return self

    def __exit__(self, *exc: Any) -> None:
        self._server.shutdown()
        self._server.server_close()
