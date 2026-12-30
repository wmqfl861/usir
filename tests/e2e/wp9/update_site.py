#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""The website, with an update for the app, for android_update.sh.

    python3 tests/e2e/wp9/update_site.py <empty directory> <domain of the website>
    python3 tests/e2e/wp9/update_site.py <directory> --key

The second prints the key that the app has to know, as ANDROID_RELEASE_KEY has it.

Listens on port 18450 of 127.0.0.1, with a certificate for the domain. What it offers is in the
file "offer" of the directory: the version code of an update and the path of its package. Two
addresses answer:

    /android/release.json    a list with this version (contracts/formats/android-release.md)
    /android/usir-1.x.0.apk  its package

The signature is by the placeholder of the release key, whose private half everybody can have
(contracts/constants.yaml). The first connection for a package breaks off in the middle, as
those of phones do.

system_ca.pem in the directory is to become a certificate authority of the phone's system: every
run makes a new one, and nothing prints its key. Prints "ready" once the website is open, then a
line per request, and runs until it is stopped.
"""

from __future__ import annotations

import base64
import hashlib
import json
import re
import ssl
import subprocess
import sys
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from https_servers import Certificates, Server

PORT = 18450
SEED = hashlib.sha256(b"usir placeholder android release key 12506504").digest()
# What PKCS #8 has before the seed of an Ed25519 key.
PKCS8 = bytes.fromhex("302e020100300506032b657004220420")


def canonical(fields: dict[str, object]) -> bytes:
    """Canonical JSON, for objects as simple as this list."""
    return json.dumps(fields, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode()


def base64url(content: bytes) -> str:
    return base64.urlsafe_b64encode(content).decode().rstrip("=")


def openssl(*args: str | Path) -> bytes:
    return subprocess.run(["openssl", *args], capture_output=True, check=True).stdout


def release_key(directory: Path) -> Path:
    key = directory / "release_key.der"
    key.write_bytes(PKCS8 + SEED)
    return key


def public_key(directory: Path) -> str:
    der = openssl("pkey", "-inform", "DER", "-in", release_key(directory), "-pubout", "-outform", "DER")
    return base64url(der[-32:])


def signed(fields: dict[str, object], directory: Path) -> bytes:
    key, message = release_key(directory), directory / "message"
    message.write_bytes(canonical(fields))
    signature = openssl("pkeyutl", "-sign", "-rawin", "-keyform", "DER", "-inkey", key, "-in", message)
    return canonical({**fields, "sig": base64url(signature)})


class Website:
    def __init__(self, directory: Path, domain: str) -> None:
        self.directory = directory
        self.domain = domain
        # The packages whose first connection has broken off.
        self.broken: set[str] = set()

    def offer(self) -> tuple[int, Path]:
        code, package = (self.directory / "offer").read_text().split()
        return int(code), Path(package)

    def list(self) -> bytes:
        code, package = self.offer()
        content = package.read_bytes()
        fields = {
            "v": 1,
            "ctx": "usir:android-release:v1",
            "version_code": code,
            "version_name": f"1.{code}.0",
            "url": f"https://{self.domain}/android/usir-1.{code}.0.apk",
            "sha256": hashlib.sha256(content).hexdigest(),
            "size": len(content),
            "min_version_code": 1,
            "notes": {"zh-Hans": "测试更新", "en": "A test of updates"},
            "ts": time.time_ns() // 1_000_000,
        }
        return signed(fields, self.directory)


def handler(website: Website) -> type[BaseHTTPRequestHandler]:
    class Handler(BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def do_GET(self) -> None:
            print(self.path, self.headers.get("Range", ""), flush=True)
            if self.path == "/android/release.json":
                self.answer(200, website.list())
            elif re.fullmatch(r"/android/usir-1\.\d+\.0\.apk", self.path):
                self.package(website.offer()[1])
            else:
                self.answer(404, b"")

        def answer(self, status: int, content: bytes, *headers: tuple[str, str]) -> None:
            self.send_response(status)
            for name, value in (*headers, ("Content-Length", str(len(content)))):
                self.send_header(name, value)
            self.end_headers()
            self.wfile.write(content)

        def package(self, path: Path) -> None:
            content = path.read_bytes()
            part = re.fullmatch(r"bytes=(\d+)-", self.headers.get("Range", ""))
            if part is not None:
                start = int(part[1])
                span = f"bytes {start}-{len(content) - 1}/{len(content)}"
                self.answer(206, content[start:], ("Content-Range", span))
            elif path.name in website.broken:
                self.answer(200, content)
            else:
                website.broken.add(path.name)
                self.send_response(200)
                self.send_header("Content-Length", str(len(content)))
                self.end_headers()
                self.wfile.write(content[: len(content) // 2])
                self.close_connection = True

        def log_message(self, *_: object) -> None:
            pass

    return Handler


def main() -> None:
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    directory, domain = Path(sys.argv[1]).resolve(), sys.argv[2]
    if domain == "--key":
        print(public_key(directory))
        return
    certificates = Certificates(directory)
    certificates.authority("system_ca")
    certificates.server(Server("website", PORT, issuer="system_ca", sends=(), names=f"DNS:{domain}"))
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(directory / "website.pem", directory / "website.key")
    http = ThreadingHTTPServer(("127.0.0.1", PORT), handler(Website(directory, domain)))
    http.daemon_threads = True
    http.socket = context.wrap_socket(http.socket, server_side=True)
    print("ready", flush=True)
    http.serve_forever()


if __name__ == "__main__":
    main()
