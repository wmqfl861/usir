# SPDX-License-Identifier: AGPL-3.0-only
"""The STUN and TURN messages of the installed server's self-check (server/deploy/selfcheck.py).

The self-check runs against coturn at the end of every install; these tests keep its
encoding right in CI, against the samples of RFC 5769 where they apply.
"""

from __future__ import annotations

import hashlib
import hmac
import importlib.util
import struct
import sys
from pathlib import Path
from types import ModuleType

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
    assert sc.main() == 2
    assert "selfcheck.sh" in capsys.readouterr().err
