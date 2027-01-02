# SPDX-License-Identifier: AGPL-3.0-only
"""usir_synapse inside a real Synapse 1.167, on SQLite.

Starts a homeserver in a subprocess with ``UsirModule``, the development login module
and ``probe_module.ProbeModule``, then talks HTTP to it. Takes about ten seconds;
``python -m pytest -m "not integration"`` skips it.
"""

from __future__ import annotations

import base64
import datetime
import gzip
import hashlib
import hmac
import json
import os
import re
import socket
import sqlite3
import subprocess
import sys
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
from collections.abc import Iterator
from contextlib import contextmanager
from dataclasses import dataclass
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any

import pytest
from probe_module import (
    REJECTED_UPLOAD,
    SERVICE_INVITES,
    SLOW_LOGIN,
    STATE_SPAM_TYPE,
    TRIGGERS,
    load_callback_cases,
)

from tests.auth.sms_sink import SmsSink
from tests.auth.smtp_sink import SmtpSink
from tests.relay.fakes import CLI_PASSWORD, STATS_PASSWORD, FakeCli, FakeValkey, wait_until
from usir_synapse.auth import server_release
from usir_synapse.auth.updates import installed_release
from usir_synapse.common import signing
from usir_synapse.common.migrations import split_statements

pytestmark = pytest.mark.integration

MODULES_ROOT = Path(__file__).resolve().parents[2]
HERE = Path(__file__).resolve().parent
SECRET = "+64210000000"
SHARED_SECRET = "integration-test-only"
CHEAP_POW = {
    "auth.pow_memory_kib": 1024,
    "auth.pow_difficulty_key": 2,
    "auth.pow_difficulty_email": 2,
}
#: Test-only identity key (32 bytes of 0x2a) and admin link key (32 bytes of 0x2b).
IDENTITY_KEY = "KioqKioqKioqKioqKioqKioqKioqKioqKioqKioqKio="
ADMIN_LINK_KEY = "KysrKysrKysrKysrKysrKysrKysrKysrKysrKysrKys="
EMAIL = "integration.alice@example.org"
TURN_SECRET = "integration-turn-secret-0123"
SMS_TOKEN = "integration-sms-token"
#: China Mobile's service number, the usual example; the SMS goes to the test's webhook.
PHONE = "+8613800138000"
TURN_URIS = ["turn:127.0.0.1:3478?transport=udp", "turns:127.0.0.1:443?transport=tcp"]
OPERATOR = "integration.operator@example.org"
#: The app's client ID at each stand-in identity provider.
OIDC_CLIENT_IDS = {"google": "integration.apps.googleusercontent.com", "apple": "org.usir.app"}


@dataclass
class Server:
    base: str
    log: Path

    def request(
        self,
        method: str,
        path: str,
        body: Any = None,
        *,
        raw: bytes | None = None,
        headers: dict[str, str] | None = None,
        token: str | None = None,
    ) -> tuple[int, dict[str, Any], Any]:
        data = raw if raw is not None else (None if body is None else json.dumps(body).encode())
        all_headers = dict(headers or {})
        if body is not None:
            all_headers.setdefault("Content-Type", "application/json")
        if token:
            all_headers["Authorization"] = f"Bearer {token}"
        request = urllib.request.Request(  # noqa: S310 - always http://127.0.0.1
            self.base + path, data=data, method=method, headers=all_headers
        )
        try:
            with urllib.request.urlopen(request, timeout=30) as response:  # noqa: S310
                return response.status, dict(response.headers), json.loads(response.read() or b"{}")
        except urllib.error.HTTPError as e:
            return e.code, dict(e.headers), json.loads(e.read() or b"{}")


def free_port() -> int:
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return int(s.getsockname()[1])


def write_config(
    directory: Path,
    port: int,
    smtp_port: int,
    sms_port: int | None = None,
    idp: str | None = None,
    traffic: tuple[int, int] | None = None,
    releases: str | None = None,
) -> Path:
    from signedjson.key import generate_signing_key, write_signing_keys

    with open(directory / "signing.key", "w") as fh:
        write_signing_keys(fh, [generate_signing_key("test")])
    log_config = {
        "version": 1,
        "formatters": {"plain": {"format": "%(asctime)s %(name)s %(levelname)s %(message)s"}},
        "handlers": {
            "file": {
                "class": "logging.FileHandler",
                "filename": str(directory / "homeserver.log"),
                "formatter": "plain",
            }
        },
        "root": {"level": "DEBUG", "handlers": ["file"]},
        "loggers": {"synapse.storage.SQL": {"level": "INFO"}},
        "disable_existing_loggers": False,
    }
    (directory / "log.config").write_text(json.dumps(log_config))
    base_url = f"http://127.0.0.1:{port}"
    config = {
        "server_name": "hs1.usir.test",
        "public_baseurl": base_url + "/",
        "pid_file": str(directory / "homeserver.pid"),
        "listeners": [
            {
                "port": port,
                "bind_addresses": ["127.0.0.1"],
                "type": "http",
                "tls": False,
                "x_forwarded": False,
                "resources": [{"names": ["client"], "compress": False}],
            }
        ],
        "database": {"name": "sqlite3", "args": {"database": str(directory / "homeserver.db")}},
        "media_store_path": str(directory / "media"),
        "signing_key_path": str(directory / "signing.key"),
        "log_config": str(directory / "log.config"),
        "report_stats": False,
        "trusted_key_servers": [],
        "suppress_key_server_warning": True,
        "enable_registration": False,
        # Only for the password login that the login check must refuse.
        "registration_shared_secret": SHARED_SECRET,
        "rc_login": {
            "address": {"per_second": 1000, "burst_count": 1000},
            "account": {"per_second": 1000, "burst_count": 1000},
        },
        "modules": [
            {"module": "usir_synapse_dev.DevLoginModule", "config": {}},
            {
                "module": "usir_synapse.UsirModule",
                "config": {
                    "admin_api_base_url": base_url,
                    # Every test registers from 127.0.0.1.
                    "tunables": {**CHEAP_POW, "auth.registrations_per_hour": 50},
                    "relay": {"turn_shared_secret": TURN_SECRET, "uris": TURN_URIS},
                    "auth": {
                        "identity_key": IDENTITY_KEY,
                        "admin_link_key": ADMIN_LINK_KEY,
                        "email": {
                            "smtp_host": "127.0.0.1",
                            "smtp_port": smtp_port,
                            "smtp_security": "none",
                            "from": "U社 <codes@hs1.usir.test>",
                        },
                    },
                },
            },
            {
                "module": "probe_module.ProbeModule",
                "config": {
                    "service_localpart": "usir-service",
                    "admin_api_base_url": base_url,
                    "codes_at_once": True,
                },
            },
        ],
    }
    if sms_port is not None:
        usir = next(m for m in config["modules"] if m["module"] == "usir_synapse.UsirModule")
        usir["config"]["auth"]["sms"] = {
            "provider": "webhook",
            "url": f"http://127.0.0.1:{sms_port}/send",
            "token": SMS_TOKEN,
        }
    if traffic is not None:
        # The relay's statistics and command line: stand-ins in the test's process.
        usir = next(m for m in config["modules"] if m["module"] == "usir_synapse.UsirModule")
        usir["config"]["relay"]["traffic"] = {
            "stats": {"port": traffic[0], "password": STATS_PASSWORD},
            "cli": {"port": traffic[1], "password": CLI_PASSWORD},
        }
    if idp is not None:
        usir = next(m for m in config["modules"] if m["module"] == "usir_synapse.UsirModule")
        for provider, client_id in OIDC_CLIENT_IDS.items():
            usir["config"]["auth"][provider] = {
                "client_ids": [client_id],
                "issuer": f"{idp}/oidc/{provider}",
                "jwks_uri": f"{idp}/oidc/{provider}/jwks",
            }
    if releases is not None:
        usir = next(m for m in config["modules"] if m["module"] == "usir_synapse.UsirModule")
        usir["config"]["auth"]["updates"] = {"url": releases}
        usir["config"]["auth"]["operator_email"] = OPERATOR
        probe = next(m for m in config["modules"] if m["module"] == "probe_module.ProbeModule")
        probe["config"]["ask_for_updates_every_ms"] = 1000
        probe["config"]["write_letters_every_ms"] = 1000
        key = signing.public_key_of(Releases.SEED)
        probe["config"]["release_keys"] = [signing.b64url(key)]
    path = directory / "homeserver.yaml"
    path.write_text(json.dumps(config))  # JSON is YAML
    return path


@pytest.fixture(scope="module")
def smtp() -> Iterator[SmtpSink]:
    with SmtpSink() as sink:
        yield sink


@contextmanager
def run_synapse(directory: Path, port: int, configs: list[Path]) -> Iterator[Server]:
    """Synapse in a subprocess with these configuration files; later files win per key."""
    env = dict(os.environ, PYTHONPATH=os.pathsep.join([str(MODULES_ROOT), str(HERE)]))
    output = open(directory / "stdout.txt", "w")  # noqa: SIM115
    args = [sys.executable, "-m", "synapse.app.homeserver"]
    for config in configs:
        args += ["-c", str(config)]
    process = subprocess.Popen(  # noqa: S603
        args,
        cwd=directory,
        env=env,
        stdout=output,
        stderr=subprocess.STDOUT,
    )
    srv = Server(f"http://127.0.0.1:{port}", directory / "homeserver.log")
    try:
        deadline = time.monotonic() + 90
        while True:
            if process.poll() is not None:
                raise RuntimeError(
                    "Synapse exited:\n" + (directory / "stdout.txt").read_text()[-4000:]
                )
            try:
                with urllib.request.urlopen(srv.base + "/health", timeout=2):  # noqa: S310
                    break
            except OSError:
                if time.monotonic() > deadline:
                    raise RuntimeError("Synapse did not come up") from None
                time.sleep(0.25)
        yield srv
    finally:
        process.terminate()
        try:
            process.wait(timeout=20)
        except subprocess.TimeoutExpired:
            process.kill()
        output.close()


@pytest.fixture(scope="module")
def sms() -> Iterator[SmsSink]:
    with SmsSink() as sink:
        yield sink


@pytest.fixture(scope="module")
def idp() -> str:
    """WP0's Google and Apple stand-ins (server/deploy/dev/fakes/fakes.py) in this process."""
    import importlib.util

    path = MODULES_ROOT.parent / "deploy" / "dev" / "fakes" / "fakes.py"
    spec = importlib.util.spec_from_file_location("usir_dev_fakes", path)
    assert spec is not None and spec.loader is not None
    fakes = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(fakes)
    port = free_port()
    base = f"http://127.0.0.1:{port}"
    services = fakes.FakeServices(base)
    threading.Thread(
        target=fakes.serve, args=(services, "127.0.0.1", port, None), daemon=True
    ).start()
    deadline = time.monotonic() + 10
    while True:
        try:
            with urllib.request.urlopen(base + "/_fake/health", timeout=2):  # noqa: S310
                return base
        except OSError:
            if time.monotonic() > deadline:
                raise
            time.sleep(0.05)


class Releases:
    """The project's file with the newest release (contracts/formats/server-release.md).
    Answers as GitHub does: compressed, for Synapse's client asks for that. The project is
    this test, with a key of its own."""

    SEED = bytes(range(32))

    @classmethod
    def manifest(cls, release: int, security: int) -> bytes:
        manifest = {
            "ctx": server_release.CTX,
            "release": release,
            "security": security,
            "date": "2027-02-01",
            "commit": "0" * 40,
            "archive_sha256": "0" * 64,
            "archive_size": 1,
            "install_sha256": "0" * 64,
        }
        return signing.canonical_json(signing.sign(manifest, cls.SEED)) + b"\n"

    def __init__(self) -> None:
        self.body = self.manifest(installed_release().release, 0)
        #: The request line and the headers of each request.
        self.requests: list[tuple[str, dict[str, str]]] = []
        releases = self

        class Handler(BaseHTTPRequestHandler):
            def do_GET(self) -> None:
                releases.requests.append((self.requestline, dict(self.headers)))
                body = gzip.compress(releases.body)
                self.send_response(200)
                self.send_header("Content-Type", "text/plain; charset=utf-8")
                self.send_header("Content-Encoding", "gzip")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, format: str, *args: Any) -> None:
                pass

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.url = f"http://127.0.0.1:{self.server.server_port}/signed-release.json"
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    def answer(self, body: bytes) -> None:
        """From now on; returns when the module is done with it: it asks again only then."""
        self.body = body
        asked = len(self.requests)
        wait_until("the server to ask", lambda: len(self.requests) >= asked + 2, 15)


@pytest.fixture(scope="module")
def releases() -> Iterator[Releases]:
    files = Releases()
    yield files
    files.server.shutdown()
    files.server.server_close()


@pytest.fixture(scope="module")
def valkey() -> Iterator[FakeValkey]:
    stats = FakeValkey()
    yield stats
    stats.close()


@pytest.fixture(scope="module")
def turn_cli() -> Iterator[FakeCli]:
    cli = FakeCli()
    yield cli
    cli.close()


@pytest.fixture(scope="module")
def server(
    tmp_path_factory: pytest.TempPathFactory,
    smtp: SmtpSink,
    sms: SmsSink,
    idp: str,
    valkey: FakeValkey,
    turn_cli: FakeCli,
    releases: Releases,
) -> Iterator[Server]:
    directory = tmp_path_factory.mktemp("synapse")
    port = free_port()
    config = write_config(
        directory,
        port,
        smtp.port,
        sms.port,
        idp,
        traffic=(valkey.port, turn_cli.port),
        releases=releases.url,
    )
    with run_synapse(directory, port, [config]) as srv:
        yield srv


def dev_login(server: Server, localpart: str) -> str:
    """Development login, then the standard Matrix token login; returns an access token."""
    status, _, body = server.request(
        "POST", "/_usir/client/v1/auth/dev/login", {"localpart": localpart}
    )
    assert status == 200, body
    status, _, login = server.request(
        "POST", "/_matrix/client/v3/login", {"type": "m.login.token", "token": body["login_token"]}
    )
    assert status == 200, login
    assert login["user_id"] == f"@{localpart}:hs1.usir.test"
    return str(login["access_token"])


def test_dev_login_and_user_routes(server: Server) -> None:
    token = dev_login(server, "alice")
    status, _, body = server.request("GET", "/_usir/client/v1/probe/whoami", token=token)
    assert status == 200 and body["user_id"] == "@alice:hs1.usir.test" and body["device_id"]
    status, _, body = server.request("GET", "/_usir/client/v1/probe/whoami")
    assert (status, body["errcode"]) == (401, "M_MISSING_TOKEN")
    status, _, body = server.request("GET", "/_usir/client/v1/probe/whoami", token="nope")
    assert (status, body["errcode"]) == (401, "M_UNKNOWN_TOKEN")


def test_unknown_routes(server: Server) -> None:
    for path in ("/_usir/client/v1/nothing", "/_usir/public/v1", "/_usir/admin/v1/x/y"):
        status, _, body = server.request("GET", path)
        assert (status, body["errcode"]) == (404, "M_UNRECOGNIZED"), path
    status, _, body = server.request("GET", "/_usir/client/v1/auth/dev/login")
    assert (status, body["errcode"]) == (405, "M_UNRECOGNIZED")


def admin_cookie(server: Server, actor: str = "probe-operator") -> dict[str, str]:
    """A real admin session: a login link made with the link key, exchanged once."""
    from usir_synapse.auth.admin import AdminLinkKey, make_link_token

    token = make_link_token(
        AdminLinkKey.parse(ADMIN_LINK_KEY), "hs1.usir.test", actor, int(time.time() * 1000)
    )
    status, headers, body = server.request(
        "POST", "/_usir/admin/v1/session", {"v": 1, "link_token": token}
    )
    assert status == 200, body
    cookie = headers["Set-Cookie"]
    assert "HttpOnly" in cookie and "Secure" in cookie and "SameSite=strict" in cookie
    assert "Path=/_usir/admin/" in cookie
    # The same link again: used up.
    status, _, body = server.request(
        "POST", "/_usir/admin/v1/session", {"v": 1, "link_token": token}
    )
    assert (status, body["errcode"]) == (401, "USIR_ADMIN_SESSION_INVALID")
    return {"Cookie": cookie.split(";", 1)[0]}


def test_admin_session_and_its_checks(server: Server) -> None:
    path = "/_usir/admin/v1/probe/echo"
    status, _, body = server.request("POST", path, {"a": 1})
    assert (status, body["errcode"]) == (401, "USIR_ADMIN_SESSION_REQUIRED")
    cookie = admin_cookie(server)
    status, _, body = server.request("POST", path, {"a": 1}, headers=cookie)
    assert status == 200 and body == {"actor": "probe-operator", "body": {"a": 1}}
    status, _, body = server.request(
        "POST", path, {"a": 1}, headers={**cookie, "Origin": "https://evil.example"}
    )
    assert (status, body["errcode"]) == (403, "M_FORBIDDEN")
    status, _, body = server.request(
        "POST", path, raw=b"a=1", headers={**cookie, "Content-Type": "text/plain"}
    )
    assert (status, body["errcode"]) == (415, "M_NOT_JSON")
    bad = {"Cookie": "usir_admin_session=other"}
    status, _, body = server.request("POST", path, {"a": 1}, headers=bad)
    assert (status, body["errcode"]) == (401, "USIR_ADMIN_SESSION_INVALID")


def test_rate_limit_by_address(server: Server) -> None:
    results = [server.request("GET", "/_usir/public/v1/probe/limited") for _ in range(3)]
    assert [status for status, _, _ in results] == [200, 200, 429]
    _, headers, body = results[2]
    assert body["errcode"] == "M_LIMIT_EXCEEDED" and body["retry_after_ms"] > 0
    assert int(headers["Retry-After"]) >= 1


def test_admin_api_as_the_service_account(server: Server) -> None:
    token = dev_login(server, "bob")
    _, _, me = server.request("GET", "/_usir/client/v1/probe/whoami", token=token)
    status, _, body = server.request("GET", "/_usir/client/v1/probe/admin_api", token=token)
    assert status == 200, body
    assert me["device_id"] in body["devices"]
    assert body["destination"] is None  # never talked to hs2
    assert body["missing"] == 404


def test_relay_credentials(server: Server) -> None:
    status, _, info = server.request("GET", "/_usir/client/v1/server_info")
    assert info["relay"] == {"available": True, "max_file_bytes": 200 * 1024 * 1024}
    status, _, body = server.request("GET", "/_usir/client/v1/relay/credentials")
    assert (status, body["errcode"]) == (401, "M_MISSING_TOKEN")
    token = dev_login(server, "relay-user")
    status, _, body = server.request("GET", "/_usir/client/v1/relay/credentials", token=token)
    assert status == 200, body
    expiry, label = body["username"].split(":")
    assert abs(int(expiry) - time.time() - 3600) < 60
    assert "relay-user" not in label
    mac = hmac.new(TURN_SECRET.encode(), body["username"].encode(), hashlib.sha1).digest()
    assert body["password"] == base64.b64encode(mac).decode()
    assert body["uris"] == TURN_URIS


def test_the_daily_relay_cap(server: Server, valkey: FakeValkey, turn_cli: FakeCli) -> None:
    """Synapse's own thread hears coturn's reports; over the cap the module cancels the
    account's sessions from its own thread pool and refuses credentials."""
    assert valkey.subscribed.wait(30), "the module did not subscribe"
    token = dev_login(server, "relay-heavy")
    status, _, body = server.request("GET", "/_usir/client/v1/relay/credentials", token=token)
    assert status == 200, body
    username = body["username"]
    turn_cli.sessions["001000000000000007"] = username
    turn_cli.sessions["001000000000000008"] = "1797480000:someone-elses-label-xy"
    # The default cap is 2048 MiB, both directions together.
    channel = f"turn/realm/hs1.usir.test/user/{username}/allocation/001000000000000007/traffic"
    valkey.publish(channel, f"rcvp=9, rcvb={2047 * 1024 * 1024}, sentp=9, sentb={1024 * 1024}")
    deadline = time.monotonic() + 30  # counted within FLUSH_INTERVAL_MS (10 seconds)
    while not turn_cli.cancelled and time.monotonic() < deadline:
        time.sleep(0.2)
    assert turn_cli.cancelled == ["001000000000000007"]
    status, headers, refused = server.request(
        "GET", "/_usir/client/v1/relay/credentials", token=token
    )
    assert (status, refused["errcode"]) == (429, "USIR_RELAY_QUOTA_EXCEEDED")
    assert 0 < refused["retry_in_ms"] <= 86_400_000 and int(headers["Retry-After"]) >= 1
    status, _, _ = server.request(
        "GET", "/_usir/client/v1/relay/credentials", token=dev_login(server, "relay-light")
    )
    assert status == 200
    log = server.log.read_text(encoding="utf-8")
    assert username.split(":")[1] not in log and "001000000000000007" not in log


def test_the_service_account_is_exempt_from_rate_limits(server: Server) -> None:
    token = dev_login(server, "rate-probe")
    status, _, body = server.request(
        "POST", "/_usir/client/v1/probe/service_invites", {}, token=token
    )
    assert status == 200, body
    assert body == {"invited": SERVICE_INVITES}


def test_bodies_stay_out_of_the_log(server: Server) -> None:
    raw = b'{"localpart": "' + SECRET.encode() + b'", '
    status, _, body = server.request(
        "POST",
        "/_usir/client/v1/auth/dev/login",
        raw=raw,
        headers={"Content-Type": "application/json"},
    )
    assert (status, body["errcode"]) == (400, "M_NOT_JSON")
    time.sleep(0.2)
    log = server.log.read_text()
    assert "usir_synapse started" in log
    assert SECRET not in log
    for token_line in (line for line in log.splitlines() if "access token" in line.lower()):
        assert "syt_" not in token_line


def _without_error(body: dict[str, Any]) -> dict[str, Any]:
    return {key: value for key, value in body.items() if key != "error"}


def test_callback_rejections_answer_as_the_vectors_say(server: Server) -> None:
    """contracts/testvectors/errors/callback.json on the pinned Synapse.

    The response shape relies on Synapse behaviour that is not documented
    (contracts/errors/README.md): if this fails after a Synapse upgrade, change the
    contract and the vectors first.
    """
    cases = load_callback_cases()
    alice = dev_login(server, "callback-alice")
    dev_login(server, TRIGGERS["invite"])
    joiner = dev_login(server, TRIGGERS["join"])
    status, _, room = server.request(
        "POST", "/_matrix/client/v3/createRoom", {"preset": "public_chat"}, token=alice
    )
    assert status == 200, room
    rooms = f"/_matrix/client/v3/rooms/{urllib.parse.quote(room['room_id'])}"
    responses = {
        "create-room": server.request(
            "POST", "/_matrix/client/v3/createRoom", {"name": TRIGGERS["create-room"]}, token=alice
        ),
        "invite": server.request(
            "POST",
            f"{rooms}/invite",
            {"user_id": f"@{TRIGGERS['invite']}:hs1.usir.test"},
            token=alice,
        ),
        "join": server.request(
            "POST",
            f"/_matrix/client/v3/join/{urllib.parse.quote(room['room_id'])}",
            {},
            token=joiner,
        ),
        "send-message": server.request(
            "PUT", f"{rooms}/send/{TRIGGERS['send-message']}/txn1", {"a": 1}, token=alice
        ),
        "send-state": server.request(
            "PUT", f"{rooms}/state/{TRIGGERS['send-state']}/", {"a": 1}, token=alice
        ),
        "send-state-no-params": server.request(
            "PUT", f"{rooms}/state/{TRIGGERS['send-state-no-params']}/", {"a": 1}, token=alice
        ),
    }
    assert set(responses) == set(cases)
    for case_id, (status, _, body) in responses.items():
        case = cases[case_id]
        assert status == case["status"], (case_id, body)
        assert _without_error(body) == _without_error(case["response"]), case_id
        assert isinstance(body.get("error"), str), case_id


def test_the_callbacks_that_cannot_return_a_usir_code(server: Server) -> None:
    """The two exceptions contracts/errors/README.md names, so that a change shows."""
    alice = dev_login(server, "callback-bob")
    _, _, room = server.request("POST", "/_matrix/client/v3/createRoom", {}, token=alice)
    rooms = f"/_matrix/client/v3/rooms/{urllib.parse.quote(room['room_id'])}"
    # user_may_send_state_event: the USIR_ code and its parameter are dropped.
    status, _, body = server.request(
        "PUT", f"{rooms}/state/{STATE_SPAM_TYPE}/", {"a": 1}, token=alice
    )
    assert (status, _without_error(body)) == (403, {"errcode": "M_FORBIDDEN"})
    # check_media_file_for_spam: any rejection becomes 400 M_UNKNOWN.
    status, _, body = server.request(
        "POST",
        "/_matrix/media/v3/upload",
        raw=REJECTED_UPLOAD,
        headers={"Content-Type": "application/octet-stream"},
        token=alice,
    )
    assert (status, _without_error(body)) == (400, {"errcode": "M_UNKNOWN"})
    status, _, body = server.request(
        "POST",
        "/_matrix/media/v3/upload",
        raw=b"probe: accepted upload",
        headers={"Content-Type": "application/octet-stream"},
        token=alice,
    )
    assert status == 200 and body["content_uri"].startswith("mxc://hs1.usir.test/")


def test_an_event_through_the_admin_api(server: Server) -> None:
    alice = dev_login(server, "event-reader")

    def create_room() -> str:
        status, _, body = server.request("POST", "/_matrix/client/v3/createRoom", {}, token=alice)
        assert status == 200, body
        return str(body["room_id"])

    def send(room_id: str, text: str) -> str:
        path = f"/_matrix/client/v3/rooms/{urllib.parse.quote(room_id)}/send/m.room.message/{text}"
        status, _, body = server.request(
            "PUT", path, {"msgtype": "m.text", "body": text}, token=alice
        )
        assert status == 200, body
        return str(body["event_id"])

    room, other_room = create_room(), create_room()
    kept, redacted = send(room, "kept"), send(room, "taken-back")
    rooms = f"/_matrix/client/v3/rooms/{urllib.parse.quote(room)}"
    path = f"{rooms}/redact/{urllib.parse.quote(redacted)}/r1"
    status, _, body = server.request("PUT", path, {"reason": "oops"}, token=alice)
    assert status == 200, body
    cookie = admin_cookie(server, "probe-event")

    def event(room_id: str, event_id: str) -> Any:
        body = {"room_id": room_id, "event_id": event_id}
        status, _, answer = server.request(
            "POST", "/_usir/admin/v1/probe/event", body, headers=cookie
        )
        assert status == 200, answer
        return answer["event"]

    found = event(room, kept)
    assert (found["event_id"], found["room_id"]) == (kept, room)
    assert (found["sender"], found["content"]["body"]) == ("@event-reader:hs1.usir.test", "kept")
    gone = event(room, redacted)
    assert gone["content"] == {}  # pruned, as members see it
    assert gone["unsigned"]["redacted_because"]["content"]["reason"] == "oops"
    assert event(other_room, kept) is None  # Synapse's 404 M_UNKNOWN: not in that room
    assert event(room, "$unknown-event") is None  # Synapse's 404 M_NOT_FOUND


def test_media_through_the_admin_api(server: Server) -> None:
    content = b"probe: accepted upload"
    token = dev_login(server, "media-owner")
    status, _, body = server.request(
        "POST",
        "/_matrix/media/v3/upload",
        raw=content,
        headers={"Content-Type": "application/octet-stream"},
        token=token,
    )
    assert status == 200, body
    server_name, media_id = body["content_uri"].removeprefix("mxc://").split("/")
    cookie = admin_cookie(server, "probe-media")

    def media(action: str | None) -> Any:
        body = {"server_name": server_name, "media_id": media_id, "action": action}
        status, _, answer = server.request(
            "POST", "/_usir/admin/v1/probe/media", body, headers=cookie
        )
        assert status == 200, answer
        return answer["info"]

    info = media(None)
    assert info["user_id"] == "@media-owner:hs1.usir.test"
    assert (info["media_type"], info["media_length"]) == ("application/octet-stream", len(content))
    assert abs(info["created_ts"] - time.time() * 1000) < 60_000 and not info["quarantined"]
    assert media("quarantine")["quarantined"] is True
    assert media("unquarantine")["quarantined"] is False
    assert media("delete") is None  # Synapse's 404 M_NOT_FOUND for unknown media


# -- login through usir_synapse.auth ---------------------------------------------------

SEEDS = {
    key["id"]: key["seed"]
    for key in json.loads(
        (MODULES_ROOT.parents[1] / "contracts/testvectors/signing/ed25519.json").read_text()
    )["keys"]
}


ALNUM = frozenset("0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz")


def code_absent(code: str, text: str) -> bool:
    """Whether a code of digits is nowhere in ``text`` as a number of its own.

    The word of letters and digits around it decides. By chance the code can turn up
    inside a word that is no leak: a longer number (a port, a time); the six decimals of
    a number, as in the seconds Synapse logs for every database transaction at DEBUG
    (``[TXN END] {name-12} 0.000611 sec``, ``%f``: nearly all the six-digit numbers of
    this log, and #294's CI failed on ``000611``); or a hexadecimal number of eight
    digits or more, ``0x`` or not (``object at 0x7f706d352270``, ``guest-031748ba``).
    In any other word it counts: ``code000611``, ``v2.000611``, ``f000611``. So do
    decimals followed straight by a letter (``0.000611s``, ``12.000611Z``), as the word
    is more than the code: Synapse writes seconds so (``timeout %fs``) from milliseconds,
    whose last three decimals are zeros, which only a code ending in ``000`` can meet.
    """
    for word in re.finditer(r"[0-9A-Za-z]+", text):
        if code not in word.group():
            continue
        if re.fullmatch(r"[0-9]+", word.group()) and len(word.group()) > len(code):
            continue
        if word.group() == code and decimals_at(text, word.start()):
            continue
        if re.fullmatch(r"(?:0?[xX])?[0-9A-Fa-f]{8,}", word.group()):
            continue
        return False
    return True


def decimals_at(text: str, start: int) -> bool:
    """Whether the word at ``start`` follows a whole number and its point: ``12.``."""
    point = start - 1
    if point < 0 or text[point] != ".":
        return False
    first = point
    while first > 0 and text[first - 1].isascii() and text[first - 1].isdigit():
        first -= 1
    return first < point and (first == 0 or text[first - 1] not in ALNUM)


def test_a_code_counts_as_a_number_of_its_own_only() -> None:
    for text in (
        "synapse.storage.txn DEBUG [TXN END] {get_user_by_id-12} 0.000611 sec",
        "took 12.000611 s",
        "INFO Loaded module <usir_synapse.module.UsirModule object at 0x7f706d000611>",
        '"@probe-guest-000611ba:hs1.usir.test"',
        "port 10006110",
        "hash \\x7f000611abcdef",
    ):
        assert code_absent("000611", text), text
    for text in (
        "sent 000611 to the address",
        "code=000611.",
        '{"code": "000611"}',
        "000611",
        "verification code000611 sent",
        "otp:000611expires",
        "v2.000611",
        "id=f000611",
        "0x000611",
    ):
        assert not code_absent("000611", text), text


def request_waiting(server: Server, path: str, body: dict[str, Any]) -> tuple[int, Any]:
    """POST ``path``, waiting as the server says while the address's budget is used up.

    Every test asks from 127.0.0.1, so together they can use up what one address may
    ask for (for key logins 20 at once, then one every 2 seconds, challenges and
    signatures together); the limits themselves have their own tests. A request the
    limit refuses changes nothing, so the same one can be sent again.
    """
    for _ in range(20):
        status, _, answer = server.request("POST", path, body)
        if status != 429 or answer.get("errcode") != "M_LIMIT_EXCEEDED":
            break
        time.sleep(answer["retry_after_ms"] / 1000)
    return status, answer


def request_challenge(server: Server, path: str, body: dict[str, Any]) -> dict[str, Any]:
    status, answer = request_waiting(server, path, body)
    assert status == 200, answer
    return answer


def key_login(server: Server, seed_b64: str, *, register: bool) -> dict[str, Any]:
    """A key identity's login result: proof of work if registering, then the signature."""
    from usir_synapse.auth.pow import PowParams, solve
    from usir_synapse.common import signing

    seed = signing.b64url_decode(seed_b64)
    challenge = request_challenge(server, "/_usir/client/v1/auth/key/challenge", {"v": 1})
    signature = signing.sign(
        {
            "v": 1,
            "ctx": "usir:key-login:v1",
            "server_name": "hs1.usir.test",
            "challenge": challenge["challenge"],
            "ts": int(time.time() * 1000),
        },
        seed,
    )
    body: dict[str, Any] = {
        "v": 1,
        "public_key": signing.b64url(signing.public_key_of(seed)),
        "signature": signature,
    }
    if register:
        puzzle = request_challenge(
            server, "/_usir/client/v1/auth/challenge", {"v": 1, "method": "key"}
        )
        params = puzzle["params"]
        solution = solve(
            signing.b64url_decode(params["salt"]),
            PowParams(params["memory_kib"], params["iterations"], params["difficulty"]),
        )
        body["challenge"] = {
            "challenge_id": puzzle["challenge_id"],
            "solution": signing.b64url(solution),
        }
    status, result = request_waiting(server, "/_usir/client/v1/auth/key/verify", body)
    assert status == 200, result
    return result


def solved(server: Server, method: str) -> dict[str, str]:
    from usir_synapse.auth.pow import PowParams, solve
    from usir_synapse.common import signing

    puzzle = request_challenge(
        server, "/_usir/client/v1/auth/challenge", {"v": 1, "method": method}
    )
    params = puzzle["params"]
    solution = solve(
        signing.b64url_decode(params["salt"]),
        PowParams(params["memory_kib"], params["iterations"], params["difficulty"]),
    )
    return {"challenge_id": puzzle["challenge_id"], "solution": signing.b64url(solution)}


def email_code(server: Server, smtp: SmtpSink, address: str, path: str, **fields: Any) -> Any:
    """Ask for a code at ``path`` and take it from the SMTP sink: the answer and the code."""
    from email import message_from_bytes

    before = len(smtp.received)
    body = {"v": 1, "address": address, "challenge": solved(server, "email"), **fields}
    status, _, started = server.request("POST", f"/_usir/client/v1/auth/{path}", body)
    assert status == 200, started
    assert len(smtp.received) == before + 1  # sent before the answer
    envelope = smtp.received[-1]
    assert envelope.rcpt_to == [address]
    message = message_from_bytes(envelope.data)
    text = message.get_payload(decode=True).decode(message.get_content_charset())
    (code,) = set(re.findall(r"\b[0-9]{6}\b", text))
    return started, code


def email_login(server: Server, smtp: SmtpSink, address: str) -> dict[str, Any]:
    """Start, take the code from the SMTP sink, verify: a login result."""
    started, code = email_code(server, smtp, address, "email/start")
    body = {"v": 1, "session_id": started["session_id"], "code": code}
    status, _, result = server.request("POST", "/_usir/client/v1/auth/email/verify", body)
    assert status == 200, result
    return {**result, "_code": code}


def token_login(server: Server, result: dict[str, Any], **override: Any) -> tuple[int, Any]:
    body = {"type": "m.login.token", "token": result["login_token"]}
    body["device_id"] = result["device_id"]
    body.update(override)
    body = {k: v for k, v in body.items() if v is not None}
    status, _, login = server.request("POST", "/_matrix/client/v3/login", body)
    return status, login


def test_server_info(server: Server) -> None:
    status, _, info = server.request("GET", "/_usir/client/v1/server_info")
    assert status == 200
    assert info["server_name"] == "hs1.usir.test"
    methods = ["email", "phone", "google", "apple", "key"]
    assert info["registration"]["methods"] == methods
    assert info["registration"]["login_methods"] == methods
    assert info["registration"]["challenge"]["key"]["difficulty"] == 2


def test_the_operators_contact(server: Server) -> None:
    """In server_info, and where the Matrix specification has it, beside what Synapse has
    there itself."""
    support, for_clients = (f"/.well-known/matrix/{name}" for name in ("support", "client"))
    status, _, body = server.request("GET", support)
    assert (status, body["errcode"]) == (404, "M_NOT_FOUND")
    # Not at example.org, which the accounts in here are at: none of theirs may be in the database.
    contact = {"email": "ops@hs1.usir.test", "page": "https://hs1.usir.test/contact"}
    status, _, body = server.request(
        "PUT", "/_usir/admin/v1/contact", {"v": 1, **contact}, headers=admin_cookie(server)
    )
    assert (status, body) == (200, {"v": 1, **contact})
    assert server.request("GET", "/_usir/client/v1/server_info")[2]["contact"] == contact
    status, headers, body = server.request("GET", support)
    assert status == 200 and headers["Access-Control-Allow-Origin"] == "*"
    assert body == {
        "contacts": [{"email_address": "ops@hs1.usir.test", "role": "m.role.admin"}],
        "support_page": "https://hs1.usir.test/contact",
    }
    status, _, body = server.request("GET", for_clients)
    assert (status, body) == (200, {"m.homeserver": {"base_url": server.base + "/"}})


def test_key_identity_registers_logs_in_and_takes_over(server: Server) -> None:
    first = key_login(server, SEEDS["key1"], register=True)
    assert first["user_id"] == "@kntpzws6lmootdoeeopwrjolmhcwhysu4:hs1.usir.test"
    assert first["new_account"] is True and first["takeover_required"] is False
    status, login = token_login(server, first)
    assert status == 200, login
    assert login["user_id"] == first["user_id"] and login["device_id"] == first["device_id"]
    old_token = login["access_token"]
    # A key identity starts with no name, and never the account ID (R07-30): Synapse falls back
    # to the localpart only when the display name is None, and we register with "". With no
    # profile row the whole-profile lookup answers 404 "no row" (a client reads that as "no
    # name"); before this fix it was 200 {"displayname": "<account ID>"}.
    status, _, profile = server.request(
        "GET", f"/_matrix/client/v3/profile/{first['user_id']}", token=old_token
    )
    assert status == 404, profile
    assert first["user_id"].split(":", 1)[0][1:] not in json.dumps(profile)
    # The same token again: used up.
    assert token_login(server, first)[0] == 403

    second = key_login(server, SEEDS["key1"], register=False)
    assert second["new_account"] is False and second["takeover_required"] is True
    status, login = token_login(server, second)
    assert status == 200, login
    new_token = login["access_token"]
    status, _, seen = server.request(
        "GET", "/_usir/client/v1/auth/takeover/status", token=old_token
    )
    assert status == 200
    assert (seen["state"], seen["new_device_id"]) == ("pending", second["device_id"])
    status, _, body = server.request(
        "POST", "/_usir/client/v1/auth/takeover/complete", {"v": 1}, token=new_token
    )
    assert status == 200, body
    status, _, body = server.request("GET", "/_matrix/client/v3/account/whoami", token=old_token)
    assert (status, body["errcode"]) == (401, "M_UNKNOWN_TOKEN")
    status, _, body = server.request("GET", "/_matrix/client/v3/account/whoami", token=new_token)
    assert status == 200 and body["device_id"] == second["device_id"]


#: Keys of a key identity of these tests only (not test vectors): before and after.
ROTATION_SEEDS = (bytes(range(100, 132)), bytes(range(140, 172)))


def rotation_proof(prev: bytes, new: bytes) -> dict[str, Any]:
    """A rotation statement from ``prev`` to ``new`` (signed by ``prev``) inside the proof
    of possession of ``new`` (signed by ``new``) for this server, now."""
    from usir_synapse.common import signing

    now = int(time.time() * 1000)
    statement = signing.sign(
        {
            "v": 1,
            "ctx": "usir:key-rotation:v1",
            "prev_key": signing.b64url(signing.public_key_of(prev)),
            "new_key": signing.b64url(signing.public_key_of(new)),
            "ts": now - now % 86_400_000,
        },
        prev,
    )
    unsigned = {
        "v": 1,
        "ctx": "usir:key-rotation-proof:v1",
        "server_name": "hs1.usir.test",
        "rotation": statement,
        "ts": now,
    }
    return signing.sign(unsigned, new)


def test_a_key_rotation_logs_the_other_devices_out(server: Server) -> None:
    """Synapse logs out every device but the one that rotated, cancels the takeover and
    refuses the login token the old key got; the old key is refused, the new one works."""
    from usir_synapse.common import signing

    old, new = (signing.b64url(seed) for seed in ROTATION_SEEDS)
    first = key_login(server, old, register=True)
    status, login = token_login(server, first)
    assert status == 200, login
    phone = login["access_token"]
    # Someone holding the old seed logs in on another device (a takeover starts) and
    # verifies once more without using the login token yet.
    status, login = token_login(server, key_login(server, old, register=False))
    assert status == 200, login
    other = login["access_token"]
    unused = key_login(server, old, register=False)

    proof = rotation_proof(*ROTATION_SEEDS)
    path = "/_usir/client/v1/auth/key/rotate"
    status, _, body = server.request("POST", path, {"v": 1, "proof": proof}, token=phone)
    assert (status, body) == (200, {"v": 1})

    whoami = "/_matrix/client/v3/account/whoami"
    status, _, body = server.request("GET", whoami, token=other)
    assert (status, body["errcode"]) == (401, "M_UNKNOWN_TOKEN")
    status, _, body = server.request("GET", whoami, token=phone)
    assert (status, body["user_id"]) == (200, first["user_id"])
    status, _, body = server.request("GET", "/_usir/client/v1/auth/takeover/status", token=phone)
    assert (status, body) == (200, {"v": 1, "state": "none"})
    status, body = token_login(server, unused)
    assert (status, body["errcode"]) == (403, "USIR_AUTH_LOGIN_NOT_ALLOWED")
    # A retry finds the rotation done.
    status, _, body = server.request("POST", path, {"v": 1, "proof": proof}, token=phone)
    assert (status, body["errcode"]) == (409, "USIR_AUTH_KEY_ROTATION_CONFLICT")

    challenge = request_challenge(server, "/_usir/client/v1/auth/key/challenge", {"v": 1})
    seed = ROTATION_SEEDS[0]
    signature = signing.sign(
        {
            "v": 1,
            "ctx": "usir:key-login:v1",
            "server_name": "hs1.usir.test",
            "challenge": challenge["challenge"],
            "ts": int(time.time() * 1000),
        },
        seed,
    )
    body = {
        "v": 1,
        "public_key": signing.b64url(signing.public_key_of(seed)),
        "signature": signature,
    }
    status, refused = request_waiting(server, "/_usir/client/v1/auth/key/verify", body)
    assert (status, refused["errcode"]) == (401, "USIR_AUTH_KEY_SUPERSEDED")
    later = key_login(server, new, register=False)
    assert (later["user_id"], later["new_account"]) == (first["user_id"], False)
    assert later["takeover_required"] is True


def test_email_codes_register_and_log_in(server: Server, smtp: SmtpSink) -> None:
    first = email_login(server, smtp, EMAIL)
    assert first["new_account"] is True and first["takeover_required"] is False
    status, login = token_login(server, first)
    assert status == 200, login
    assert login["user_id"] == first["user_id"]
    # A fresh account has no display name — above all not the account ID (R07-30). No profile
    # row means the lookup is 404 "no row"; before this fix it was 200 {"displayname": "<ID>"}.
    status, _, profile = server.request(
        "GET", f"/_matrix/client/v3/profile/{first['user_id']}", token=login["access_token"]
    )
    assert status == 404, profile
    assert first["user_id"].split(":", 1)[0][1:] not in json.dumps(profile)

    other = email_login(server, smtp, "integration.bob@example.org")
    assert other["user_id"] != first["user_id"]

    # Neither the addresses nor the codes reach Synapse's log or the database file.
    log = server.log.read_text(encoding="utf-8", errors="replace")
    for secret in (EMAIL, "integration.bob", "example.org"):
        assert secret not in log, secret
    assert code_absent(first["_code"], log) and code_absent(other["_code"], log)
    for path in server.log.parent.glob("homeserver.db*"):  # with -wal and -journal files
        database = path.read_bytes()
        assert b"example.org" not in database, path
        assert b"integration.alice" not in database, path


def phone_login(server: Server, sms: SmsSink, number: str) -> dict[str, Any]:
    """Start, take the code from the SMS webhook, verify: a login result."""
    import re

    before = len(sms.received)
    body = {"v": 1, "address": number, "challenge": solved(server, "phone")}
    status, _, started = server.request("POST", "/_usir/client/v1/auth/phone/start", body)
    assert status == 200, started
    assert len(sms.received) == before + 1  # sent before the answer
    posted = sms.received[-1]
    assert posted.path == "/send"
    assert posted.headers["authorization"] == f"Bearer {SMS_TOKEN}"
    assert posted.headers["content-type"] == "application/json"
    assert posted.body["to"] == number
    (code,) = set(re.findall(r"\b[0-9]{6}\b", posted.body["text"]))
    assert posted.body["text"].startswith("【U社】验证码 ")
    body = {"v": 1, "session_id": started["session_id"], "code": code}
    status, _, result = server.request("POST", "/_usir/client/v1/auth/phone/verify", body)
    assert status == 200, result
    return {**result, "_code": code}


def test_sms_codes_register_and_log_in(server: Server, sms: SmsSink) -> None:
    status, _, info = server.request("GET", "/_usir/client/v1/server_info")
    assert "phone" in info["registration"]["methods"]
    first = phone_login(server, sms, PHONE)
    assert first["new_account"] is True
    # A provider that does not take the message: 502. (The number waits its minute.)
    sms.fail_count = 1
    other = "+8613800138001"
    body = {"v": 1, "address": other, "challenge": solved(server, "phone")}
    status, _, failed = server.request("POST", "/_usir/client/v1/auth/phone/start", body)
    assert (status, failed["errcode"]) == (502, "USIR_AUTH_DELIVERY_FAILED")
    assert phone_login(server, sms, "+8613800138002")["user_id"] != first["user_id"]
    time.sleep(0.2)
    log = server.log.read_text()
    assert "sent a code by phone" in log
    for secret in (PHONE, PHONE[3:], other[3:], "13800138002", SMS_TOKEN):
        assert secret not in log, secret
    assert code_absent(first["_code"], log)


def oidc_login(
    server: Server,
    idp: str,
    provider: str,
    sub: str,
    *,
    register: bool,
    server_name: str = "hs1.usir.test",
) -> tuple[int, dict[str, Any]]:
    """oidc/nonce, a token from the stand-in with the nonce for ``server_name``, oidc/<provider>."""
    from usir_synapse.auth.oidc import oidc_nonce
    from usir_synapse.common import signing

    status, _, answer = server.request(
        "POST", "/_usir/client/v1/auth/oidc/nonce", {"v": 1, "provider": provider}
    )
    assert status == 200, answer
    nonce = oidc_nonce(signing.b64url_decode(answer["server_nonce"]), server_name)
    claims = {"sub": sub, "aud": OIDC_CLIENT_IDS[provider], "nonce": nonce, "email": EMAIL}
    request = urllib.request.Request(  # noqa: S310 - the stand-in on 127.0.0.1
        f"{idp}/_fake/oidc/{provider}/id_token",
        data=json.dumps(claims).encode(),
        headers={"Content-Type": "application/json"},
        method="POST",
    )
    with urllib.request.urlopen(request, timeout=10) as response:  # noqa: S310
        token = json.loads(response.read())["id_token"]
    body: dict[str, Any] = {"v": 1, "id_token": token, "server_nonce": answer["server_nonce"]}
    if register:
        body["challenge"] = solved(server, provider)
    status, _, result = server.request("POST", f"/_usir/client/v1/auth/oidc/{provider}", body)
    return status, {**result, "_token": token}


def test_google_and_apple_register_and_log_in(server: Server, idp: str) -> None:
    for provider in ("google", "apple"):
        sub = f"integration-{provider}-1"
        status, first = oidc_login(server, idp, provider, sub, register=True)
        assert status == 200, first
        assert first["new_account"] is True and first["takeover_required"] is False
        status, login = token_login(server, first)
        assert status == 200, login
        assert login["user_id"] == first["user_id"]
        # Again: the same account, no puzzle, and the new device takes over.
        status, second = oidc_login(server, idp, provider, sub, register=False)
        assert status == 200, second
        assert second["user_id"] == first["user_id"]
        assert second["new_account"] is False and second["takeover_required"] is True
        # A token made for another server is refused here.
        status, other = oidc_login(
            server, idp, provider, f"{sub}-hs2", register=True, server_name="hs2.usir.test"
        )
        assert (status, other["errcode"]) == (401, "USIR_AUTH_OIDC_NONCE_MISMATCH")
        time.sleep(0.2)
        log = server.log.read_text()
        assert "fetched 1 " + provider + " signing keys" in log
        for secret in (sub, first["_token"], second["_token"]):
            assert secret not in log


def test_admin_api_invite_codes_and_config(server: Server) -> None:
    cookie = admin_cookie(server, "ak")
    status, _, invite = server.request(
        "POST", "/_usir/admin/v1/invite_codes", {"v": 1, "max_uses": 2}, headers=cookie
    )
    assert status == 200, invite
    assert invite["uses"] == 0 and invite["max_uses"] == 2
    status, _, page = server.request("GET", "/_usir/admin/v1/invite_codes", headers=cookie)
    assert status == 200 and invite["code"] in [item["code"] for item in page["items"]]
    status, _, config = server.request("GET", "/_usir/admin/v1/config", headers=cookie)
    assert status == 200
    required = config["values"]["auth.invite_code_required"]
    assert (required["value"], required["default"], required["type"]) == (False, False, "boolean")
    status, _, config = server.request(
        "PATCH",
        "/_usir/admin/v1/config",
        {"v": 1, "values": {"auth.pow_difficulty_email": 3}},
        headers=cookie,
    )
    assert status == 200 and config["values"]["auth.pow_difficulty_email"]["value"] == 3
    status, _, info = server.request("GET", "/_usir/client/v1/server_info")
    assert info["registration"]["challenge"]["email"]["difficulty"] == 3  # at once
    status, _, config = server.request(
        "PATCH",
        "/_usir/admin/v1/config",
        {"v": 1, "values": {"auth.pow_difficulty_email": 2}},
        headers=cookie,
    )
    assert status == 200
    status, _, body = server.request(
        "DELETE", f"/_usir/admin/v1/invite_codes/{invite['code']}", headers=cookie
    )
    assert status == 200, body
    status, _, body = server.request("DELETE", "/_usir/admin/v1/session", headers=cookie)
    assert status == 200
    status, _, body = server.request("GET", "/_usir/admin/v1/config", headers=cookie)
    assert (status, body["errcode"]) == (401, "USIR_ADMIN_SESSION_INVALID")

    # The governance log has that login and its logout, with one number, and the login of who
    # reads it now; not the second try with either link.
    status, _, log = server.request(
        "GET", "/_usir/admin/v1/actions?kind=session", headers=admin_cookie(server, "bea")
    )
    assert status == 200, log
    now, end, start = log["items"][:3]
    assert [(item["actor"], item["action"]) for item in (now, end, start)] == [
        ("bea", "session.start"),
        ("ak", "session.end"),
        ("ak", "session.start"),
    ]
    assert start["target"] == end["target"] != now["target"]


def admin_cli(server: Server, *argv: str) -> subprocess.CompletedProcess[str]:
    """``usir-admin -c homeserver.yaml ...``, as the deployer runs it on the server."""
    config = server.log.parent / "homeserver.yaml"
    return subprocess.run(  # noqa: S603
        [sys.executable, "-m", "usir_synapse.auth.admin_cli", "-c", str(config), *argv],
        capture_output=True,
        text=True,
        timeout=60,
        cwd=MODULES_ROOT,
        check=False,
    )


def test_admin_command_line(server: Server) -> None:
    result = admin_cli(server, "link", "--name", "ak")
    assert result.returncode == 0, result.stderr
    url = result.stdout.strip()
    assert url.startswith(server.base + "/admin/#link=")
    link = {"v": 1, "link_token": url.split("#link=", 1)[1]}
    status, _, body = server.request("POST", "/_usir/admin/v1/session", link)
    assert status == 200, body

    result = admin_cli(server, "invite", "create", "--max-uses", "2", "--days", "1", "--json")
    assert result.returncode == 0, result.stderr
    invite = json.loads(result.stdout)
    assert (invite["uses"], invite["max_uses"]) == (0, 2)
    result = admin_cli(server, "invite", "list")
    assert f"{invite['code']}  已用 0/2  到期 " in result.stdout, result.stderr

    result = admin_cli(server, "config", "set", "auth.pow_difficulty_email=3")
    assert result.stdout.startswith("auth.pow_difficulty_email = 3"), result.stderr
    _, _, info = server.request("GET", "/_usir/client/v1/server_info")
    assert info["registration"]["challenge"]["email"]["difficulty"] == 3
    result = admin_cli(server, "config", "set", "auth.pow_difficulty_email=99")
    assert result.returncode == 1 and "400 M_INVALID_PARAM" in result.stderr
    result = admin_cli(server, "config", "set", "auth.pow_difficulty_email=2")
    assert result.returncode == 0, result.stderr
    result = admin_cli(server, "config", "get", "auth.pow_difficulty_email", "--json")
    assert json.loads(result.stdout)["auth.pow_difficulty_email"]["value"] == 2

    result = admin_cli(server, "call", "GET", "/session", "--name", "ops")
    assert json.loads(result.stdout)["actor"] == "ops", result.stderr
    result = admin_cli(server, "invite", "revoke", invite["code"])
    assert result.returncode == 0, result.stderr
    assert "已撤销" in admin_cli(server, "invite", "list").stdout

    # Somebody else may have got in: nobody stays logged in, and no link of before lets
    # anybody in again.
    cookie = admin_cookie(server)
    unused = admin_cli(server, "link", "--name", "ak").stdout.strip()
    result = admin_cli(server, "logout-operators")
    assert result.returncode == 0, result.stderr
    assert re.match(r"已经结束 [1-9][0-9]* 个后台登录\n", result.stdout), result.stdout
    status, _, body = server.request("GET", "/_usir/admin/v1/session", headers=cookie)
    assert (status, body["errcode"]) == (401, "USIR_ADMIN_SESSION_INVALID")
    link = {"v": 1, "link_token": unused.split("#link=", 1)[1]}
    status, _, body = server.request("POST", "/_usir/admin/v1/session", link)
    assert (status, body["errcode"]) == (401, "USIR_ADMIN_SESSION_INVALID")
    status, _, page = server.request(
        "GET", "/_usir/admin/v1/sessions", headers=admin_cookie(server)
    )
    assert [(item["actor"], item["current"]) for item in page["items"]] == [
        ("probe-operator", True)
    ]

    # Every command logged out again.
    database = sqlite3.connect(server.log.parent / "homeserver.db")
    try:
        rows = database.execute(
            "SELECT COUNT(*) FROM usir_auth_admin_sessions WHERE actor IN ('cli', 'ops')"
        ).fetchall()
    finally:
        database.close()
    assert rows == [(0,)]


def letters_to_the_operator(smtp: SmtpSink, subject: str) -> list[str]:
    """The texts of the emails to the operator with ``subject`` in their subject."""
    from email import message_from_bytes
    from email.header import decode_header, make_header

    texts = []
    for envelope in smtp.received:
        message = message_from_bytes(envelope.data)
        if subject in str(make_header(decode_header(message["Subject"]))):
            assert envelope.rcpt_to == [OPERATOR]
            texts.append(message.get_payload(decode=True).decode(message.get_content_charset()))
    return texts


def test_the_operator_hears_of_new_reports(server: Server, smtp: SmtpSink) -> None:
    def letters(subject: str) -> list[str]:
        return letters_to_the_operator(smtp, f"{subject} on your U社 server")

    def letter_after(reason: str, subject: str) -> str:
        """What comes after a report through the app's API."""
        before = len(letters(subject))
        target = {"server_name": "elsewhere.usir.test", "space_id": "!" + "s" * 43}
        body = {
            "v": 1,
            "target": {"kind": "community", "community": target},
            "reason": reason,
            "comment": "integration comment",
            "forward": False,
        }
        status, _, answer = server.request(
            "POST", "/_usir/client/v1/reports", body, token=dev_login(server, "letters.reporter")
        )
        assert status == 200, answer
        wait_until("a letter", lambda: len(letters(subject)) > before, 15)
        return letters(subject)[-1]

    assert letters("New reports") == []
    text = letter_after("harassment", "New reports")
    today = datetime.datetime.now(datetime.UTC).date().isoformat()
    assert f"hs1.usir.test 上有 1 条举报等着处理，最早的一条是 {today}（UTC）收到的。" in text
    for said in ("letters.reporter", "elsewhere", "harassment", "integration comment"):
        assert said not in text
    text = letter_after("minors", "Urgent reports")
    assert "上有 2 条举报" in text
    assert "其中 1 条的理由是“伤害未成年人”" in text
    assert OPERATOR not in server.log.read_text()


def test_the_operator_hears_of_a_security_update(
    server: Server, smtp: SmtpSink, releases: Releases
) -> None:
    def updates() -> dict[str, Any]:
        status, _, body = server.request("GET", "/_usir/admin/v1/updates", headers=cookie)
        assert status == 200, body
        return dict(body)

    def emails() -> list[str]:
        return letters_to_the_operator(smtp, "Security update for your U社 server")

    cookie = admin_cookie(server)
    own = installed_release()
    latest = releases.body
    releases.answer(latest)
    known = updates()
    assert known.pop("checked_ts") > 0
    assert known == {"v": 1, "release": own.release, "date": own.date, "checking": True}

    newest = own.release + 1
    newer = releases.manifest(newest, newest)
    releases.answer(newer + b" " * server_release.MAX_BYTES)
    assert "newer" not in updates()
    assert emails() == []
    assert "no answer about newer versions: ResponseTooLarge" in server.log.read_text()

    releases.answer(newer)
    assert updates()["newer"] == {"release": newest, "date": "2027-02-01", "security": True}
    (text,) = emails()
    assert "sudo usir-admin upgrade" in text
    assert OPERATOR not in server.log.read_text()

    # What the project's host gets to see: nothing that says whose request it is.
    seen = {(line, *sorted(headers.items())) for line, headers in releases.requests}
    host = urllib.parse.urlsplit(releases.url).netloc
    assert seen == {
        (
            "GET /signed-release.json HTTP/1.1",
            ("Accept", "application/json"),
            ("Accept-Encoding", "gzip"),
            ("Host", host),
            ("User-Agent", "usir-server"),
        )
    }
    releases.answer(latest)


def test_a_login_passphrase(server: Server, smtp: SmtpSink) -> None:
    address, passphrase = "integration.guarded@example.org", "三号仓库的 blue kettle"
    first = email_login(server, smtp, address)
    status, login = token_login(server, first)
    assert status == 200, login
    path, token = "/_usir/client/v1/auth/login_guard", str(login["access_token"])
    state = {"v": 1, "available": True, "enabled": False}
    assert server.request("GET", path, token=token)[::2] == (200, state)
    body = {"v": 1, "passphrase": passphrase}
    assert server.request("PUT", path, body)[0] == 401
    # Someone else who gets the codes is logging in: setting one logs that device out.
    status, login = token_login(server, email_login(server, smtp, address))
    assert status == 200, login
    other, takeover = str(login["access_token"]), "/_usir/client/v1/auth/takeover/status"
    assert server.request("GET", takeover, token=token)[2]["state"] == "pending"
    assert server.request("PUT", path, body, token=token)[::2] == (200, {"v": 1})
    assert server.request("GET", takeover, token=token)[2] == {"v": 1, "state": "none"}
    whoami = "/_matrix/client/v3/account/whoami"
    status, _, refused = server.request("GET", whoami, token=other)
    assert (status, refused["errcode"]) == (401, "M_UNKNOWN_TOKEN")
    assert server.request("GET", whoami, token=token)[0] == 200

    # A code alone no longer logs in; the same code with the passphrase does.
    started, code = email_code(server, smtp, address, "email/start")
    verify = {"v": 1, "session_id": started["session_id"], "code": code}
    url = "/_usir/client/v1/auth/email/verify"
    status, answer = request_waiting(server, url, verify)
    assert (status, answer["errcode"]) == (401, "USIR_AUTH_LOGIN_GUARD_REQUIRED")
    status, answer = request_waiting(server, url, {**verify, "login_guard": passphrase.upper()})
    assert (status, _refusal(answer)) == (
        401,
        {"errcode": "USIR_AUTH_LOGIN_GUARD_INVALID", "retry_in_ms": 0},
    )
    status, again = request_waiting(server, url, {**verify, "login_guard": passphrase})
    assert (status, again.get("user_id")) == (200, first["user_id"]), again

    # Changing it takes a second verification, and voids the login not finished yet.
    started, code = email_code(
        server,
        smtp,
        address,
        "reauth/start",
        purpose="login_guard",
        method="email",
        user_id=first["user_id"],
    )
    verify = {"v": 1, "reauth_id": started["reauth_id"], "code": code}
    status, answer = request_waiting(server, "/_usir/client/v1/auth/reauth/verify", verify)
    assert status == 200, answer
    changed = {"v": 1, "passphrase": "another passphrase"}
    status, _, refused = server.request("PUT", path, changed, token=token)
    assert (status, refused["errcode"]) == (401, "USIR_AUTH_REAUTH_INVALID")
    changed["credential"] = answer["credential"]
    assert server.request("PUT", path, changed, token=token)[0] == 200
    assert token_login(server, again)[0] == 403

    # DELETE has a body; without a valid credential nothing goes.
    status, _, refused = server.request("DELETE", path, {"v": 1, "credential": "x"}, token=token)
    assert (status, refused["errcode"]) == (401, "USIR_AUTH_REAUTH_INVALID")
    assert server.request("GET", path, token=token)[2]["enabled"] is True

    # The operator removes it for someone who forgot it.
    command = ("login-guard", "remove", str(first["user_id"]), "--note", "当面核实")
    result = admin_cli(server, *command)
    assert result.returncode == 0, result.stderr
    assert result.stdout.startswith(f"{first['user_id']} 的登录保护口令已经关掉")
    assert server.request("GET", path, token=token)[::2] == (200, state)
    result = admin_cli(server, *command)
    assert result.returncode == 1 and "404 M_NOT_FOUND" in result.stderr
    database = sqlite3.connect(server.log.parent / "homeserver.db")
    try:
        rows = database.execute(
            "SELECT actor, target, note FROM usir_governance_actions"
            " WHERE action = 'account.remove_login_guard'"
        ).fetchall()
    finally:
        database.close()
    assert rows == [("cli", first["user_id"], "当面核实")]

    log = server.log.read_text(encoding="utf-8", errors="replace")
    for secret in ("blue kettle", "BLUE KETTLE", "another passphrase", address):
        assert secret not in log, secret


def test_a_restart_and_the_end_of_every_session(tmp_path: Path, smtp: SmtpSink) -> None:
    """Whoever has a copy of the database has every token in it (threat model wp1-login, R6).
    A start gives the service account another one and voids the one before; what
    server/deploy/logout-all.sh runs while Synapse is stopped ends everyone's session."""
    port = free_port()
    config = write_config(tmp_path, port, smtp.port)
    whoami = "/_matrix/client/v3/account/whoami"

    def database(*statements: str) -> list[tuple[Any, ...]]:
        connection = sqlite3.connect(tmp_path / "homeserver.db")
        try:
            rows = [connection.execute(statement).fetchall() for statement in statements]
            connection.commit()
            return rows[-1]
        finally:
            connection.close()

    of_the_service = (
        "SELECT token, device_id FROM access_tokens WHERE user_id LIKE '@usir-service:%'"
    )
    with run_synapse(tmp_path, port, [config]) as server:
        first = key_login(server, SEEDS["key1"], register=True)
        status, login = token_login(server, first)
        assert status == 200, login
        token = login["access_token"]
        cookie = admin_cookie(server)
        unused = key_login(server, SEEDS["key1"], register=False)  # its login not finished
        ((service, device),) = database(of_the_service)
        assert server.request("GET", whoami, token=service)[0] == 200

    script = MODULES_ROOT.parent / "deploy" / "logout-all.sql"
    database(*split_statements(script.read_text(encoding="utf-8")))

    with run_synapse(tmp_path, port, [config]) as server:
        # The app is told that its device is still there (soft_logout), by the module too.
        for path in (whoami, "/_usir/client/v1/auth/takeover/status"):
            status, _, refused = server.request("GET", path, token=token)
            assert (status, refused["errcode"]) == (401, "M_UNKNOWN_TOKEN"), path
            assert refused["soft_logout"] is True, path
        assert server.request("GET", "/_usir/admin/v1/session", headers=cookie)[0] == 401
        assert token_login(server, unused)[0] == 403
        # The service account has another token on another device, the one before is gone.
        ((replaced, other),) = database(of_the_service)
        assert replaced != service and other != device
        status, _, refused = server.request("GET", whoami, token=service)
        assert (status, refused["errcode"], refused["soft_logout"]) == (
            401,
            "M_UNKNOWN_TOKEN",
            False,
        )

        # Logging in again: a new device, which takes over from the one before.
        again = key_login(server, SEEDS["key1"], register=False)
        assert (again["new_account"], again["takeover_required"]) == (False, True)
        status, login = token_login(server, again)
        assert status == 200, login
        complete = "/_usir/client/v1/auth/takeover/complete"
        assert server.request("POST", complete, {"v": 1}, token=login["access_token"])[0] == 200
        devices = {row[0] for row in database("SELECT device_id FROM devices")}
        assert first["device_id"] not in devices and again["device_id"] in devices


def _refusal(body: dict[str, Any]) -> dict[str, Any]:
    return {key: value for key, value in body.items() if key != "error"}


def test_logins_the_module_did_not_grant_are_refused(server: Server) -> None:
    refused = {"errcode": "USIR_AUTH_LOGIN_NOT_ALLOWED"}
    granted = key_login(server, SEEDS["key2"], register=True)
    # Another device ID, or none.
    status, body = token_login(server, granted, device_id="NOTTHEGRANTEDONE")
    assert (status, _refusal(body)) == (403, refused)
    granted = key_login(server, SEEDS["key2"], register=False)
    status, body = token_login(server, granted, device_id=None)
    assert (status, _refusal(body)) == (403, refused)

    # A password, on an account that has one (registered with the shared secret).
    import hashlib
    import hmac

    _, _, nonce = server.request("GET", "/_synapse/admin/v1/register")
    mac = hmac.new(
        SHARED_SECRET.encode(),
        b"\x00".join([nonce["nonce"].encode(), b"pw-user", b"pw-secret-1", b"notadmin"]),
        hashlib.sha1,
    ).hexdigest()
    status, _, body = server.request(
        "POST",
        "/_synapse/admin/v1/register",
        {"nonce": nonce["nonce"], "username": "pw-user", "password": "pw-secret-1", "mac": mac},
    )
    assert status == 200, body
    status, _, body = server.request(
        "POST",
        "/_matrix/client/v3/login",
        {
            "type": "m.login.password",
            "identifier": {"type": "m.id.user", "user": "pw-user"},
            "password": "pw-secret-1",
        },
    )
    assert (status, _refusal(body)) == (403, refused)


# -- second verification and deactivation ----------------------------------------------

#: A key identity of these tests only (not a test vector).
REAUTH_SEED = bytes(range(40, 72))


def key_reauth(
    server: Server, user_id: str, purpose: str, *, seed: bytes = REAUTH_SEED, **fields: Any
) -> dict[str, Any]:
    """reauth/start for a key identity, a second-verification signature over the reauth
    ID and the purpose (``usir:key-reauth:v1``), reauth/verify: the answer."""
    from usir_synapse.common import signing

    body = {"v": 1, "purpose": purpose, "method": "key", "user_id": user_id, **fields}
    status, _, started = server.request("POST", "/_usir/client/v1/auth/reauth/start", body)
    assert status == 200, started
    unsigned = {
        "v": 1,
        "ctx": "usir:key-reauth:v1",
        "server_name": "hs1.usir.test",
        "reauth_id": started["reauth_id"],
        "purpose": purpose,
        "ts": int(time.time() * 1000),
    }
    body = {
        "v": 1,
        "reauth_id": started["reauth_id"],
        "signature": signing.sign(unsigned, seed),
    }
    status, _, answer = server.request("POST", "/_usir/client/v1/auth/reauth/verify", body)
    assert status == 200, answer
    assert answer["user_id"] == user_id
    return answer


def test_second_verification_and_deactivation(server: Server) -> None:
    from usir_synapse.common import signing

    seed = signing.b64url(REAUTH_SEED)
    status, login = token_login(server, key_login(server, seed, register=True))
    assert status == 200, login
    user_id, token = login["user_id"], login["access_token"]
    identifier = {"type": "m.id.user", "user": user_id}

    # Removing a device asks for the second verification, and for nothing else.
    device_path = f"/_matrix/client/v3/devices/{login['device_id']}"
    status, _, flows = server.request("DELETE", device_path, {}, token=token)
    assert status == 401, flows
    assert flows["flows"] == [{"stages": ["org.usir.reauth"]}]
    session = flows["session"]

    # The credential does not log in (and that used it up)...
    credential = key_reauth(server, user_id, "matrix_uia", uia_session=session)["credential"]
    login_body = {
        "type": "org.usir.reauth",
        "credential": credential,
        "session": session,
        "identifier": identifier,
    }
    status, _, body = server.request("POST", "/_matrix/client/v3/login", login_body)
    assert (status, _refusal(body)) == (403, {"errcode": "USIR_AUTH_LOGIN_NOT_ALLOWED"})
    auth = {**login_body}
    status, _, body = server.request("DELETE", device_path, {"auth": auth}, token=token)
    assert status == 401, body
    # ...a fresh one passes the stage of its session.
    auth["credential"] = key_reauth(server, user_id, "matrix_uia", uia_session=session)[
        "credential"
    ]
    status, _, body = server.request("DELETE", device_path, {"auth": auth}, token=token)
    assert status == 200, body
    status, _, body = server.request("GET", "/_matrix/client/v3/account/whoami", token=token)
    assert status == 401

    # Synapse's own deactivation is refused, even with a verified UIA session.
    status, login = token_login(server, key_login(server, seed, register=False))
    assert status == 200, login
    token = login["access_token"]
    path = "/_matrix/client/v3/account/deactivate"
    status, _, flows = server.request("POST", path, {}, token=token)
    assert status == 401, flows
    credential = key_reauth(server, user_id, "matrix_uia", uia_session=flows["session"])[
        "credential"
    ]
    auth = {**login_body, "session": flows["session"], "credential": credential}
    status, _, body = server.request("POST", path, {"auth": auth}, token=token)
    assert (status, body.get("errcode")) == (403, "M_FORBIDDEN"), body

    # The module's deactivation goes through, without a device.
    credential = key_reauth(server, user_id, "deactivate")["credential"]
    status, _, body = server.request(
        "POST", "/_usir/client/v1/auth/deactivate", {"v": 1, "credential": credential}
    )
    assert (status, body) == (200, {"v": 1})
    status, _, body = server.request("GET", "/_matrix/client/v3/account/whoami", token=token)
    assert status == 401
    status, _, body = server.request(
        "POST", "/_usir/client/v1/auth/deactivate", {"v": 1, "credential": credential}
    )
    assert (status, body["errcode"]) == (401, "USIR_AUTH_REAUTH_INVALID")

    # The key identity can never register again.
    challenge = request_challenge(server, "/_usir/client/v1/auth/key/challenge", {"v": 1})
    unsigned = {
        "v": 1,
        "ctx": "usir:key-login:v1",
        "server_name": "hs1.usir.test",
        "challenge": challenge["challenge"],
        "ts": int(time.time() * 1000),
    }
    body = {
        "v": 1,
        "public_key": signing.b64url(signing.public_key_of(REAUTH_SEED)),
        "signature": signing.sign(unsigned, REAUTH_SEED),
        "challenge": solved(server, "key"),
    }
    status, body = request_waiting(server, "/_usir/client/v1/auth/key/verify", body)
    assert (status, body["errcode"]) == (403, "M_USER_DEACTIVATED")


#: Keys of a key identity of the next test only: before and after a rotation.
SLOW_SEEDS = (bytes(range(60, 92)), bytes(range(180, 212)))


@contextmanager
def slow_login(server: Server, result: dict[str, Any]) -> Iterator[list[tuple[int, Any]]]:
    """A Matrix login that passed the login check; Synapse creates its device only after
    the block. Then the list holds its answer."""
    path = "/_usir/client/v1/probe/slow_logins"
    answers: list[tuple[int, Any]] = []
    login = threading.Thread(
        target=lambda: answers.append(
            token_login(server, result, initial_device_display_name=SLOW_LOGIN)
        )
    )
    login.start()
    try:
        deadline = time.monotonic() + 20
        while server.request("POST", path, {"go_on": False})[2] != {"held": 1}:
            assert time.monotonic() < deadline and not answers, answers
            time.sleep(0.05)
        yield answers
    finally:
        assert server.request("POST", path, {"go_on": True})[0] == 200
        login.join(30)


def test_what_ends_a_login_that_synapse_is_slow_with(server: Server) -> None:
    """The device comes after everything that ended it, and is gone before its token is
    handed out: Synapse calls ``on_user_login`` in between, and hands on what it raises."""
    from usir_synapse.common import signing

    old, new = (signing.b64url(seed) for seed in SLOW_SEEDS)
    whoami = "/_matrix/client/v3/account/whoami"
    status, login = token_login(server, key_login(server, old, register=True))
    assert status == 200, login
    user_id, phone = login["user_id"], login["access_token"]

    def is_out(answers: list[tuple[int, Any]]) -> bool:
        [(status, login)] = answers
        assert status == 200, login
        status, _, body = server.request("GET", whoami, token=login["access_token"])
        return (status, body.get("errcode")) == (401, "M_UNKNOWN_TOKEN")

    late, newer = (key_login(server, old, register=False) for _ in range(2))
    with slow_login(server, late) as answers:
        status, login = token_login(server, newer)
        assert status == 200, login
    assert is_out(answers)

    with slow_login(server, key_login(server, old, register=False)) as answers:
        body = {"v": 1, "proof": rotation_proof(*SLOW_SEEDS)}
        path = "/_usir/client/v1/auth/key/rotate"
        status, _, body = server.request("POST", path, body, token=phone)
        assert (status, body) == (200, {"v": 1})
    assert is_out(answers)
    assert server.request("GET", whoami, token=phone)[0] == 200

    late = key_login(server, new, register=False)
    credential = key_reauth(server, user_id, "deactivate", seed=SLOW_SEEDS[1])["credential"]
    with slow_login(server, late) as answers:
        body = {"v": 1, "credential": credential}
        status, _, body = server.request("POST", "/_usir/client/v1/auth/deactivate", body)
        assert (status, body) == (200, {"v": 1})
    [(status, body)] = answers
    assert (status, body["errcode"]) == (403, "M_USER_DEACTIVATED")
    assert "access_token" not in body


def test_a_suspended_account_stays_suspended_after_deactivation(server: Server) -> None:
    """The module keeps a suspended account's identities, reading the flag after
    Synapse's deactivation; this checks that Synapse's deactivation leaves it."""
    from usir_synapse.common import signing

    seed = bytes(range(80, 112))
    status, login = token_login(server, key_login(server, signing.b64url(seed), register=True))
    assert status == 200, login
    user_id = login["user_id"]
    cookie = admin_cookie(server, "probe-suspender")
    status, _, body = server.request(
        "POST",
        "/_usir/admin/v1/probe/suspend",
        {"user_id": user_id, "suspend": True},
        headers=cookie,
    )
    assert status == 200, body
    credential = key_reauth(server, user_id, "deactivate", seed=seed)["credential"]
    status, _, body = server.request(
        "POST", "/_usir/client/v1/auth/deactivate", {"v": 1, "credential": credential}
    )
    assert (status, body) == (200, {"v": 1})
    status, _, state = server.request(
        "POST", "/_usir/admin/v1/probe/user_state", {"user_id": user_id}, headers=cookie
    )
    assert (status, state) == (200, {"deactivated": True, "suspended": True})
    log = server.log.read_text(encoding="utf-8", errors="replace")
    assert "deactivated a suspended account at its owner's request" in log


def test_second_verification_codes_by_email(server: Server, smtp: SmtpSink) -> None:
    from email import message_from_bytes
    from email.header import decode_header, make_header

    address = "integration.nobody@example.org"
    before = len(smtp.received)
    body = {
        "v": 1,
        "purpose": "deactivate",
        "method": "email",
        "address": address,
        "challenge": solved(server, "email"),
    }
    status, _, started = server.request("POST", "/_usir/client/v1/auth/reauth/start", body)
    assert status == 200, started
    assert len(smtp.received) == before + 1
    assert smtp.received[-1].rcpt_to == [address]
    message = message_from_bytes(smtp.received[-1].data)
    subject = str(make_header(decode_header(message["Subject"])))
    assert "二次验证码" in subject
    text = message.get_payload(decode=True).decode(message.get_content_charset())
    assert "注销账号" in text and "delete your account" in text
    (code,) = set(re.findall(r"\b[0-9]{6}\b", text))
    # The code does not log in, and verifies nothing: the address has no account here.
    status, _, body = server.request(
        "POST",
        "/_usir/client/v1/auth/email/verify",
        {"v": 1, "session_id": started["reauth_id"], "code": code},
    )
    assert (status, body["errcode"]) == (400, "USIR_AUTH_CODE_EXPIRED")
    status, _, body = server.request(
        "POST",
        "/_usir/client/v1/auth/reauth/verify",
        {"v": 1, "reauth_id": started["reauth_id"], "code": code},
    )
    assert (status, body["errcode"]) == (403, "USIR_AUTH_REAUTH_WRONG_ACCOUNT")
    log = server.log.read_text(encoding="utf-8", errors="replace")
    assert address not in log and code_absent(code, log)
