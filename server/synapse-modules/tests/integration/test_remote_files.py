# SPDX-License-Identifier: AGPL-3.0-only
"""Files of other servers through a real Synapse 1.167 (``common/remote_files.py``).

The other server is a stand-in in the test's process, reached over TLS as Synapse reaches any
other: by the federation endpoint for files, or by the older one where it lacks that. The
limits are the baseline's with small numbers, so that a test takes seconds."""

from __future__ import annotations

import datetime
import ipaddress
import json
import ssl
import threading
import time
import urllib.error
import urllib.request
from collections.abc import Iterator
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any

import pytest
from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec
from test_synapse import Server, dev_login, free_port, run_synapse, write_config

from tests.auth.smtp_sink import SmtpSink

pytestmark = pytest.mark.integration

BASELINE = Path(__file__).resolve().parents[3] / "deploy" / "dev" / "synapse" / "baseline.yaml"
MB = 1024 * 1024
#: ``federation.client_timeout`` here: a minute on a server.
PATIENCE_S = 2
ALLOWANCE = 5 * MB
#: How a slow file comes: longer in all than anybody has patience, but never quiet for long.
PIECES, PAUSE_S = 7, 0.4


def file(name: str) -> bytes:
    """What is in the file of this name: ``<what>-<size in KB>-<number>``."""
    return (name.encode() + b"\r\n--") * (int(name.split("-")[1]) * 1024 // (len(name) + 4))


class OtherServer(BaseHTTPRequestHandler):
    """Sends ``slow`` files in pieces, with a pause between them, and only the first piece of
    a ``dead`` one. It knows ``old`` ones by the endpoint without a signature only."""

    over = threading.Event()

    def do_GET(self) -> None:
        path = self.path.split("?")[0].split("/")
        name, signed = path[-1], "federation" in path
        what = name.split("-")[0]
        status, kind, body = 200, "application/octet-stream", file(name)
        if signed and what == "old":
            status, kind = 404, "application/json"
            body = json.dumps({"errcode": "M_UNRECOGNIZED", "error": ""}).encode()
        elif signed:
            assert self.headers["Authorization"].startswith("X-Matrix ")
            body = (
                b"--B\r\nContent-Type: application/json\r\n\r\n{}\r\n"
                b"--B\r\nContent-Type: application/octet-stream\r\n\r\n" + body + b"\r\n--B--\r\n"
            )
            kind = "multipart/mixed; boundary=B"
        self.send_response(status)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Connection", "close")
        self.end_headers()
        size = len(body) if what in ("new", "old") else len(body) // PIECES + 1
        for start in range(0, len(body), size):
            if start:
                time.sleep(PAUSE_S)
            self.wfile.write(body[start : start + size])
            if what == "dead":
                self.over.wait()
                return

    def log_message(self, *_: Any) -> None:
        pass


def tls(directory: Path) -> ssl.SSLContext:
    """A certificate that nobody signed; the Synapse here does not check."""
    key = ec.generate_private_key(ec.SECP256R1())
    name = x509.Name([x509.NameAttribute(x509.NameOID.COMMON_NAME, "127.0.0.1")])
    now = datetime.datetime.now(datetime.UTC)
    certificate = (
        x509.CertificateBuilder()
        .subject_name(name)
        .issuer_name(name)
        .public_key(key.public_key())
        .serial_number(x509.random_serial_number())
        .not_valid_before(now - datetime.timedelta(days=1))
        .not_valid_after(now + datetime.timedelta(days=1))
        .add_extension(
            x509.SubjectAlternativeName([x509.IPAddress(ipaddress.ip_address("127.0.0.1"))]),
            critical=False,
        )
        .sign(key, hashes.SHA256())
    )
    path = directory / "other.pem"
    path.write_bytes(
        key.private_bytes(
            serialization.Encoding.PEM,
            serialization.PrivateFormat.PKCS8,
            serialization.NoEncryption(),
        )
        + certificate.public_bytes(serialization.Encoding.PEM)
    )
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(path)
    return context


@pytest.fixture(scope="module")
def other(tmp_path_factory: pytest.TempPathFactory) -> Iterator[str]:
    """The name of the other server."""
    server = ThreadingHTTPServer(("127.0.0.1", 0), OtherServer)
    server.daemon_threads = True
    context = tls(tmp_path_factory.mktemp("other"))
    server.socket = context.wrap_socket(server.socket, server_side=True)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    yield f"127.0.0.1:{server.server_address[1]}"
    OtherServer.over.set()
    server.shutdown()


@pytest.fixture(scope="module")
def synapse(tmp_path_factory: pytest.TempPathFactory) -> Iterator[Server]:
    directory = tmp_path_factory.mktemp("remote_files")
    port = free_port()
    with SmtpSink() as smtp:
        config = write_config(directory, port, smtp.port)
        settings = json.loads(config.read_text()) | {
            "ip_range_blacklist": [],  # the other server is on this machine
            "federation_verify_certificates": False,
            "federation": {"client_timeout": f"{PATIENCE_S}s"},
            "remote_media_download_burst_count": ALLOWANCE,
            "remote_media_download_per_second": 1,
        }
        config.write_text(json.dumps(settings))
        with run_synapse(directory, port, [BASELINE, config]) as server:
            yield server


def fetch(synapse: Server, token: str, other: str, name: str) -> bytes | tuple[int, str]:
    """The file, or the status and the code of the refusal."""
    request = urllib.request.Request(  # noqa: S310 - always http://127.0.0.1
        f"{synapse.base}/_matrix/client/v1/media/download/{other}/{name}",
        headers={"Authorization": f"Bearer {token}"},
    )
    try:
        with urllib.request.urlopen(request, timeout=30) as response:  # noqa: S310
            content: bytes = response.read()
            return content
    except urllib.error.HTTPError as e:
        return e.code, json.loads(e.read())["errcode"]


def test_each_account_has_an_allowance_of_its_own(synapse: Server, other: str) -> None:
    alice, bob = dev_login(synapse, "files-alice"), dev_login(synapse, "files-bob")
    for name in ("new-2000-1", "old-2000-2"):
        assert fetch(synapse, alice, other, name) == file(name)
    refused = (429, "M_LIMIT_EXCEEDED")
    assert fetch(synapse, alice, other, "new-2000-3") == refused
    assert fetch(synapse, bob, other, "new-2000-3") == file("new-2000-3")
    # This server has it now, and nothing is fetched again.
    assert fetch(synapse, alice, other, "new-2000-3") == file("new-2000-3")


def test_a_slow_file_arrives(synapse: Server, other: str) -> None:
    started = time.monotonic()
    token = dev_login(synapse, "files-slow")
    assert fetch(synapse, token, other, "slow-100-1") == file("slow-100-1")
    assert time.monotonic() - started > PATIENCE_S


def test_a_dead_connection_is_given_up(synapse: Server, other: str) -> None:
    started = time.monotonic()
    token = dev_login(synapse, "files-dead")
    # Nobody hangs up here, so it is the silence that ends it.
    assert fetch(synapse, token, other, "dead-100-1") == (502, "M_UNKNOWN")
    assert time.monotonic() - started >= PATIENCE_S
