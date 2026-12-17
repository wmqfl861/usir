# SPDX-License-Identifier: AGPL-3.0-only
"""The STUN and TURN messages of the installed server's self-check (server/deploy/selfcheck.py).

The self-check runs against coturn at the end of every install; these tests keep its
encoding right in CI, against the samples of RFC 5769 where they apply.
"""

from __future__ import annotations

import hashlib
import hmac
import importlib.util
import ipaddress
import re
import struct
import sys
from pathlib import Path
from types import ModuleType
from typing import Any

import pytest

SELFCHECK = Path(__file__).resolve().parents[3] / "deploy" / "selfcheck.py"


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


def test_no_logs_fail(sc: ModuleType, failures: list[str]) -> None:
    sc.log_checks([], own(sc))
    assert len(failures) == 1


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


def database(monkeypatch: pytest.MonkeyPatch, tables: dict[str, dict[str, list[Any]]]) -> None:
    class Error(Exception):
        pass

    class Connection:
        def cursor(self) -> FakeCursor:
            return FakeCursor(tables)

        def close(self) -> None:
            pass

    fake = ModuleType("psycopg2")
    fake.Error = Error  # type: ignore[attr-defined]
    fake.connect = lambda **kwargs: Connection()  # type: ignore[attr-defined]
    monkeypatch.setitem(sys.modules, "psycopg2", fake)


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
    database(monkeypatch, synapse_tables())
    sc.database_checks(own(sc))
    out = capsys.readouterr().out
    assert failures == []
    # Other parts' tables hold what people wrote; only the login and relay tables count.
    assert "2 个不同的地址，本机以外的 0 个" in out
    assert "（3 张表）" in out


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
