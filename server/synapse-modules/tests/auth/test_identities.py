# SPDX-License-Identifier: AGPL-3.0-only
"""Identities as keyed hashes: the key, email addresses, the identity table."""

from __future__ import annotations

import base64

import pytest

from tests.auth.harness import Server, make_server
from usir_synapse.auth.identities import (
    MIN_KEY_BYTES,
    Identities,
    IdentityKey,
    IdentityKeyMismatchError,
    normalize_email,
)
from usir_synapse.common.testing import resolve

KEY = IdentityKey(bytes(range(32)))


# -- the key ------------------------------------------------------------------------


def test_the_key_reads_standard_and_url_safe_base64() -> None:
    raw = bytes(range(250, 256)) + bytes(range(26)) + b"\xfb\xff"
    standard = base64.b64encode(raw).decode()
    url_safe = base64.urlsafe_b64encode(raw).decode().rstrip("=")
    assert "+" in standard or "/" in standard
    for text in (standard, url_safe, f"  {standard}\n", standard[:20] + "\n" + standard[20:]):
        assert IdentityKey.parse(text).fingerprint == IdentityKey(raw).fingerprint


@pytest.mark.parametrize(
    "text", ["", "not base64!", base64.b64encode(b"x" * (MIN_KEY_BYTES - 1)).decode()]
)
def test_short_or_broken_keys_are_refused(text: str) -> None:
    with pytest.raises(ValueError) as raised:
        IdentityKey.parse(text)
    assert text.strip() == "" or text not in str(raised.value)


def test_digests_separate_kinds_values_and_keys() -> None:
    other = IdentityKey(bytes(range(1, 33)))
    digest = KEY.digest("email", "a@example.org")
    assert len(digest) == 64
    assert digest == KEY.digest("email", "a@example.org")
    assert digest != KEY.digest("email", "b@example.org")
    assert digest != KEY.digest("phone", "a@example.org")
    assert digest != other.digest("email", "a@example.org")
    assert KEY.fingerprint != other.fingerprint
    with pytest.raises(ValueError):
        KEY.digest("key", "anything")


def test_the_key_never_shows_in_its_repr() -> None:
    key = IdentityKey(b"S" * 32)
    assert "SSSS" not in repr(key)
    assert key.fingerprint not in repr(key)


# -- email addresses ---------------------------------------------------------------


@pytest.mark.parametrize(
    ("raw", "normal"),
    [
        ("alice@example.org", "alice@example.org"),
        ("  Alice.Smith@Example.ORG ", "alice.smith@example.org"),
        ("bob+tag@sub.example.co.uk", "bob+tag@sub.example.co.uk"),
        ("carol@example.org.", "carol@example.org"),
        ("dave@bücher.example", "dave@xn--bcher-kva.example"),
        ("o'neil_x-y@a-b.example", "o'neil_x-y@a-b.example"),
    ],
)
def test_addresses_are_normalized(raw: str, normal: str) -> None:
    assert normalize_email(raw) == normal


@pytest.mark.parametrize(
    "raw",
    [
        "",
        "alice",
        "@example.org",
        "alice@",
        "alice@localhost",
        "alice@example",
        "alice@192.168.0.1",
        "alice@[192.168.0.1]",
        '"alice smith"@example.org',
        "alice..smith@example.org",
        ".alice@example.org",
        "alice.@example.org",
        "alice smith@example.org",
        "alice@exa mple.org",
        "alice@-example.org",
        "alice@example-.org",
        "alice@example..org",
        "ålice@example.org",
        "alice\r\nBcc: x@example.org",
        "a" * 65 + "@example.org",
        "alice@" + "a" * 64 + ".org",
        "alice@" + ".".join(["a" * 60] * 5),
    ],
)
def test_odd_addresses_are_refused(raw: str) -> None:
    with pytest.raises(ValueError) as raised:
        normalize_email(raw)
    assert raw == "" or raw not in str(raised.value)


# -- the table -----------------------------------------------------------------------


@pytest.fixture
def identities(server: Server) -> Identities:
    return server.auth.identities


def test_claims_bind_once(identities: Identities) -> None:
    digest = KEY.digest("email", "a@example.org")
    assert resolve(identities.owner("email", digest)) is None
    assert resolve(identities.claim("email", digest, "@u1:hs1.usir.test")) == "@u1:hs1.usir.test"
    assert resolve(identities.claim("email", digest, "@u2:hs1.usir.test")) == "@u1:hs1.usir.test"
    assert resolve(identities.owner("email", digest)) == "@u1:hs1.usir.test"
    assert resolve(identities.owner("phone", digest)) is None
    assert resolve(identities.kinds_of("@u1:hs1.usir.test")) == ["email"]


def test_release_only_undoes_ones_own_claim(identities: Identities) -> None:
    digest = KEY.digest("email", "a@example.org")
    resolve(identities.claim("email", digest, "@u1:hs1.usir.test"))
    resolve(identities.release("email", digest, "@u2:hs1.usir.test"))
    assert resolve(identities.owner("email", digest)) == "@u1:hs1.usir.test"
    resolve(identities.release("email", digest, "@u1:hs1.usir.test"))
    assert resolve(identities.owner("email", digest)) is None


def test_forgetting_an_account_frees_its_identities(identities: Identities) -> None:
    for kind in ("email", "google"):
        resolve(identities.claim(kind, KEY.digest(kind, "x"), "@u1:hs1.usir.test"))
    resolve(identities.claim("email", KEY.digest("email", "y"), "@u2:hs1.usir.test"))
    assert resolve(identities.forget_user("@u1:hs1.usir.test")) == 2
    assert resolve(identities.kinds_of("@u1:hs1.usir.test")) == []
    assert resolve(identities.kinds_of("@u2:hs1.usir.test")) == ["email"]


def test_the_table_holds_no_address(server: Server) -> None:
    started = make_server(email=True)
    started.email_login("alice@example.org")
    dump = "\n".join(started.api.db.conn.iterdump())
    assert "alice" not in dump
    assert "example.org" not in dump


def test_the_identity_key_cannot_change_under_stored_identities() -> None:
    first = make_server(email=True)
    first.email_login("alice@example.org")
    other_key = base64.b64encode(b"\x07" * 32).decode()
    with pytest.raises(IdentityKeyMismatchError):
        resolve(first.auth.identities.check_key(IdentityKey.parse(other_key)))
    # A restart with another key refuses to serve, rather than hand out new accounts.
    raw = {"auth": {"identity_key": other_key, "email": {"smtp_host": "h", "from": "a@b.org"}}}
    make_server(raw, restart_of=first, expect_start=False)
    # The same key starts again.
    again = make_server(email=True, restart_of=first)
    assert again.email_login("alice@example.org")["new_account"] is False
