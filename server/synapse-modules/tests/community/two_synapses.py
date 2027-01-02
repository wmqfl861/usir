# SPDX-License-Identifier: AGPL-3.0-only
"""Two real servers that know each other, or more, for WP2's tests: ``wp2_synapse`` several
times, without containers, in a few seconds. tests/e2e/wp2 has the same on the development
environment, with PostgreSQL and the proxies, for every night.
"""

from __future__ import annotations

import http.client
import json
import re
import shutil
import signal
import sqlite3
import ssl
import subprocess
import time
from collections.abc import Iterator
from contextlib import contextmanager
from datetime import UTC, datetime, timedelta
from pathlib import Path
from typing import Any

from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec
from cryptography.x509.oid import NameOID
from signedjson.key import read_signing_keys
from signedjson.sign import sign_json
from wp2_synapse import Synapse, free_port, start, write_config

from tests.restores import AFTER_RESTORE

HS1, HS2, HS3 = "hs1.usir.test", "hs2.usir.test", "hs3.usir.test"


class Server:
    """One of them."""

    def __init__(self, directory: Path, name: str, tunables: dict[str, Any] | None = None) -> None:
        directory.mkdir(parents=True)
        self.name, self._directory, self._tunables = name, directory, tunables
        self._port, self.federation_port = free_port(), free_port()
        self.api = Synapse(f"http://127.0.0.1:{self._port}", directory / "homeserver.log")
        #: Where the others are.
        self.others: dict[str, str] = {}
        self._process: subprocess.Popen[bytes] | None = None
        self._backup: Path = directory / "backup"
        #: When it tries another one again. That one may just be starting
        #: (server/deploy/dev/synapse/common.yaml).
        self.federation: dict[str, Any] = {
            "destination_min_retry_interval": "2s",
            "destination_max_retry_interval": "30s",
        }
        _certificate(directory / "tls.pem")

    def start(self) -> None:
        config = write_config(self._directory, self._port, tunables=self._tunables)
        self._process = start(self._directory, self._reachable(config), self.api)

    def _reachable(self, path: Path) -> Path:
        """Add to the configuration what it takes to reach others and to be reached."""
        config = json.loads(path.read_text())
        config["server_name"] = self.name
        config["listeners"].append(
            {
                "port": self.federation_port,
                "bind_addresses": ["127.0.0.1"],
                "type": "http",
                "tls": True,
                "resources": [{"names": ["federation"], "compress": False}],
            }
        )
        pem = str(self._directory / "tls.pem")
        config |= {
            "tls_certificate_path": pem,
            "tls_private_key_path": pem,
            "federation_verify_certificates": False,
            "ip_range_whitelist": ["127.0.0.0/8", "::1/128"],
            "federation": self.federation,
        }
        # Of the other one everybody joins every room by themselves.
        config["rc_joins"]["local"] = config["rc_joins"]["remote"]
        known = {"module": "known_servers.KnownServers", "config": self.others}
        config["modules"].insert(0, known)
        path.write_text(json.dumps(config))
        return path

    def stop(self, *, how: signal.Signals = signal.SIGTERM) -> None:
        if self._process is not None:
            self._process.send_signal(how)
            self._process.wait(timeout=30)
            self._process = None

    def ask(self, other: Server, path: str) -> tuple[int, Any]:
        """What the other one answers to a question that this one signs."""
        with (self._directory / "signing.key").open() as file:
            [key] = read_signing_keys(file)
        question = {"method": "GET", "uri": path, "origin": self.name, "destination": other.name}
        key_id = f"{key.alg}:{key.version}"
        signature = sign_json(question, self.name, key)["signatures"][self.name][key_id]
        header = f'X-Matrix origin="{self.name}",key="{key_id}",sig="{signature}"'
        anything = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
        anything.check_hostname, anything.verify_mode = False, ssl.CERT_NONE
        there = http.client.HTTPSConnection(
            "127.0.0.1", other.federation_port, context=anything, timeout=30
        )
        there.request("GET", path, headers={"Authorization": header})
        with there.getresponse() as response:
            return response.status, json.load(response)

    # -- going back to a backup ----------------------------------------------------------

    def _database(self) -> list[Path]:
        return list(self._directory.glob("homeserver.db*"))

    def back_up(self) -> None:
        self.stop()
        self._backup.mkdir()
        for file in self._database():
            shutil.copy(file, self._backup)
        self.start()

    def bring_back(self) -> None:
        """What happened since ``back_up`` this server does not know."""
        self.stop()
        for file in self._database():
            file.unlink()
        shutil.copytree(self._backup, self._directory, dirs_exist_ok=True)
        with sqlite3.connect(self.api.database) as db:
            _after_restore(db)
        self.start()


def _after_restore(db: sqlite3.Connection) -> None:
    """What the deployment does to the module's tables. (SQLite goes on with every stream where
    the newest row is: a phone from before the restore would have to start anew.)"""
    script = AFTER_RESTORE.read_text(encoding="utf-8")
    db.execute(
        "CREATE TEMP TABLE events_stream_seq AS SELECT max(stream_ordering) AS last_value"
        " FROM events"
    )
    [communities] = re.findall(r"^UPDATE usir_community[^;]+;$", script, re.MULTILINE)
    [restores] = re.findall(r"^INSERT INTO usir_common_restores[^;]+;$", script, re.MULTILINE)
    now = str(int(time.time() * 1000))
    db.execute(communities)
    db.execute(restores.replace("(extract(epoch FROM now()) * 1000)::bigint", now))


def _certificate(path: Path) -> None:
    """Nobody checks it."""
    key = ec.generate_private_key(ec.SECP256R1())
    name = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, "localhost")])
    now = datetime.now(UTC)
    certificate = (
        x509.CertificateBuilder()
        .subject_name(name)
        .issuer_name(name)
        .public_key(key.public_key())
        .serial_number(x509.random_serial_number())
        .not_valid_before(now - timedelta(days=1))
        .not_valid_after(now + timedelta(days=1))
        .sign(key, hashes.SHA256())
    )
    path.write_bytes(
        key.private_bytes(
            serialization.Encoding.PEM,
            serialization.PrivateFormat.PKCS8,
            serialization.NoEncryption(),
        )
        + certificate.public_bytes(serialization.Encoding.PEM)
    )


@contextmanager
def servers(directory: Path, *names: str, **tunables: Any) -> Iterator[list[Server]]:
    """All of them are up until the block ends."""
    several = [Server(directory / name, name, tunables) for name in names]
    places = {one.name: f"localhost:{one.federation_port}" for one in several}
    for one in several:
        one.others = {name: place for name, place in places.items() if name != one.name}
    try:
        for one in several:
            one.start()
        yield several
    finally:
        for one in several:
            one.stop()
