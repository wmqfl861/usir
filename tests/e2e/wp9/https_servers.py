#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""HTTPS servers with good and bad certificates, for android_https.sh.

    python3 tests/e2e/wp9/https_servers.py <empty directory>

Makes two certificate authorities and the servers' certificates in the
directory, with the openssl command, and serves each certificate on a port of
its own of 127.0.0.1, which is 10.0.2.2 for the Android emulator. Every run
makes new keys, and nothing prints them. The device needs two files:

    system_ca.pem   to become a certificate authority of the system
    user_ca.pem     to become one that the user of the device has installed

Each server answers the first request of a login, GET /_matrix/client/versions.
Prints "ready" once all of them listen, then a line per request with the name
of the server that got it, and runs until it is stopped.
"""

from __future__ import annotations

import datetime
import json
import ssl
import subprocess
import sys
import threading
from dataclasses import dataclass
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

ADDRESSES = "IP:10.0.2.2, IP:127.0.0.1"


@dataclass(frozen=True)
class Server:
    """A server, and the one thing that is wrong with its certificate."""

    name: str
    # The ports are the ones in app/integration_test/https_test.dart.
    port: int
    # The authority that signs the certificate; without one it signs itself.
    issuer: str | None = "intermediate"
    # The certificates it sends after its own.
    sends: tuple[str, ...] = ("intermediate",)
    names: str = ADDRESSES
    purpose: str = "serverAuth"
    valid_until: int = 30  # days from now


SERVERS = [
    Server("good", 18440),
    Server("other_name", 18441, names="IP:10.0.2.3, DNS:matrix.usir.invalid"),
    Server("expired", 18442, valid_until=-1),
    Server("self_signed", 18443, issuer=None, sends=()),
    Server("user_ca_only", 18444, issuer="user_ca", sends=()),
    # Has an intermediate of its own: Android remembers those it has seen.
    Server("no_intermediate", 18445, issuer="intermediate_not_sent", sends=()),
    Server("for_clients", 18446, purpose="clientAuth"),
]

# What Let's Encrypt puts in the certificates of most homeservers: where the
# revocation list is, and no OCSP server. Nobody answers at this address, as if
# the user's network blocked it.
REVOCATION = "crlDistributionPoints = URI:http://crl.usir.invalid/1.crl"

CONFIG = """\
[ca]
default_ca = signing
[signing]
database = index.txt
new_certs_dir = .
rand_serial = yes
unique_subject = no
default_md = sha256
policy = names
[names]
commonName = supplied
[req]
distinguished_name = none
[none]
[authority]
basicConstraints = critical, CA:true
keyUsage = critical, keyCertSign, cRLSign
subjectKeyIdentifier = hash
"""


class Certificates:
    """The keys and certificates in one directory: <name>.key and <name>.pem."""

    def __init__(self, directory: Path) -> None:
        self.directory = directory
        self.now = datetime.datetime.now(datetime.UTC)
        (directory / "openssl.cnf").write_text(CONFIG)
        (directory / "index.txt").touch()

    def authority(self, name: str, issuer: str | None = None) -> None:
        self._sign(name, issuer, "authority", self.now + datetime.timedelta(days=60))

    def server(self, server: Server) -> None:
        with (self.directory / "openssl.cnf").open("a") as config:
            config.write(
                f"[{server.name}]\n"
                "basicConstraints = critical, CA:false\n"
                "keyUsage = critical, digitalSignature\n"
                f"extendedKeyUsage = {server.purpose}\n"
                f"subjectAltName = {server.names}\n"
                f"{REVOCATION}\n"
            )
        until = self.now + datetime.timedelta(days=server.valid_until)
        self._sign(server.name, server.issuer, server.name, until)

    def _sign(self, name: str, issuer: str | None, extensions: str, until: datetime.datetime) -> None:
        subject = f"/CN=U-she test {name}"
        self._openssl("genpkey", "-algorithm", "EC", "-pkeyopt", "ec_paramgen_curve:P-256", "-out", f"{name}.key")
        self._openssl(
            *("req", "-config", "openssl.cnf", "-new", "-key", f"{name}.key", "-subj", subject, "-out", f"{name}.csr")
        )
        by = ("-cert", f"{issuer}.pem", "-keyfile", f"{issuer}.key") if issuer else ("-selfsign", "-keyfile", f"{name}.key")
        since = self.now - datetime.timedelta(days=30)
        self._openssl(
            *("ca", "-config", "openssl.cnf", "-batch", "-notext", "-in", f"{name}.csr", "-out", f"{name}.pem", *by),
            *("-extensions", extensions, "-startdate", f"{since:%Y%m%d%H%M%SZ}", "-enddate", f"{until:%Y%m%d%H%M%SZ}"),
        )

    def _openssl(self, *arguments: str) -> None:
        done = subprocess.run(["openssl", *arguments], cwd=self.directory, capture_output=True, text=True)
        if done.returncode != 0:
            sys.exit(f"openssl {arguments[0]} failed:\n{done.stderr}")


def serve(server: Server, directory: Path) -> None:
    class Handler(BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def do_GET(self) -> None:
            print(server.name, self.path, flush=True)
            known = self.path == "/_matrix/client/versions"
            body = json.dumps({"versions": ["v1.12"]} if known else {"errcode": "M_UNRECOGNIZED"}).encode()
            self.send_response(200 if known else 404)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, *_: object) -> None:
            pass

    chain = directory / f"{server.name}.chain.pem"
    chain.write_text("".join((directory / f"{name}.pem").read_text() for name in (server.name, *server.sends)))
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(chain, directory / f"{server.name}.key")
    http = ThreadingHTTPServer(("127.0.0.1", server.port), Handler)
    http.daemon_threads = True
    http.socket = context.wrap_socket(http.socket, server_side=True)
    threading.Thread(target=http.serve_forever, daemon=True).start()


def main() -> None:
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    directory = Path(sys.argv[1]).resolve()
    certificates = Certificates(directory)
    certificates.authority("system_ca")
    certificates.authority("user_ca")
    certificates.authority("intermediate", "system_ca")
    certificates.authority("intermediate_not_sent", "system_ca")
    for server in SERVERS:
        certificates.server(server)
    for server in SERVERS:
        serve(server, directory)
    print("ready", flush=True)
    threading.Event().wait()


if __name__ == "__main__":
    main()
