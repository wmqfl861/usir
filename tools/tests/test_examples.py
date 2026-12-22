# SPDX-License-Identifier: AGPL-3.0-only
"""The signed and sealed examples in contracts/ are real: their signatures verify and
the sealed record opens. Checked with `cryptography` (OpenSSL) and the standard library,
not with the code that produced them (PyNaCl)."""

import base64
import json
import struct
from pathlib import Path

import pytest
from cryptography.exceptions import InvalidSignature, InvalidTag
from cryptography.hazmat.primitives import hashes
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey, Ed25519PublicKey
from cryptography.hazmat.primitives.ciphers.aead import ChaCha20Poly1305
from cryptography.hazmat.primitives.kdf.hkdf import HKDF
from cryptography.hazmat.primitives.serialization import Encoding, PublicFormat

CONTRACTS = Path(__file__).resolve().parents[2] / "contracts"
# Public test keys only: RFC 8032 section 7.1 TEST 1 and the seed bytes 0..31.
TEST1_PUBLIC = "11qYAYKxCrfVS_7TyWQHOg7hcvPapiMlrwIaaPcHURo"
RELEASE_TEST_SEED = bytes(range(32))
# The sealed examples: record key bytes 0..31, own account as below (sealed-record.md).
RECORD_TEST_KEY = bytes(range(32))
SEALED_OWNER = "@uaaaaaaaaaaaaaaaa:hs1.usir.test"


def _unb64url(text: str) -> bytes:
    return base64.urlsafe_b64decode(text + "=" * (-len(text) % 4))


def _canonical(value: object) -> bytes:
    return json.dumps(value, ensure_ascii=False, separators=(",", ":"), sort_keys=True).encode()


def _schema(rel: str) -> dict:
    return json.loads((CONTRACTS / rel).read_text(encoding="utf-8"))


def _verify(obj: dict, public_key: str) -> None:
    body = {k: v for k, v in obj.items() if k != "sig"}
    key = Ed25519PublicKey.from_public_bytes(_unb64url(public_key))
    key.verify(_unb64url(obj["sig"]), _canonical(body))


def test_identity_declarations_verify() -> None:
    examples = _schema("formats/identity-declaration.schema.json")["examples"]
    assert examples
    for decl in examples:
        assert decl["ctx"] == "usir:identity-declaration:v1"
        _verify(decl, decl["current_key"])
        previous = decl["root_key"]
        for rotation in decl["chain"]:
            assert rotation["ctx"] == "usir:key-rotation:v1"
            assert rotation["prev_key"] == previous
            _verify(rotation, rotation["prev_key"])
            previous = rotation["new_key"]
        assert previous == decl["current_key"]


def test_key_rotation_and_login_verify() -> None:
    for rotation in _schema("formats/key-rotation.schema.json")["examples"]:
        _verify(rotation, rotation["prev_key"])
    for login in _schema("formats/key-login.schema.json")["examples"]:
        assert login["ctx"] == "usir:key-login:v1"
        _verify(login, TEST1_PUBLIC)


def test_android_release_verifies() -> None:
    public = Ed25519PrivateKey.from_private_bytes(RELEASE_TEST_SEED).public_key()
    raw = base64.urlsafe_b64encode(public.public_bytes(Encoding.Raw, PublicFormat.Raw)).rstrip(b"=")
    for release in _schema("formats/android-release.schema.json")["examples"]:
        _verify(release, raw.decode())
        tampered = dict(release, version_code=release["version_code"] + 1)
        with pytest.raises(InvalidSignature):
            _verify(tampered, raw.decode())


# XChaCha20-Poly1305 from HChaCha20 (draft-irtf-cfrg-xchacha) and OpenSSL's ChaCha20-Poly1305.


def _quarter_round(s: list[int], a: int, b: int, c: int, d: int) -> None:
    def rotl(v: int, n: int) -> int:
        return ((v << n) | (v >> (32 - n))) & 0xFFFFFFFF

    s[a] = (s[a] + s[b]) & 0xFFFFFFFF
    s[d] = rotl(s[d] ^ s[a], 16)
    s[c] = (s[c] + s[d]) & 0xFFFFFFFF
    s[b] = rotl(s[b] ^ s[c], 12)
    s[a] = (s[a] + s[b]) & 0xFFFFFFFF
    s[d] = rotl(s[d] ^ s[a], 8)
    s[c] = (s[c] + s[d]) & 0xFFFFFFFF
    s[b] = rotl(s[b] ^ s[c], 7)


def _hchacha20(key: bytes, nonce16: bytes) -> bytes:
    state = [0x61707865, 0x3320646E, 0x79622D32, 0x6B206574]
    state += list(struct.unpack("<8L", key)) + list(struct.unpack("<4L", nonce16))
    for _ in range(10):
        for a, b, c, d in ((0, 4, 8, 12), (1, 5, 9, 13), (2, 6, 10, 14), (3, 7, 11, 15)):
            _quarter_round(state, a, b, c, d)
        for a, b, c, d in ((0, 5, 10, 15), (1, 6, 11, 12), (2, 7, 8, 13), (3, 4, 9, 14)):
            _quarter_round(state, a, b, c, d)
    return struct.pack("<8L", *state[0:4], *state[12:16])


def _xchacha20poly1305_open(key: bytes, nonce: bytes, ciphertext: bytes, aad: bytes) -> bytes:
    assert len(key) == 32 and len(nonce) == 24
    subkey = _hchacha20(key, nonce[:16])
    return ChaCha20Poly1305(subkey).decrypt(bytes(4) + nonce[16:], ciphertext, aad)


def test_hchacha20_matches_the_draft_test_vector() -> None:
    # draft-irtf-cfrg-xchacha-03, section 2.2.1.
    key = bytes.fromhex("000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f")
    nonce = bytes.fromhex("000000090000004a0000000031415927")
    expected = "82413b4227b27bfed30e42508a877d73a0f9e4d58a74a853c12ec41326d3ecdc"
    assert _hchacha20(key, nonce).hex() == expected


def _derive(record_key: bytes, label: bytes, length: int) -> bytes:
    # sealed-record.md, "派生": HKDF-SHA256 with an empty salt.
    return HKDF(algorithm=hashes.SHA256(), length=length, salt=None, info=label).derive(record_key)


def _open_peer_record(envelope: dict, ctx: str, room_id: str, user_id: str) -> bytes:
    kid = _derive(RECORD_TEST_KEY, b"usir-sealed-v1:kid", 8)
    assert envelope["kid"] == base64.urlsafe_b64encode(kid).rstrip(b"=").decode()
    aad = _canonical({"ctx": ctx, "room_id": room_id, "user_id": user_id})
    return _xchacha20poly1305_open(
        _derive(RECORD_TEST_KEY, b"usir-sealed-v1:key", 32),
        _unb64url(envelope["nonce"]),
        _unb64url(envelope["ciphertext"]),
        aad,
    )


def test_the_sealed_peer_record_opens_to_its_plaintext_example() -> None:
    schema = _schema("events/dm/org.usir.dm.peer.schema.json")
    meta = schema["x-usir"]
    envelope = schema["examples"][0]
    plaintext = meta["plaintext_examples"][0]
    assert envelope["format"] == "usir-sealed-v1"
    opened = _open_peer_record(envelope, meta["sealed_ctx"], plaintext["room_id"], SEALED_OWNER)
    assert opened == _canonical(plaintext)
    # The format's own example is the same record.
    assert _schema("formats/sealed-record.schema.json")["examples"][0] == envelope


@pytest.mark.parametrize(
    ("field", "value"),
    [
        ("room_id", "!otherRoom:hs1.usir.test"),
        ("user_id", "@ubbbbbbbbbbbbbbbb:hs1.usir.test"),
        ("ctx", "usir:test:v1"),
    ],
)
def test_the_sealed_record_does_not_move_to_another_room_or_account(field: str, value: str) -> None:
    schema = _schema("events/dm/org.usir.dm.peer.schema.json")
    envelope = schema["examples"][0]
    args = {
        "ctx": schema["x-usir"]["sealed_ctx"],
        "room_id": schema["x-usir"]["plaintext_examples"][0]["room_id"],
        "user_id": SEALED_OWNER,
    }
    args[field] = value
    with pytest.raises(InvalidTag):
        _open_peer_record(envelope, **args)


def test_a_changed_ciphertext_does_not_open() -> None:
    schema = _schema("events/dm/org.usir.dm.peer.schema.json")
    envelope = dict(schema["examples"][0])
    raw = bytearray(_unb64url(envelope["ciphertext"]))
    raw[0] ^= 1
    envelope["ciphertext"] = base64.urlsafe_b64encode(bytes(raw)).rstrip(b"=").decode()
    room_id = schema["x-usir"]["plaintext_examples"][0]["room_id"]
    with pytest.raises(InvalidTag):
        _open_peer_record(envelope, schema["x-usir"]["sealed_ctx"], room_id, SEALED_OWNER)
