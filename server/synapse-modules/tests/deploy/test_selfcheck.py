# SPDX-License-Identifier: AGPL-3.0-only
"""The installed server's self-check (server/deploy/selfcheck.py).

It runs at the end of every install. These tests keep right what a sound server does not
show: what it says when something is wrong, and the encoding of the STUN and TURN messages,
against the samples of RFC 5769 where they apply.
"""

from __future__ import annotations

import base64
import hashlib
import hmac
import importlib.util
import ipaddress
import json
import os
import re
import socket
import ssl
import struct
import sys
import threading
import time
from collections.abc import Iterator
from dataclasses import replace
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from types import ModuleType
from typing import Any, ClassVar

import pytest

from tests.auth.smtp_sink import SmtpSink
from tests.relay.fakes import CLI_PASSWORD, STATS_PASSWORD, FakeCli, FakeValkey, wait_until
from usir_synapse.auth import updates
from usir_synapse.auth.oidc import DEFAULTS
from usir_synapse.governance import condition
from usir_synapse.governance.assertions import AssertionKey
from usir_synapse.relay.traffic import Endpoint

SELFCHECK = Path(__file__).resolve().parents[3] / "deploy" / "selfcheck.py"
MANIFESTS = (
    Path(__file__).resolve().parents[4]
    / "contracts"
    / "testvectors"
    / "server-release"
    / "manifest.json"
)


@pytest.fixture(scope="module")
def sc() -> ModuleType:
    spec = importlib.util.spec_from_file_location("usir_selfcheck", SELFCHECK)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module  # dataclasses look the module up
    spec.loader.exec_module(module)
    return module


def test_the_xor_mapped_address_of_the_rfc5769_ipv4_sample(sc: ModuleType) -> None:
    # RFC 5769 section 2.2: XOR-MAPPED-ADDRESS 192.0.2.1 port 32853.
    value = bytes.fromhex("0001a147e112a643")
    assert sc.xor_address(value) == ("192.0.2.1", 32853)


def test_message_integrity_of_the_rfc5769_long_term_request(sc: ModuleType) -> None:
    # RFC 5769 section 2.4: a Binding request with long-term credentials.
    username = "マトリックス"  # マトリックス
    nonce, realm = b"f//499k954d6OL34oL9FSTvy64sA", b"example.org"
    key = sc.long_term_key(username, realm.decode(), "TheMatrIX")  # the password after SASLprep
    message = sc.encode(
        sc.BINDING,
        [(sc.USERNAME, username.encode()), (sc.NONCE, nonce), (sc.REALM, realm)],
        key,
        txid=bytes.fromhex("78ad3433c6ad72c029da412e"),
    )
    assert message[:4] == bytes.fromhex("00010060")
    assert len(message) == 20 + 0x60
    assert message[-24:-20] == bytes.fromhex("00080014")
    assert message[-20:] == bytes.fromhex("f67024656dd64a3e02b8e0712e85c9a28ca89666")


def test_attributes_are_padded_and_decoded(sc: ModuleType) -> None:
    attributes = [(sc.USERNAME, b"abcde"), (sc.REALM, b"x"), (sc.NONCE, b"1234")]
    message = sc.encode(sc.ALLOCATE, attributes, None)
    assert len(message) % 4 == 0
    decoded = sc.decode(message)
    assert decoded.kind == sc.ALLOCATE
    assert decoded.attributes == dict(attributes)
    assert decoded.error is None


def test_message_integrity_covers_the_header_with_its_own_length(sc: ModuleType) -> None:
    key = b"k" * 16
    message = sc.encode(sc.REFRESH, [(sc.LIFETIME, struct.pack("!I", 0))], key)
    body_end = len(message) - 24
    header = message[:2] + struct.pack("!H", len(message) - 20) + message[4:20]
    expected = hmac.new(key, header + message[20:body_end], hashlib.sha1).digest()
    assert message[-20:] == expected


def test_error_codes_are_read(sc: ModuleType) -> None:
    error = b"\0\0" + bytes([4, 3]) + b"Forbidden IP"  # class 4, number 3
    raw = struct.pack("!HHI", sc.CREATE_PERMISSION | sc.ERROR, 4 + len(error), sc.MAGIC)
    message = sc.decode(raw + b"\0" * 12 + struct.pack("!HH", sc.ERROR_CODE, len(error)) + error)
    assert message.error == 403


def test_peer_addresses_round_trip(sc: ModuleType) -> None:
    assert sc.xor_address(sc.peer("10.1.2.3")) == ("10.1.2.3", 0)


def test_a_message_without_the_magic_cookie_is_refused(sc: ModuleType) -> None:
    with pytest.raises(ValueError):
        sc.decode(b"\x01\x01\x00\x00" + b"\0" * 16)


def test_the_credentials_are_the_modules(
    sc: ModuleType, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    from usir_synapse.relay.service import turn_password

    secret = tmp_path / "turn_secret"
    secret.write_text("a-shared-secret-of-the-relay\n")
    monkeypatch.setattr(sc, "TURN_SECRET_PATH", str(secret))
    username, password = sc.turn_credentials()
    assert username.endswith(":selfcheck")
    assert password == turn_password(b"a-shared-secret-of-the-relay", username)


def test_main_needs_the_installers_variables(
    sc: ModuleType, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    for name in ("USIR_CHECK_DOMAIN", "USIR_CHECK_RELAY_IP", "USIR_CHECK_PUBLIC_IP"):
        monkeypatch.delenv(name, raising=False)
    assert sc.main(["-c"]) == 2
    assert "selfcheck.sh" in capsys.readouterr().err


# -- nothing that identifies a client ------------------------------------------------
# Documentation addresses (RFC 5737, RFC 3849), example.com mail and a fictional
# number (555-01xx) stand in for what a client could leave behind.

OWN = {"192.0.2.10", "2001:db8:1::10"}


def own(sc: ModuleType) -> set[Any]:
    return {ipaddress.ip_address(a) for a in OWN}


@pytest.mark.parametrize(
    ("text", "expected"),
    [
        ("from 203.0.113.7 and [2001:db8::7]:443", {"本机以外的地址": 2}),
        ("::ffff:198.51.100.20 and 10.231.0.20", {"本机以外的地址": 2}),
        ("alice@example.com wrote to bob.smith+tag@mail.example.org", {"邮箱": 2}),
        ("call +15555550123, not 2026-12-17 +0800", {"手机号": 1}),
        # This host, loopback and unspecified addresses describe no client.
        ("192.0.2.10:3478, [2001:db8:1::10], 127.0.0.1:5432, ::1, 0.0.0.0, ::", {}),
        # Matrix IDs, times, versions and keys are none of these.
        ('"@uabc:hs1.usir.test" "$e:hs2" 01:59:26,036 1.167.0 v1.2.3.4', {}),
        ("ed25519:a+b/c==, syt_abc_123, +86, 1+2345678", {}),
    ],
)
def test_what_identifies_a_client(sc: ModuleType, text: str, expected: dict[str, int]) -> None:
    assert dict(sc.identifying(text, own(sc))) == expected


def test_the_hosts_own_addresses(sc: ModuleType, tmp_path: Path) -> None:
    fib = tmp_path / "fib_trie"
    fib.write_text(
        "Main:\n  +-- 0.0.0.0/0 3 0 5\n     |-- 0.0.0.0\n        /0 universe UNICAST\n"
        "     |-- 192.0.2.10\n        /32 host LOCAL\n"
        "     |-- 192.0.2.255\n        /32 link BROADCAST\n"
        "Local:\n     |-- 127.0.0.1\n        /32 host LOCAL\n"
    )
    inet6 = tmp_path / "if_inet6"
    inet6.write_text(
        "00000000000000000000000000000001 01 80 10 80       lo\n"
        "20010db8000100000000000000000010 02 40 00 80     eth0\n"
    )
    found = sc.host_addresses(str(fib), str(inet6))
    assert {str(a) for a in found} == {"192.0.2.10", "127.0.0.1", "::1", "2001:db8:1::10"}
    assert sc.host_addresses(str(tmp_path / "none"), str(tmp_path / "none")) == set()


@pytest.fixture
def failures(sc: ModuleType, monkeypatch: pytest.MonkeyPatch) -> list[str]:
    found: list[str] = []
    monkeypatch.setattr(sc, "failures", found)
    return found


#: What an installed server answers through its ingress proxy to the HTTP checks.
SOUND: dict[str, tuple[int, dict[str, str], Any]] = {
    "/.well-known/matrix/server": (200, {}, {"m.server": "chat.example.org:443"}),
    "/_matrix/key/v2/server": (200, {}, {"server_name": "chat.example.org"}),
    "/_matrix/federation/v1/version": (200, {}, {"server": {"name": "Synapse"}}),
    "/_usir/client/v1/server_info": (
        200,
        {},
        {
            "registration": {"methods": ["key"], "invite_code_required": True},
            "relay": {"available": True},
        },
    ),
    "/admin/": (
        200,
        {
            "content-type": "text/html; charset=utf-8",
            "content-security-policy": "default-src 'none'; frame-ancestors 'none'",
        },
        "<!doctype html><html></html>",
    ),
    "/_usir/client/v1/auth/dev/login": (404, {}, {}),
    "/_usir/client/v1/auth/dev/dm_rules": (404, {}, {}),
    "/_synapse/admin/v1/server_version": (404, {}, {}),
    "/_synapse/admin/v1/rooms/..%2f..%2f..%2f..%2fx": (404, {}, {}),
    "/_usir/internal/v1/federation_check": (404, {}, {}),
    "/_matrix/static/client/login/": (404, {}, {}),
    "/_matrix/client/v3/register": (403, {}, {}),
    "/_matrix/client/v3/login": (200, {}, {"flows": [{"type": "m.login.token"}]}),
}


@pytest.mark.parametrize(
    ("path", "status", "failed"),
    [
        ("", 0, []),
        ("/_synapse/admin/v1/server_version", 200, ["Synapse 的管理接口不对外（200）"]),
        (
            "/_synapse/admin/v1/rooms/..%2f..%2f..%2f..%2fx",
            401,
            ["路径里带 .. 的请求不往里转（401）"],
        ),
        ("/_usir/internal/v1/federation_check", 200, ["只给入口代理问的接口不对外（200）"]),
        ("/_usir/internal/v1/federation_check", 403, ["只给入口代理问的接口不对外（403）"]),
        ("/_matrix/static/client/login/", 200, ["Synapse 自带的网页不对外（200）"]),
        # Refused or out of service: the module and the proxy do not fit together.
        ("/_matrix/federation/v1/version", 404, ["联邦接口可以访问（404）"]),
    ],
)
def test_the_http_checks_find_what_should_not_be_there(
    sc: ModuleType,
    monkeypatch: pytest.MonkeyPatch,
    failures: list[str],
    path: str,
    status: int,
    failed: list[str],
) -> None:
    def fetch(
        _method: str,
        asked: str,
        _data: str | None = None,
        _extra: dict[str, str] | None = None,
        domain: str = "",
    ) -> tuple[int, dict[str, str], bytes]:
        assert domain in ("", "chat.example.org")
        sound, headers, body = SOUND[asked]
        raw = body if isinstance(body, str) else json.dumps(body)
        return status if asked == path else sound, headers, raw.encode()

    monkeypatch.setattr(sc, "DOMAIN", "chat.example.org")
    monkeypatch.setattr(sc, "fetch", fetch)
    sc.http_checks()
    assert failures == failed


# -- a back end for some addresses only -------------------------------------------------

DIRECTORY = "directory.example.org"


@pytest.mark.parametrize(
    ("directory", "answers", "failed"),
    [
        ("", {}, None),
        (DIRECTORY, {}, None),
        # A proxy without the rule: the page, and what the module says without a login.
        ("", {"/admin/": 200, "/_usir/admin/v1/session": 401}, "200、401"),
        ("", {"/_usir/admin/v1/session": 401}, "404、401"),
        (DIRECTORY, {"/admin/v1/listings": 401}, "404、404、401"),
    ],
)
def test_a_back_end_for_some_addresses_is_not_there_for_others(
    sc: ModuleType,
    monkeypatch: pytest.MonkeyPatch,
    failures: list[str],
    capsys: pytest.CaptureFixture[str],
    directory: str,
    answers: dict[str, int],
    failed: str | None,
) -> None:
    asked = []

    def fetch(method: str, path: str, *, domain: str, source: str) -> tuple[int, Any, bytes]:
        assert (method, source) == ("GET", "127.0.0.2")
        asked.append((path, domain))
        return answers.get(path, 404), {}, b""

    monkeypatch.setattr(sc, "fetch", fetch)
    monkeypatch.setattr(sc, "DIRECTORY_DOMAIN", directory)
    monkeypatch.setattr(sc, "ADMIN_FROM", ["203.0.113.7", "2001:db8:1::/48"])
    sc.admin_from_check()
    assert [path for path, domain in asked if domain == ""] == [
        "/admin/",
        "/_usir/admin/v1/session",
    ]
    assert [domain for _, domain in asked[2:]] == ([directory] if directory else [])
    if failed is None:
        assert failures == []
    else:
        assert len(failures) == 1 and failures[0].endswith(f"（{failed}）")
    # How many, but not which: people show what the self-check says when they ask for help.
    said = capsys.readouterr().out
    assert "写明的 2 个地址" in said and "203.0.113" not in said and "2001:db8" not in said


@pytest.mark.parametrize("named", ["", "127.0.0.2", "203.0.113.7 127.0.0.0/8", "::1 0.0.0.0/1"])
def test_a_back_end_that_is_for_this_address_too_is_not_asked(
    sc: ModuleType, monkeypatch: pytest.MonkeyPatch, named: str
) -> None:
    monkeypatch.setattr(sc, "fetch", lambda *_, **__: pytest.fail("asked"))
    monkeypatch.setattr(sc, "ADMIN_FROM", named.split())
    sc.admin_from_check()


def test_a_request_comes_from_the_address_that_it_should(
    sc: ModuleType, monkeypatch: pytest.MonkeyPatch
) -> None:
    class Plain:
        """No TLS here."""

        def wrap_socket(self, sock: socket.socket, server_hostname: str) -> socket.socket:
            assert server_hostname == HERE
            return sock

    with socket.create_server(("127.0.0.1", 0)) as proxy:
        monkeypatch.setattr(sc, "SHARED_PORT", proxy.getsockname()[1])
        for source in ("127.0.0.1", "127.0.0.2"):
            conn = sc.LocalHTTPS(HERE, 443, timeout=5, context=Plain())
            if source != "127.0.0.1":
                conn.source = source
            conn.connect()
            conn.close()
            accepted, (address, _) = proxy.accept()
            accepted.close()
            assert address == source


def test_clean_logs_pass(
    sc: ModuleType, failures: list[str], capsys: pytest.CaptureFixture[str]
) -> None:
    lines = [
        'db-1  | LOG:  listening on IPv4 address "127.0.0.1", port 5432\n',
        "synapse-1  | 2026-12-17 01:59:26,036 - synapse.x - 10 - WARNING - - to <address>\n",
        "turn-1  | 0: : relay 192.0.2.10 initialization done\n",
    ]
    sc.log_checks(lines, own(sc))
    out = capsys.readouterr().out
    assert failures == []
    assert "db、synapse、turn，共 3 行" in out


def test_logs_with_an_address_an_email_a_phone_or_a_planted_address_fail(
    sc: ModuleType, failures: list[str], capsys: pytest.CaptureFixture[str]
) -> None:
    lines = [
        'ingress-1  | {"level":"error","remote_ip":"198.51.100.20"}\n',
        "synapse-1  | a code for alice@example.com, sms to +15555550123\n",
        "synapse-1  | X-Forwarded-For: 203.0.113.7\n",
    ]
    sc.log_checks(lines, own(sc))
    out = capsys.readouterr().out
    assert len(failures) == 2
    assert "本机以外的地址 2 处（ingress、synapse）" in out
    assert "邮箱 1 处（synapse）" in out and "手机号 1 处（synapse）" in out
    assert "出现在 synapse" in out
    # Counted, never printed.
    for value in ("198.51.100.20", "alice@example.com", "+15555550123", "203.0.113.7："):
        assert value not in out


def test_the_addresses_of_the_certificate_authority_are_no_clients(
    sc: ModuleType, failures: list[str]
) -> None:
    entry = {
        "logger": "tls.obtain",
        "msg": "will retry",
        "error": 'Get "https://acme-v02.api.letsencrypt.org/directory": dial tcp 198.51.100.7:443:'
        " connect: connection refused",
    }
    sc.log_checks([f"ingress-1  | {json.dumps(entry)}\n"], own(sc))
    assert failures == []
    # The same from another part of the proxy, or from another container.
    other = json.dumps({**entry, "logger": "http.log.error"})
    sc.log_checks([f"ingress-1  | {other}\n", f"turn-1  | {json.dumps(entry)}\n"], own(sc))
    assert len(failures) == 1 and "本机以外的地址 2 处（ingress、turn）" in failures[0]


def test_no_logs_fail(sc: ModuleType, failures: list[str]) -> None:
    sc.log_checks([], own(sc))
    assert len(failures) == 1


# -- why there is no certificate -----------------------------------------------------------
# What Caddy 2.11.9 logs when the CA refuses, or when it does not reach the CA; the CA's
# words are those of Let's Encrypt.

HERE = "chat.example.org"
ACME = "urn:ietf:params:acme:error:"
FETCHING = f"Fetching http://{HERE}/.well-known/acme-challenge/a-token"
DIRECTORY = "https://acme-v02.api.letsencrypt.org/directory"


def refused(error: str, domain: str = HERE) -> str:
    return json.dumps(
        {
            "level": "error",
            "ts": 1797953861.17,
            "logger": "tls.obtain",
            "msg": "could not get certificate from issuer",
            "identifier": domain,
            "issuer": "acme-v02.api.letsencrypt.org-directory",
            "error": error,
        }
    )


@pytest.mark.parametrize(
    ("error", "words", "advice"),
    [
        (
            f"HTTP 400 {ACME}connection - 192.0.2.99: {FETCHING}: Timeout during connect"
            " (likely firewall problem)",
            f"192.0.2.99: {FETCHING}: Timeout during connect (likely firewall problem)",
            "放行 TCP 80 和 443",
        ),
        (
            f"HTTP 400 {ACME}connection - 192.0.2.99: Connection refused",
            "192.0.2.99: Connection refused",
            "A 记录要是这台服务器的公网地址",
        ),
        (
            f"HTTP 403 {ACME}unauthorized - 192.0.2.99: Invalid response from {FETCHING}: 404",
            f"192.0.2.99: Invalid response from {FETCHING}: 404",
            "不能有 CDN",
        ),
        (
            f"HTTP 400 {ACME}dns - DNS problem: NXDOMAIN looking up A for {HERE} - check that a"
            " DNS record exists for this domain",
            f"DNS problem: NXDOMAIN looking up A for {HERE} - check that a DNS record exists for"
            " this domain",
            "刚加的要等几分钟",
        ),
        (
            f"HTTP 403 {ACME}caa - CAA record for {HERE} prevents issuance",
            f"CAA record for {HERE} prevents issuance",
            "letsencrypt.org",
        ),
        (
            f"HTTP 429 {ACME}rateLimited - too many certificates (5) already issued for this exact"
            " set of identifiers in the last 168h0m0s, retry after 2026-12-24 08:01:02 UTC",
            "too many certificates (5) already issued for this exact set of identifiers in the"
            " last 168h0m0s, retry after 2026-12-24 08:01:02 UTC",
            "过了上面写的时间",
        ),
        (
            f"HTTP 500 {ACME}serverInternal - The service is down for maintenance",
            "The service is down for maintenance",
            "看它的回答",
        ),
        (
            "registering account [] with server: provisioning client: performing request: Get"
            f' "{DIRECTORY}": dial tcp 198.51.100.7:443: connect: no route to host',
            f'Get "{DIRECTORY}": dial tcp 198.51.100.7:443: connect: no route to host',
            f"看能不能访问 {DIRECTORY}",
        ),
        ("context deadline exceeded", "context deadline exceeded", "这台服务器问不到它"),
    ],
)
def test_why_the_certificate_authority_refused(
    sc: ModuleType, monkeypatch: pytest.MonkeyPatch, error: str, words: str, advice: str
) -> None:
    lines = [
        refused(f"HTTP 400 {ACME}connection - 192.0.2.1: Connection refused"),
        refused(error),
        refused(f"HTTP 400 {ACME}dns - another domain", "push.example.org"),
        '{"cut',
    ]
    monkeypatch.setattr(sc, "REFUSALS", "\n".join(lines))
    found = sc.refusal(HERE)
    assert found is not None
    assert found[0] == words
    assert advice in found[1]
    assert sc.refusal("other.example.org") is None


class Proxy:
    """The ingress proxy, which has the certificates of its domains after some seconds, on a
    clock that only sleeping moves."""

    def __init__(self, sc: ModuleType, monkeypatch: pytest.MonkeyPatch, **ready: float) -> None:
        self.now = 0.0
        self.ready = {f"{name}.example.org": after for name, after in ready.items()}
        self.problem: Exception = ssl.SSLError(1, "tlsv1 alert internal error")
        monkeypatch.setattr(sc, "DOMAIN", HERE)
        for name in ("push", "directory"):
            domain = f"{name}.example.org" if name in ready else ""
            monkeypatch.setattr(sc, f"{name.upper()}_DOMAIN", domain)
        monkeypatch.setattr(sc, "request", self.request)
        monkeypatch.setattr(sc.time, "monotonic", lambda: self.now)
        monkeypatch.setattr(sc.time, "sleep", self.sleep)

    def sleep(self, seconds: float) -> None:
        self.now += seconds

    def request(self, _method: str, _path: str, domain: str = "") -> tuple[int, Any]:
        if self.now < self.ready[domain]:
            raise self.problem
        return 404, {}


def test_the_certificates_are_waited_for(
    sc: ModuleType, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    # Usually it is there before anybody asks.
    Proxy(sc, monkeypatch, chat=0)
    assert sc.wait_for_certificates() and capsys.readouterr().out == ""

    proxy = Proxy(sc, monkeypatch, chat=20, push=40, directory=60)
    assert sc.wait_for_certificates()
    assert 60 <= proxy.now < 65
    assert capsys.readouterr().out.splitlines() == [
        "      等 chat.example.org 的证书，通常不到一分钟",
        "      等 push.example.org 的证书，通常不到一分钟",
        "      等 directory.example.org 的证书，通常不到一分钟",
    ]


def test_a_refused_certificate_is_explained_and_waited_for_once_more(
    sc: ModuleType,
    failures: list[str],
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    why = f"HTTP 400 {ACME}connection - 192.0.2.99: Connection refused"
    monkeypatch.setattr(sc, "REFUSALS", refused(why))
    # The operator opens the firewall in the meantime: the second try succeeds.
    proxy = Proxy(sc, monkeypatch, chat=65)
    assert sc.wait_for_certificates()
    first = capsys.readouterr().out.splitlines()
    assert first[0].endswith("没有签发 chat.example.org 的证书：192.0.2.99: Connection refused")
    assert "过一分钟会自动再申请一次" in first[-1]

    # Nobody does: it gives up after the second try, and the check says why again.
    proxy = Proxy(sc, monkeypatch, chat=10_000)
    assert not sc.wait_for_certificates()
    assert 60 < proxy.now < 120
    assert not sc.certificate_check()
    assert len(failures) == 1
    assert "192.0.2.99: Connection refused" in failures[0]
    assert "运行 sudo usir-admin upgrade" in failures[0]


def test_an_old_refusal_does_not_explain_a_proxy_that_is_down(
    sc: ModuleType, failures: list[str], monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(sc, "REFUSALS", refused(f"HTTP 400 {ACME}dns - no such name"))
    proxy = Proxy(sc, monkeypatch, chat=10_000)
    proxy.problem = ConnectionRefusedError(111, "Connection refused")
    assert not sc.certificate_check()
    assert len(failures) == 1
    assert "ConnectionRefusedError" in failures[0] and "no such name" not in failures[0]


class FakeCursor:
    """Answers the queries of database_checks from a dict of tables."""

    def __init__(self, tables: dict[str, dict[str, list[Any]]]) -> None:
        self.tables = tables
        self.rows: list[tuple[Any, ...]] = []

    def __enter__(self) -> FakeCursor:
        return self

    def __exit__(self, *exc: object) -> None:
        pass

    def execute(self, sql: str, params: Any = None) -> None:
        if m := re.fullmatch(r"SELECT DISTINCT (\w+) FROM (\w+) WHERE \1 IS NOT NULL", sql):
            values = self.tables[m.group(2)][m.group(1)]
            self.rows = [(v,) for v in dict.fromkeys(v for v in values if v is not None)]
        elif sql == "SELECT to_regclass(%s)":
            self.rows = [(params[0] if params[0] in self.tables else None,)]
        elif m := re.fullmatch(r"SELECT count\(\*\) FROM (\w+)", sql):
            self.rows = [(max(map(len, self.tables[m.group(1)].values()), default=0),)]
        elif "information_schema.columns" in sql:
            patterns = [p.replace("\\_", "_").rstrip("%") for p in params[0]]
            self.rows = [
                (table, column)
                for table, columns in sorted(self.tables.items())
                if any(table.startswith(p) for p in patterns)
                for column in sorted(columns)
            ]
        elif m := re.fullmatch(r'SELECT "(\w+)"::text FROM "(\w+)" WHERE "\1" IS NOT NULL', sql):
            values = self.tables[m.group(2)][m.group(1)]
            self.rows = [(str(v),) for v in values if v is not None]
        else:
            raise AssertionError(f"unexpected query {sql!r}")

    def fetchall(self) -> list[tuple[Any, ...]]:
        return self.rows

    def fetchone(self) -> tuple[Any, ...]:
        return self.rows[0]


def database(
    monkeypatch: pytest.MonkeyPatch,
    tables: dict[str, dict[str, list[Any]]],
    *,
    any_password: bool = False,
) -> list[dict[str, Any]]:
    """A fake psycopg2 on the tables; returns the parameters of every login."""

    class Error(Exception):
        pass

    class OperationalError(Error):
        pass

    class Connection:
        def cursor(self) -> FakeCursor:
            return FakeCursor(tables)

        def close(self) -> None:
            pass

    logins: list[dict[str, Any]] = []

    def connect(**kwargs: Any) -> Connection:
        logins.append(kwargs)
        if "password" in kwargs and not any_password:
            raise OperationalError("password authentication failed")
        return Connection()

    fake = ModuleType("psycopg2")
    fake.Error = Error  # type: ignore[attr-defined]
    fake.OperationalError = OperationalError  # type: ignore[attr-defined]
    fake.connect = connect  # type: ignore[attr-defined]
    monkeypatch.setitem(sys.modules, "psycopg2", fake)
    return logins


def synapse_tables(**override: dict[str, list[Any]]) -> dict[str, dict[str, list[Any]]]:
    tables: dict[str, dict[str, list[Any]]] = {
        "user_ips": {"ip": ["127.0.0.1", "127.0.0.1", "::1"]},
        "devices": {"ip": [None, "127.0.0.1"]},
        "ui_auth_sessions_ips": {"ip": []},
        "user_threepids": {"address": []},
        "threepid_validation_session": {"address": []},
        "usir_auth_identities": {"kind": ["email"], "digest": ["9f86d081884c7d65"]},
        "usir_auth_login_grants": {"user_id": ["@uabcdefghijklmnop:hs1.usir.test"]},
        "usir_relay_labels": {"label": ["k3z7"]},
        "usir_community_spaces": {"description": ["write to alice@example.com"]},
    }
    tables.update(override)
    return tables


def test_a_clean_database_passes(
    sc: ModuleType,
    failures: list[str],
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    logins = database(monkeypatch, synapse_tables())
    sc.database_checks(own(sc))
    out = capsys.readouterr().out
    assert failures == []
    # Other parts' tables hold what people wrote; only the login and relay tables count.
    assert "2 个不同的地址，本机以外的 0 个" in out
    assert "（3 张表）" in out
    # With Synapse's pgpass, then with a wrong password and no pgpass, which is refused.
    assert [login.get("password") for login in logins] == [None, sc.WRONG_PASSWORD]
    assert logins[0]["passfile"] == "/run/usir/pgpass"
    assert logins[1]["passfile"] == os.devnull
    assert logins[1]["host"] == "127.0.0.1"
    assert "数据库在 127.0.0.1 上也要密码" in out


def test_a_database_that_takes_any_password_fails(
    sc: ModuleType,
    failures: list[str],
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """initdb's pg_hba.conf trusts 127.0.0.1, where every program on the host connects from."""
    database(monkeypatch, synapse_tables(), any_password=True)
    sc.database_checks(own(sc))
    assert failures == ["数据库在 127.0.0.1 上不用密码也能登录：这台机器上的任何程序都能读写它"]


@pytest.mark.parametrize(
    "override",
    [
        {"user_ips": {"ip": ["127.0.0.1", "198.51.100.20"]}},
        {"devices": {"ip": ["203.0.113.7"]}},
        {"user_threepids": {"address": ["alice@example.com"]}},
        {"usir_auth_login_grants": {"note": ["sms to +15555550123"]}},
        {"usir_relay_labels": {"label": ["2001:db8::7"]}},
    ],
)
def test_what_a_client_left_in_the_database_fails(
    sc: ModuleType,
    failures: list[str],
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
    override: dict[str, dict[str, list[Any]]],
) -> None:
    database(monkeypatch, synapse_tables(**override))
    sc.database_checks(own(sc))
    out = capsys.readouterr().out
    assert failures
    for value in ("198.51.100.20", "203.0.113.7", "alice@example.com", "+15555550123"):
        assert value not in out.replace("（203.0.113.7、2001:db8::7）", "")


# -- services on 127.0.0.1 only, the relay's traffic cap (ADR 0011) --------------------


def test_the_addresses_checked_for_services_on_127_0_0_1(sc: ModuleType) -> None:
    skipped = ["127.0.0.1", "::1", "fe80::1", "169.254.0.1", "0.0.0.0", "::"]  # noqa: S104
    found = {ipaddress.ip_address(a) for a in [*skipped, "2001:db8:1::10", "192.0.2.10"]}
    found.add(ipaddress.ip_address("10.0.0.2"))
    assert [str(a) for a in sc.other_addresses(found)] == [
        "10.0.0.2",
        "192.0.2.10",
        "2001:db8:1::10",
    ]


@pytest.mark.parametrize(("bind", "alone"), [("127.0.0.1", True), ("0.0.0.0", False)])  # noqa: S104
def test_services_meant_for_this_host_alone(
    sc: ModuleType,
    failures: list[str],
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
    bind: str,
    alone: bool,
) -> None:
    # 127.0.0.2 is an address of its own: a service on 127.0.0.1 does not answer there,
    # one on every address does.
    with socket.create_server((bind, 0)) as service:
        port = service.getsockname()[1]
        monkeypatch.setattr(sc, "LOCAL_ONLY", ((port, "测试的服务"),))
        sc.local_only_check([ipaddress.ip_address("127.0.0.2")])
    out = capsys.readouterr().out
    assert (failures == []) is alone
    assert ("从 127.0.0.2 也连得上" in out) is not alone
    sc.local_only_check([])
    assert "本机没有别的地址" in capsys.readouterr().out


@pytest.mark.parametrize(("bind", "reached"), [("0.0.0.0", True), ("127.0.0.1", False)])  # noqa: S104
def test_port_443_answers_on_every_address(
    sc: ModuleType,
    failures: list[str],
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
    bind: str,
    reached: bool,
) -> None:
    with socket.create_server((bind, 0)) as service:
        monkeypatch.setattr(sc, "SHARED_PORT", service.getsockname()[1])
        sc.shared_port_check([ipaddress.ip_address("127.0.0.2")])
    out = capsys.readouterr().out
    assert "IPv4 1 个" in out
    assert (failures == []) is reached
    assert ("127.0.0.2 连不上" in out) is not reached
    assert ("docker compose restart port443" in out) is not reached
    # A machine with no other address has nothing to try.
    sc.shared_port_check([])
    assert capsys.readouterr().out == ""


@pytest.mark.parametrize("answer", ["success", "error", "silence", "refused"])
def test_every_address_of_the_relay_answers_without_credentials(
    sc: ModuleType, failures: list[str], monkeypatch: pytest.MonkeyPatch, answer: str
) -> None:
    """That is how the app finds the first address that works."""
    asked: list[tuple[str, tuple[str, int], bytes]] = []
    allocated: list[tuple[str, bool]] = []

    class Link:
        protocol: ClassVar[str]

        def __init__(self, address: tuple[str, int]) -> None:
            if answer == "refused":
                raise ConnectionRefusedError("Connection refused")
            self.address = address

        def exchange(self, data: bytes) -> Any:
            asked.append((self.protocol, self.address, data))
            if answer == "silence":
                raise TimeoutError("no answer")
            kind = sc.SUCCESS if answer == "success" else sc.ERROR
            return sc.Message(sc.BINDING | kind, {sc.XOR_MAPPED_ADDRESS: b""})

        def close(self) -> None:
            pass

    monkeypatch.setattr(sc, "RELAY_IP", "192.0.2.10")
    monkeypatch.setattr(sc, "Udp", type("Udp", (Link,), {"protocol": "udp"}))
    monkeypatch.setattr(sc, "Tcp", type("Tcp", (Link,), {"protocol": "tcp"}))
    monkeypatch.setattr(
        sc, "turn_check", lambda name, _, check_peers: allocated.append((name, check_peers))
    )
    sc.relay_checks()
    assert allocated == [("UDP", True), ("TCP", False), ("TCP 443", False)]
    assert len(failures) == (0 if answer == "success" else 3)
    if answer != "refused":
        assert [(protocol, address[1]) for protocol, address, _ in asked] == [
            ("udp", 3478),
            ("tcp", 3478),
            ("tcp", 443),
        ]
        # A Binding request and nothing after its header: no name, no signature.
        assert all(len(data) == 20 and data[:4] == b"\0\x01\0\0" for *_, data in asked)


def stats_endpoint(valkey: FakeValkey) -> Endpoint:
    return Endpoint("127.0.0.1", valkey.port, STATS_PASSWORD, user="usir")


def test_the_module_sees_only_traffic_reports_in_the_relays_statistics(
    sc: ModuleType, failures: list[str], capsys: pytest.CaptureFixture[str]
) -> None:
    valkey = FakeValkey()
    try:
        sc.stats_acl_check(stats_endpoint(valkey))
    finally:
        valkey.close()
    out = capsys.readouterr().out
    assert failures == [] and out.count("通过") == 2
    assert STATS_PASSWORD not in out


def test_relay_statistics_without_the_acl_fail(
    sc: ModuleType, failures: list[str], capsys: pytest.CaptureFixture[str]
) -> None:
    valkey = FakeValkey(anonymous=True)
    try:
        sc.stats_acl_check(stats_endpoint(valkey))
    finally:
        valkey.close()
    assert len(failures) == 2
    refusing = FakeValkey(password="another-password-0123")
    try:
        sc.stats_acl_check(stats_endpoint(refusing))
    finally:
        refusing.close()
    assert failures[2:] == ["中继的统计不认模块的用户和密码"]
    assert STATS_PASSWORD not in capsys.readouterr().out


REALM_NAME = "hs1.usir.test"


class FakeTurn:
    """A relay on UDP 127.0.0.1 as the traffic check meets it: 401 and then an
    allocation, which ``cli`` lists; once ``cli`` cancelled it, Refresh answers 437 and
    the last traffic report goes to ``valkey``."""

    def __init__(self, sc: ModuleType, cli: FakeCli, valkey: FakeValkey) -> None:
        self.sc, self.cli, self.valkey = sc, cli, valkey
        self.sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        self.sock.bind(("127.0.0.1", 0))
        self.port = self.sock.getsockname()[1]
        threading.Thread(target=self._serve, daemon=True).start()

    def answer(self, kind: int, txid: bytes, attributes: list[tuple[int, bytes]]) -> bytes:
        body = b"".join(self.sc._attribute(k, v) for k, v in attributes)
        return struct.pack("!HHI", kind, len(body), self.sc.MAGIC) + txid + body

    def _serve(self) -> None:
        sc, sessions = self.sc, {}
        while True:
            try:
                data, client = self.sock.recvfrom(65535)
            except OSError:
                return
            request, txid = sc.decode(data), data[8:20]
            method = request.kind & ~sc.ERROR
            username = request.attributes.get(sc.USERNAME, b"").decode()
            if method == sc.ALLOCATE and not username:
                attributes = [
                    (sc.ERROR_CODE, struct.pack("!HBB", 0, 4, 1) + b"Unauthorized"),
                    (sc.REALM, REALM_NAME.encode()),
                    (sc.NONCE, b"a-nonce"),
                ]
                reply = self.answer(sc.ALLOCATE | sc.ERROR, txid, attributes)
            elif method == sc.ALLOCATE:
                session_id = f"00100000000000000{len(sessions) + 1}"
                sessions[session_id] = username
                self.cli.sessions[session_id] = username
                relayed = (sc.XOR_RELAYED_ADDRESS, sc.peer("127.0.0.1"))
                reply = self.answer(sc.ALLOCATE | sc.SUCCESS, txid, [relayed])
            else:
                session_id = next(i for i, u in sessions.items() if u == username)
                if session_id not in self.cli.cancelled:
                    reply = self.answer(method | sc.SUCCESS, txid, [])
                else:
                    gone = struct.pack("!HBB", 0, 4, 37) + b"Allocation Mismatch"
                    reply = self.answer(method | sc.ERROR, txid, [(sc.ERROR_CODE, gone)])
                    self.valkey.publish(
                        f"turn/realm/{REALM_NAME}/user/{username}/allocation/{session_id}/traffic",
                        "rcvp=3, rcvb=180, sentp=1, sentb=40",
                    )
            self.sock.sendto(reply, client)

    def close(self) -> None:
        self.sock.close()


@pytest.fixture
def relay(
    sc: ModuleType, monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> Iterator[tuple[FakeValkey, FakeCli, FakeTurn]]:
    valkey, cli = FakeValkey(), FakeCli()
    turn = FakeTurn(sc, cli, valkey)
    for name, value in (
        ("TURN_SECRET_PATH", "a-shared-secret-of-the-relay"),
        ("STATS_PASSWORD_PATH", STATS_PASSWORD),
        ("CLI_PASSWORD_PATH", CLI_PASSWORD),
    ):
        path = tmp_path / name
        path.write_text(value + "\n")
        monkeypatch.setattr(sc, name, str(path))
    for name, value in (
        ("DOMAIN", REALM_NAME),
        ("RELAY_IP", "127.0.0.1"),
        ("TURN_PORT", turn.port),
        ("STATS_PORT", valkey.port),
        ("CLI_PORT", cli.port),
    ):
        monkeypatch.setattr(sc, name, value)
    yield valkey, cli, turn
    turn.close()
    cli.close()
    valkey.close()


def test_the_traffic_check(
    sc: ModuleType,
    failures: list[str],
    capsys: pytest.CaptureFixture[str],
    relay: tuple[FakeValkey, FakeCli, FakeTurn],
) -> None:
    valkey, cli, _ = relay
    sc.traffic_check()
    out = capsys.readouterr().out
    assert failures == [], out
    assert "切断 1 个，之后中继答 437" in out and "（220 字节）" in out
    # Its own session, under a label of the module's form that no account has.
    (cancelled,) = cli.cancelled
    assert re.fullmatch(r"psp :selfcheck-[0-9a-f]{12}", cli.commands[0])
    wait_until("the quit", lambda: cli.commands[-1:] == ["quit"])
    assert cli.commands[1:] == [f"cs {cancelled}", "quit"]
    assert ["AUTH", "usir", STATS_PASSWORD] in valkey.commands
    for secret in (STATS_PASSWORD, CLI_PASSWORD, "a-shared-secret-of-the-relay"):
        assert secret not in out


def test_the_traffic_check_without_the_relays_statistics_or_passwords(
    sc: ModuleType,
    failures: list[str],
    monkeypatch: pytest.MonkeyPatch,
    tmp_path: Path,
    relay: tuple[FakeValkey, FakeCli, FakeTurn],
) -> None:
    valkey, cli, _ = relay
    valkey.close()
    sc.traffic_check()
    assert failures == ["连不上中继的统计：ConnectionRefusedError"]
    monkeypatch.setattr(sc, "CLI_PASSWORD_PATH", str(tmp_path / "none"))
    sc.traffic_check()
    assert failures[1:] == [
        "中继的流量统计没有配好：relay.traffic.cli.password_path cannot be read"
    ]
    assert cli.commands == []


# -- services elsewhere -------------------------------------------------------------------


class _Elsewhere(BaseHTTPRequestHandler):
    """Another service: keys, categories and what goes wrong."""

    answers: ClassVar[dict[str, tuple[int, str]]] = {
        "/keys": (200, '{"keys": [{"kid": "1"}]}'),
        "/no-keys": (200, '{"keys": []}'),
        "/list": (200, "[1]"),
        "/page": (200, "<!doctype html>"),
        "/down": (503, "{}"),
        "/d/v1/categories": (200, '{"v": 1, "categories": [{"id": "c1"}]}'),
        "/release-3": (200, '{"v": 1, "release": 3, "security": 1, "date": "2027-01-03"}'),
        "/release-4": (200, '{"v": 1, "release": 4, "security": 4, "date": "2027-01-04"}'),
        "/release-6": (200, '{"v": 1, "release": 6, "security": 5, "date": "2027-01-06"}'),
        "/release-7": (200, '{"v": 1, "release": 7, "security": 3, "date": "2027-01-07"}'),
    }

    def do_GET(self) -> None:
        status, body = self.answers.get(self.path, (404, "{}"))
        self.send_response(status)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body.encode())

    def log_message(self, format: str, *args: Any) -> None:
        pass


@pytest.fixture
def elsewhere() -> Iterator[str]:
    server = ThreadingHTTPServer(("127.0.0.1", 0), _Elsewhere)
    thread = threading.Thread(target=server.serve_forever)
    thread.start()
    yield f"http://127.0.0.1:{server.server_port}"
    server.shutdown()
    thread.join()
    server.server_close()


@pytest.mark.parametrize(
    ("path", "problem"),
    [
        ("/keys", None),
        ("/no-keys", "应答不对"),
        ("/list", "应答不对"),
        ("/page", "应答不对"),
        ("/down", "503"),
        ("/nothing", "404"),
    ],
)
def test_what_another_service_answers(
    sc: ModuleType,
    monkeypatch: pytest.MonkeyPatch,
    elsewhere: str,
    path: str,
    problem: str | None,
) -> None:
    # The module's requests take no proxy from the environment, so neither does the check.
    monkeypatch.setenv("http_proxy", "http://127.0.0.1:1")
    assert sc.outside(elsewhere + path, "keys") == problem


def test_a_service_that_cannot_be_reached_is_a_note_and_not_a_failure(
    sc: ModuleType,
    monkeypatch: pytest.MonkeyPatch,
    failures: list[str],
    capsys: pytest.CaptureFixture[str],
    tmp_path: Path,
    elsewhere: str,
) -> None:
    with socket.socket() as unused:
        unused.bind(("127.0.0.1", 0))
        nobody = f"http://127.0.0.1:{unused.getsockname()[1]}/keys"
        for name, url in (("google", f"{elsewhere}/keys"), ("apple", nobody)):
            monkeypatch.setitem(DEFAULTS, name, replace(DEFAULTS[name], jwks_uri=url))
        config = tmp_path / "server.yaml"
        config.write_text(
            "modules:\n  - module: usir_synapse.UsirModule\n    config:\n"
            "      auth: {google: {client_ids: [a]}, apple: {client_ids: [b]}}\n"
            f"      directory: {{url: '{elsewhere}/d'}}\n"
        )
        monkeypatch.setattr(sc, "CONFIG_PATH", str(config))
        sc.outside_checks(sc.module_settings())
    assert failures == []
    assert capsys.readouterr().out.splitlines() == [
        "通过  连得上 Google 的签名公钥",
        "注意  现在连不上 Apple 的签名公钥（ConnectionRefusedError）："
        "核对不了它的身份令牌，用它的账号登录不了",
        "通过  连得上社群目录",
    ]


def test_a_server_that_uses_no_other_service_asks_nobody(
    sc: ModuleType, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    monkeypatch.setattr(sc, "outside", lambda *_: pytest.fail("asked"))
    sc.outside_checks({"auth": {"sms": {"provider": "webhook"}}})
    assert capsys.readouterr().out == ""


def mail_settings(port: int, **more: Any) -> dict[str, Any]:
    here = {"smtp_host": "127.0.0.1", "smtp_port": port, "smtp_security": "none"}
    return {"auth": {"email": {**here, "from": "codes@example.org", **more}}}


NO_MAIL = "：验证码的邮件发不出去，README.md 的“验证码发不出去”写着怎么办"
USER = {"smtp_user": "codes@example.org", "smtp_password": "made up"}


@pytest.mark.parametrize(
    ("answers", "user", "says"),
    [
        ({}, USER, "通过  邮件服务器让它登录"),
        ({}, {}, "通过  连得上邮件服务器"),
        (
            {"AUTH": "535 5.7.8 codes@example.org: no"},
            USER,
            "注意  邮件服务器不让这台服务器登录（SMTP 535），多半是用户名或者密码不对" + NO_MAIL,
        ),
        (
            {"EHLO": ""},
            USER,
            "注意  现在连不上邮件服务器（SMTPServerDisconnected）" + NO_MAIL,
        ),
    ],
)
def test_whether_the_mail_server_lets_this_one_in(
    sc: ModuleType,
    monkeypatch: pytest.MonkeyPatch,
    failures: list[str],
    capsys: pytest.CaptureFixture[str],
    answers: dict[str, str],
    user: dict[str, str],
    says: str,
) -> None:
    monkeypatch.setattr(sc, "DOMAIN", HERE)
    with SmtpSink() as sink:
        sink.answers.update(answers)
        sc.mail_check(mail_settings(sink.port, **user))
    # Not in the words of the mail server, which has addresses in them.
    assert capsys.readouterr().out == says + "\n"
    assert not {"MAIL", "RCPT", "DATA"} & set(sink.commands)
    # A failed check would have install.sh advise the operator to go back to the old version.
    assert failures == []


def test_a_mail_server_that_is_down_is_a_note(
    sc: ModuleType, failures: list[str], capsys: pytest.CaptureFixture[str]
) -> None:
    with socket.socket() as unused:
        unused.bind(("127.0.0.1", 0))
        sc.mail_check(mail_settings(unused.getsockname()[1], **USER))
    said = "注意  现在连不上邮件服务器（ConnectionRefusedError）" + NO_MAIL
    assert capsys.readouterr().out == said + "\n"
    assert failures == []
    readme = (SELFCHECK.parent / "README.md").read_text(encoding="utf-8")
    assert "\n### 验证码发不出去\n" in readme


def test_a_server_without_a_mail_server_has_none_to_ask(
    sc: ModuleType, capsys: pytest.CaptureFixture[str]
) -> None:
    sc.mail_check({"auth": {"sms": {"provider": "webhook"}}})
    assert capsys.readouterr().out == ""


@pytest.mark.parametrize(
    ("path", "says"),
    [
        ("/release-4", "通过  版本：第 4 版（2027-01-04），是最新的"),
        # The file is not there yet, or a copy of it is: never an older version to install.
        ("/release-3", "通过  版本：第 4 版（2027-01-04），是最新的"),
        (
            "/release-7",
            "注意  有新版本：第 7 版（2027-01-07），这台是第 4 版（2027-01-04）。"
            "升级：sudo usir-admin upgrade",
        ),
        (
            "/release-6",
            "注意  有安全更新：第 6 版（2027-01-06），这台是第 4 版（2027-01-04）。"
            "升级：sudo usir-admin upgrade",
        ),
        ("/nothing", "注意  查不到有没有新版本（404）。这台是第 4 版（2027-01-04）"),
        ("/page", "注意  查不到有没有新版本（应答不对）。这台是第 4 版（2027-01-04）"),
    ],
)
def test_whether_there_is_a_newer_version(
    sc: ModuleType,
    monkeypatch: pytest.MonkeyPatch,
    failures: list[str],
    capsys: pytest.CaptureFixture[str],
    elsewhere: str,
    path: str,
    says: str,
) -> None:
    """None of it is a failure: --ref may be installing an older version on purpose. This is
    the file from before the project has release keys."""
    monkeypatch.setattr(updates, "trusted_release_keys", lambda: ())
    monkeypatch.setattr(updates, "installed_release", lambda: updates.Release(4, 4, "2027-01-04"))
    sc.release_check({"auth": {"updates": {"url": elsewhere + path}}})
    assert capsys.readouterr().out == f"{says}\n"
    assert failures == []


@pytest.mark.parametrize(
    ("manifest", "says"),
    [
        (
            "signed",
            "注意  有安全更新：第 7 版（2027-01-10），这台是第 4 版（2027-01-04）。"
            "升级：sudo usir-admin upgrade",
        ),
        ("first-release", "通过  版本：第 4 版（2027-01-04），是最新的"),
        ("other-key", "注意  查不到有没有新版本（应答不对）。这台是第 4 版（2027-01-04）"),
        # The unsigned release.json does not count any more.
        (None, "注意  查不到有没有新版本（应答不对）。这台是第 4 版（2027-01-04）"),
    ],
)
def test_with_release_keys_only_a_signed_manifest_tells_of_a_newer_version(
    sc: ModuleType,
    monkeypatch: pytest.MonkeyPatch,
    failures: list[str],
    capsys: pytest.CaptureFixture[str],
    manifest: str | None,
    says: str,
) -> None:
    cases = {case["id"]: case for case in json.loads(MANIFESTS.read_text(encoding="utf-8"))["read"]}
    unsigned = {"text": _Elsewhere.answers["/release-7"][1], "trusted": cases["signed"]["trusted"]}
    case = unsigned if manifest is None else cases[manifest]
    monkeypatch.setattr(updates, "trusted_release_keys", lambda: tuple(case["trusted"]))
    monkeypatch.setattr(updates, "installed_release", lambda: updates.Release(4, 4, "2027-01-04"))
    monkeypatch.setattr(sc, "ask", lambda _: case["text"].encode())
    sc.release_check({"auth": {"updates": {"url": "https://example.org/signed-release.json"}}})
    assert capsys.readouterr().out == f"{says}\n"
    assert failures == []


def test_a_server_that_does_not_look_for_newer_versions(
    sc: ModuleType, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    monkeypatch.setattr(sc, "ask", lambda _: pytest.fail("asked"))
    monkeypatch.setattr(updates, "installed_release", lambda: updates.Release(4, 4, "2027-01-04"))
    sc.release_check({"auth": {}})
    assert capsys.readouterr().out == (
        "注意  这台是第 4 版（2027-01-04）。每天查新版本是关着的，请自己留意安全更新\n"
    )


# -- the disk and the certificates --------------------------------------------------------


@pytest.fixture
def watched(sc: ModuleType, monkeypatch: pytest.MonkeyPatch) -> dict[str, condition.Certificate]:
    """A server with a website of its own name, a roomy disk and the certificates that the
    test puts in."""
    certificates: dict[str, condition.Certificate] = {}
    roomy = condition.Disk(60 * condition.GB, 100 * condition.GB)
    monkeypatch.setattr(sc, "DOMAIN", HERE)
    monkeypatch.setattr(sc, "SITE_DOMAIN", HERE)
    monkeypatch.setattr(sc, "DIRECTORY_DOMAIN", "directory.example.org")
    monkeypatch.setattr(condition, "read_disk", lambda paths: roomy if "/data" in paths else None)

    def shown(names: list[str]) -> dict[str, condition.Certificate]:
        assert names == [HERE, "directory.example.org"]
        return certificates

    monkeypatch.setattr(condition, "read_certificates", shown)
    return certificates


def certificate(left_days: int) -> condition.Certificate:
    """One for 90 days."""
    now = int(time.time() * 1000)
    day = condition.DAY_MS
    return condition.Certificate(now - (90 - left_days) * day, now + left_days * day)


@pytest.mark.parametrize(
    ("timer", "result", "says", "does"),
    [
        ("active", "success", "通过  每天 03:30 自动备份\n", ""),
        ("inactive", "success", "注意  每天 03:30 的自动备份停着\n", "systemctl enable --now"),
        ("", "", "注意  每天 03:30 的自动备份停着\n", "systemctl enable --now"),
        ("active", "exit-code", "注意  每天 03:30 自动备份，上一次没有做成\n", "journalctl -u"),
    ],
)
def test_a_daily_backup_that_stopped_or_failed_is_a_note(
    sc: ModuleType,
    monkeypatch: pytest.MonkeyPatch,
    failures: list[str],
    capsys: pytest.CaptureFixture[str],
    timer: str,
    result: str,
    says: str,
    does: str,
) -> None:
    sc.backup_check()
    assert capsys.readouterr().out == ""  # nobody asked for one
    monkeypatch.setattr(sc, "BACKUP_DAILY", "03:30")
    monkeypatch.setattr(sc, "BACKUP_TIMER", timer)
    monkeypatch.setattr(sc, "BACKUP_RESULT", result)
    sc.backup_check()
    out = capsys.readouterr().out
    assert out.startswith(says) and does in out and out.count("\n") == (2 if does else 1)
    assert failures == []


@pytest.mark.parametrize(
    ("works", "says", "lines"),
    [
        (True, "有 7 个，最新的是 2026-12-28 03:30（UTC）做的", []),
        (False, "", ["没有等到回答"]),
        (False, "它的证书不对", ["它的证书不对"]),
        # What Docker says goes over several lines.
        (False, "docker: Error\n\nRun 'docker run --help'", ["docker: Error", "Run 'docker"]),
    ],
)
def test_cloud_storage_that_takes_no_backups_is_a_note(
    sc: ModuleType,
    monkeypatch: pytest.MonkeyPatch,
    failures: list[str],
    capsys: pytest.CaptureFixture[str],
    works: bool,
    says: str,
    lines: list[str],
) -> None:
    sc.copy_check()
    assert capsys.readouterr().out == ""  # it was not set up
    monkeypatch.setattr(sc, "COPY_TO", "s3.example.org")
    monkeypatch.setattr(sc, "COPY_WORKS", works)
    monkeypatch.setattr(sc, "COPY_SAYS", says)
    sc.copy_check()
    out = capsys.readouterr().out.splitlines()
    if works:
        assert out == [f"通过  备份再存一份到 s3.example.org：{says}"]
    else:
        assert out[0] == "注意  备份现在存不到 s3.example.org 去"
        assert "bin/backup --copy-check" in out[-1]
        for line, start in zip(out[1:-1], lines, strict=True):
            assert line.startswith(f"      {start}")
    assert failures == []


def test_the_room_on_the_disk_and_the_days_of_the_certificates(
    sc: ModuleType,
    watched: dict[str, condition.Certificate],
    failures: list[str],
    capsys: pytest.CaptureFixture[str],
) -> None:
    watched[HERE] = certificate(40)
    sc.condition_checks()
    day = condition.day_of(watched[HERE].expires_ts)
    assert capsys.readouterr().out.splitlines() == [
        "通过  磁盘还剩 60 GB，一共 100 GB",
        f"通过  {HERE} 的证书 {day}（UTC）到期，到期以前会自己续",
    ]  # and nothing about trying again
    assert failures == []


def test_a_low_disk_and_a_late_certificate_are_notes_that_say_what_to_do(
    sc: ModuleType,
    watched: dict[str, condition.Certificate],
    monkeypatch: pytest.MonkeyPatch,
    failures: list[str],
    capsys: pytest.CaptureFixture[str],
) -> None:
    low = condition.Disk(4 * condition.GB, 100 * condition.GB)
    monkeypatch.setattr(condition, "read_disk", lambda _paths: low)
    watched[HERE] = certificate(14)
    watched["directory.example.org"] = certificate(5)
    watched["push.example.org"] = certificate(40)
    error = f"HTTP 400 {ACME}dns - no valid A records found for {HERE}"
    monkeypatch.setattr(sc, "REFUSALS", refused(error))
    sc.condition_checks()
    out = capsys.readouterr().out
    assert "注意  磁盘还剩 4.0 GB，一共 100 GB。满了以后数据库会停下来" in out
    well, first, second = out.split("早就该续了，还没有续上\n")
    assert "通过  push.example.org 的证书" in well
    # The one that the CA refused, in its words, and one that nothing was logged of.
    assert "Let's Encrypt 没有签发：no valid A records found" in first
    assert "看 A 记录" in first
    assert "没有写为什么" in second
    # Told once, whatever the number of names: the proxy waits for hours by itself.
    assert "docker compose restart ingress" not in first
    assert "改好以后在安装目录里运行 docker compose restart ingress" in second
    # The server works: whoever installs an update must not think that it has failed.
    assert failures == []
    readme = (SELFCHECK.parent / "README.md").read_text(encoding="utf-8")
    assert "\n### 磁盘、备份和证书\n" in readme


# -- the push gateway -------------------------------------------------------------------

PUSH = "push.example.org"
APPS = ["org.usir.app.unifiedpush", "org.usir.app.ios"]


@pytest.mark.parametrize(
    ("apps", "known", "opened", "problem"),
    [
        (APPS, APPS, "", ""),
        (APPS, APPS[:1], "", "它不认得 org.usir.app.ios"),
        (APPS, [*APPS, "selfcheck"], "", "别的 App 的没有退回"),
        (APPS, APPS, "/_matrix/client/versions", "/_matrix/client/versions 200"),
        ([], [], "", "没有"),
    ],
)
def test_the_push_gateway_is_asked_without_sending_anything(
    sc: ModuleType,
    failures: list[str],
    monkeypatch: pytest.MonkeyPatch,
    apps: list[str],
    known: list[str],
    opened: str,
    problem: str,
) -> None:
    def request(method: str, path: str, body: Any = None, domain: str = "") -> tuple[int, Any]:
        assert domain == PUSH
        if method == "GET":
            return (200 if path == opened else 404), {}
        assert (method, path) == ("POST", "/_matrix/push/v1/notify")
        notification = body["notification"]
        # Without an event the gateway passes nothing on.
        assert "event_id" not in notification and "room_id" not in notification
        (device,) = notification["devices"]
        return 200, {"rejected": [] if device["app_id"] in known else [device["pushkey"]]}

    monkeypatch.setattr(sc, "request", request)
    monkeypatch.setattr(sc, "PUSH_DOMAIN", PUSH)
    monkeypatch.setattr(sc, "PUSH_APPS", apps)
    monkeypatch.setattr(sc, "push_unreachable", lambda: None)
    sc.push_checks()
    assert len(failures) == (1 if problem else 0)
    assert problem in "".join(failures)


@pytest.mark.parametrize(
    ("addresses", "answer", "problem"),
    [
        (["8.8.8.8", "2001:4860:4860::8888"], "404", None),
        (["8.8.8.8"], "ConnectionRefusedError", "ConnectionRefusedError"),
        (["8.8.8.8"], None, None),
        (["10.0.0.5"], "404", "10.0.0.5，不是公网地址"),
        (["127.0.0.1", "8.8.8.8"], "404", "127.0.0.1，不是公网地址"),
        ([], "404", "解析不到"),
    ],
)
def test_whether_this_server_reaches_its_own_push_gateway(
    sc: ModuleType,
    monkeypatch: pytest.MonkeyPatch,
    addresses: list[str],
    answer: str | None,
    problem: str | None,
) -> None:
    def getaddrinfo(name: str, port: int, **_: Any) -> list[Any]:
        assert (name, port) == (PUSH, 443)
        if not addresses:
            raise socket.gaierror
        return [(socket.AF_INET, socket.SOCK_STREAM, 6, "", (a, port)) for a in addresses]

    monkeypatch.setattr(sc.socket, "getaddrinfo", getaddrinfo)
    monkeypatch.setattr(sc, "PUSH_DOMAIN", PUSH)
    monkeypatch.setattr(sc, "outside", lambda url, member: answer)
    found = sc.push_unreachable()
    assert (found is None) if problem is None else (problem in found)


def test_the_push_gateway_answers_on_127_0_0_1_only(
    sc: ModuleType,
    failures: list[str],
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    monkeypatch.setattr(sc, "LOCAL_ONLY", ())
    with socket.create_server(("0.0.0.0", 0)) as service:  # noqa: S104
        monkeypatch.setattr(sc, "PUSH_PORT", service.getsockname()[1])
        other = [ipaddress.ip_address("127.0.0.2")]
        # A server without a gateway has nothing to check there.
        sc.local_only_check(other)
        assert capsys.readouterr().out == ""
        monkeypatch.setattr(sc, "PUSH_DOMAIN", PUSH)
        sc.local_only_check(other)
    assert len(failures) == 1 and "推送网关" in failures[0]


# -- the community directory on this server ---------------------------------------------


class Directory:
    """The directory behind the ingress proxy, which takes the assertions of one key."""

    def __init__(self, sc: ModuleType, monkeypatch: pytest.MonkeyPatch, tmp_path: Path) -> None:
        self.key = AssertionKey(bytes(range(32)))
        path = tmp_path / "directory_assertion_key"
        path.write_text(base64.b64encode(bytes(range(32))).decode("ascii") + "\n")
        self.settings = {"governance": {"directory_assertion_key_path": str(path)}}
        self.answers: dict[str, tuple[int, Any]] = {"/v1/categories": (200, {"categories": ["a"]})}
        self.anyone = False
        monkeypatch.setattr(sc, "DOMAIN", HERE)
        monkeypatch.setattr(sc, "DIRECTORY_DOMAIN", DIRECTORY)
        monkeypatch.setattr(sc, "request", self.request)
        monkeypatch.setattr(sc, "fetch", self.fetch)

    def request(self, method: str, path: str, body: Any = None, domain: str = "") -> Any:
        assert (method, body, domain) == ("GET", None, DIRECTORY)
        return self.answers.get(path, (404, {}))

    def fetch(self, method: str, path: str, *, extra: Any = None, domain: str = "") -> Any:
        assert (method, path, domain) == ("GET", "/admin/v1/session", DIRECTORY)
        return (200 if self.anyone or self.takes(extra or {}) else 401), {}, b""

    def takes(self, headers: dict[str, str]) -> bool:
        scheme, _, token = headers.get("Authorization", "").partition(" ")
        if scheme != "Bearer":
            return False
        shown = json.loads(base64.urlsafe_b64decode(token + "=" * (-len(token) % 4)))
        signed = {name: value for name, value in shown.items() if name != "sig"}
        return (
            self.key.sign(signed) == shown
            and (shown["issuer"], shown["audience"]) == (HERE, DIRECTORY)
            and 0 < shown["expires_ts"] - shown["issued_ts"] <= 10 * 60_000
        )


def test_the_directory_takes_what_this_servers_backend_signs_and_only_that(
    sc: ModuleType, failures: list[str], monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    directory = Directory(sc, monkeypatch, tmp_path)
    sc.directory_checks(directory.settings)
    assert failures == []
    # One with the configuration of another server, or of before --new-secrets.
    directory.key = AssertionKey(bytes(32))
    sc.directory_checks(directory.settings)
    assert len(failures) == 1 and "后台的 401，别人的 401" in failures[0]
    # And one that asks nobody who they are.
    directory.anyone = True
    sc.directory_checks(directory.settings)
    assert len(failures) == 2 and "后台的 200，别人的 200" in failures[1]


@pytest.mark.parametrize(
    ("path", "answer", "problem"),
    [
        ("/health", (200, None), "/health 200"),
        ("/_matrix/client/versions", (200, {}), "/_matrix/client/versions 200"),
        ("/v1/categories", (502, None), "社群目录可以访问（502）"),
        ("/v1/categories", (200, {"versions": []}), "社群目录可以访问"),
    ],
)
def test_the_directorys_name_leads_to_the_directory_and_nothing_else(
    sc: ModuleType,
    failures: list[str],
    monkeypatch: pytest.MonkeyPatch,
    tmp_path: Path,
    path: str,
    answer: tuple[int, Any],
    problem: str,
) -> None:
    directory = Directory(sc, monkeypatch, tmp_path)
    directory.answers[path] = answer
    sc.directory_checks(directory.settings)
    assert len(failures) == 1 and problem in failures[0]


@pytest.mark.parametrize("tls", ["acme", "internal"])
def test_a_directory_that_finds_no_listings_here_says_why(
    sc: ModuleType,
    failures: list[str],
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
    tmp_path: Path,
    tls: str,
) -> None:
    directory = Directory(sc, monkeypatch, tmp_path)
    monkeypatch.setattr(sc, "TLS", tls)
    monkeypatch.setattr(sc, "DIRECTORY_PROBLEM", f"{HERE} cannot be reached: connect_failed")
    sc.directory_checks(directory.settings)
    if tls == "acme":
        assert len(failures) == 1 and failures[0].endswith("cannot be reached: connect_failed")
    else:
        # Caddy's own certificates are for tests: no other server takes them either.
        assert failures == [] and "目录不认测试证书" in capsys.readouterr().out


def test_the_directory_gets_made_up_addresses_and_answers_on_127_0_0_1_only(
    sc: ModuleType, failures: list[str], monkeypatch: pytest.MonkeyPatch
) -> None:
    sent = []
    monkeypatch.setattr(sc, "wait_for_certificates", lambda: True)
    monkeypatch.setattr(sc, "fetch", lambda *args: sent.append(args))
    monkeypatch.setattr(sc, "DIRECTORY_DOMAIN", DIRECTORY)
    assert sc.plant() == 0
    searches = [(headers, domain) for _, path, _, headers, domain in filter(len5, sent)]
    assert [domain for _, domain in searches] == [DIRECTORY] * len(sc.PLANTED)
    assert [headers["X-Forwarded-For"] for headers, _ in searches] == list(sc.PLANTED)

    monkeypatch.setattr(sc, "LOCAL_ONLY", ())
    with socket.create_server(("0.0.0.0", 0)) as service:  # noqa: S104
        monkeypatch.setattr(sc, "DIRECTORY_PORT", service.getsockname()[1])
        sc.local_only_check([ipaddress.ip_address("127.0.0.2")])
    assert len(failures) == 1 and "社群目录" in failures[0]


def len5(call: tuple[Any, ...]) -> bool:
    """To another name than the server's: with the domain."""
    return len(call) == 5


# -- the website on this server ---------------------------------------------------------

SITE = "www.example.org"


class Website:
    """The pages of the website of the server HERE behind the ingress proxy."""

    def __init__(self, sc: ModuleType, monkeypatch: pytest.MonkeyPatch) -> None:
        self.headers = {
            "content-type": "text/html; charset=utf-8",
            "content-security-policy": "frame-ancestors 'none'",
        }
        self.pages = dict.fromkeys(sc.SITE_PAGES, "<!doctype html>")
        self.pages["/delete-account"] = f'<main data-server="{HERE}">'
        self.led_to = f"https://{SITE}/"
        monkeypatch.setattr(sc, "DOMAIN", HERE)
        monkeypatch.setattr(sc, "SITE_DOMAIN", SITE)
        monkeypatch.setattr(sc, "fetch", self.fetch)

    def fetch(
        self, method: str, path: str, _data: Any = None, _extra: Any = None, domain: str = ""
    ) -> Any:
        assert method == "GET"
        if domain == "":  # the server's own name
            assert path == "/"
            return (302, {"location": self.led_to}, b"")
        assert domain == SITE
        page = self.pages.get(path)
        return (200, self.headers, page.encode()) if page else (404, self.headers, b"none")


def test_the_website_answers_at_the_addresses_of_the_app(
    sc: ModuleType, failures: list[str], monkeypatch: pytest.MonkeyPatch
) -> None:
    website = Website(sc, monkeypatch)
    sc.site_checks()
    assert failures == []
    # An address that leads on to another one: the app is not opened then.
    del website.pages["/u"]
    sc.site_checks()
    assert len(failures) == 1 and "/u 404" in failures[0]
    # The home page for whatever is asked for.
    website.pages["/u"] = website.pages["/u/"] = "<!doctype html>"
    sc.site_checks()
    assert len(failures) == 2 and "没有的地址" in failures[1]


def test_the_website_of_another_server_or_without_its_headers_is_not_right(
    sc: ModuleType, failures: list[str], monkeypatch: pytest.MonkeyPatch
) -> None:
    website = Website(sc, monkeypatch)
    website.pages["/delete-account"] = '<main data-server="usir.example">'
    sc.site_checks()
    assert len(failures) == 1 and "注销页" in failures[0]
    website.headers["content-security-policy"] = ""
    website.pages["/delete-account"] = f'<main data-server="{HERE}">'
    sc.site_checks()
    assert len(failures) == 2 and "页面打得开" in failures[1]


def test_the_servers_own_name_leads_to_the_website(
    sc: ModuleType, failures: list[str], monkeypatch: pytest.MonkeyPatch
) -> None:
    website = Website(sc, monkeypatch)
    website.led_to = "https://usir.example/"
    sc.site_checks()
    assert len(failures) == 1 and "转到官网" in failures[0]
    # Under that name itself there is nothing to lead to.
    monkeypatch.setattr(sc, "DOMAIN", SITE)
    website.pages["/delete-account"] = f'<main data-server="{SITE}">'
    sc.site_checks()
    assert len(failures) == 1


def test_a_website_without_pages_says_how_to_find_out_why(
    sc: ModuleType, failures: list[str], monkeypatch: pytest.MonkeyPatch
) -> None:
    Website(sc, monkeypatch).pages.clear()
    sc.site_checks()
    assert "运行 bin/publish-site" in failures[0]


def test_the_certificate_of_the_website_is_waited_for_once(
    sc: ModuleType, monkeypatch: pytest.MonkeyPatch
) -> None:
    """It may be the server's own."""
    asked = []
    monkeypatch.setattr(sc, "DOMAIN", HERE)
    monkeypatch.setattr(sc, "PUSH_DOMAIN", "")
    monkeypatch.setattr(sc, "DIRECTORY_DOMAIN", "")
    monkeypatch.setattr(sc, "request", lambda *_, domain: asked.append(domain))
    for site, names in ((SITE, [HERE, SITE]), (HERE, [HERE]), ("", [HERE])):
        asked.clear()
        monkeypatch.setattr(sc, "SITE_DOMAIN", site)
        assert sc.wait_for_certificates()
        assert asked == names


def test_the_website_gets_made_up_addresses(
    sc: ModuleType, monkeypatch: pytest.MonkeyPatch
) -> None:
    sent = []
    monkeypatch.setattr(sc, "wait_for_certificates", lambda: True)
    monkeypatch.setattr(sc, "fetch", lambda *args: sent.append(args))
    monkeypatch.setattr(sc, "SITE_DOMAIN", SITE)
    assert sc.plant() == 0
    visits = [(headers, domain) for _, _, _, headers, domain in filter(len5, sent)]
    assert [domain for _, domain in visits] == [SITE] * len(sc.PLANTED)
    assert [headers["X-Forwarded-For"] for headers, _ in visits] == list(sc.PLANTED)
