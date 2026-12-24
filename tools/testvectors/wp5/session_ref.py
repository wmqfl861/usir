# SPDX-License-Identifier: AGPL-3.0-only
"""Reference implementation of the session layer of C5 (docs/protocol/wp5-session.md).

What a handshake binds (the prologue and the pre-shared key) and the handshake
itself, Noise_NNpsk0_25519_ChaChaPoly_SHA256 on WebRTC channels and
Noise_NKpsk0_25519_ChaChaPoly_SHA256 on face-to-face channels, written from
revision 34 of the Noise Protocol Framework specification. It exists only to generate
contracts/testvectors/p2p/handshake.json; the core library uses the snow crate
and is tested against the vectors. X25519 and ChaCha20-Poly1305 come from
`cryptography`; HMAC, HKDF and SHA-256 from the standard library.
"""

from __future__ import annotations

import hashlib
import hmac
import ipaddress
import struct
from dataclasses import dataclass, field
from typing import Any

from cryptography.exceptions import InvalidTag
from cryptography.hazmat.primitives.asymmetric.x25519 import X25519PrivateKey, X25519PublicKey
from cryptography.hazmat.primitives.ciphers.aead import ChaCha20Poly1305
from cryptography.hazmat.primitives.serialization import Encoding, PublicFormat

PROTOCOL_NAMES = {
    "webrtc": b"Noise_NNpsk0_25519_ChaChaPoly_SHA256",
    "local": b"Noise_NKpsk0_25519_ChaChaPoly_SHA256",
}
PROTOCOL_VERSION = 1
PROLOGUE_LABEL = b"usir.p2p"
PSK_INFO = {"webrtc": b"usir.p2p psk webrtc", "local": b"usir.p2p psk local"}
FINGERPRINT_ALGORITHM = "sha-256"
HASHLEN = 32
DHLEN = 32
TAGLEN = 16
MAX_MESSAGE_LEN = 65535
HANDSHAKE_MESSAGE_LEN = DHLEN + TAGLEN
# The nonce of the first message of a direction on the data channel for files. The
# keys are those of the other channel, whose nonces stay below.
FILES_NONCE = 2**63


class HandshakeFailed(Exception):
    """The peer's handshake message did not authenticate or was malformed."""


# ---------------------------------------------------------------------------
# The binding


def fingerprint_to_sdp(digest: bytes) -> str:
    return FINGERPRINT_ALGORITHM + " " + ":".join(f"{b:02X}" for b in digest)


def fingerprint_from_sdp(value: str) -> bytes:
    algorithm, _, hex_part = value.strip().partition(" ")
    if algorithm.lower() != FINGERPRINT_ALGORITHM:
        raise ValueError("not a sha-256 fingerprint")
    parts = hex_part.split(":")
    if len(parts) != 32 or any(len(p) != 2 for p in parts):
        raise ValueError("malformed fingerprint")
    return bytes(int(p, 16) for p in parts)


def _field(data: bytes) -> bytes:
    if len(data) > 0xFFFF:
        raise ValueError("a field of the prologue is too long")
    return struct.pack(">H", len(data)) + data


def encode_address(text: str) -> bytes:
    """4 or 6, the address bytes, the port as 2 bytes big-endian. No zones."""
    host, _, port = text.rpartition(":")
    if host.startswith("[") and host.endswith("]"):
        host = host[1:-1]
    if "%" in host:
        raise ValueError("the addresses of an invite have no zone")
    address = ipaddress.ip_address(host)
    kind = 4 if address.version == 4 else 6
    return bytes([kind]) + address.packed + struct.pack(">H", int(port))


def prologue(binding: dict[str, Any]) -> bytes:
    """The prologue: label, version, then length-prefixed fields (see the spec)."""
    out = PROLOGUE_LABEL + struct.pack(">I", binding.get("protocol_version", PROTOCOL_VERSION))
    if binding["kind"] == "webrtc":
        out += _field(b"webrtc") + _field(binding["room_id"].encode()) + _field(binding["session_id"].encode())
        for side in ("offerer", "answerer"):
            end = binding[side]
            out += _field(end["user_id"].encode()) + _field(end["device_id"].encode())
            out += _field(FINGERPRINT_ALGORITHM.encode()) + _field(fingerprint_from_sdp(end["fingerprint"]))
    elif binding["kind"] == "local":
        out += _field(b"local") + _field(binding["user_id"].encode()) + _field(binding["device_id"].encode())
        out += _field(bytes.fromhex(binding["public_key_hex"]))
        out += _field(b"".join(encode_address(a) for a in binding["addresses"]))
    else:
        raise ValueError(binding["kind"])
    return out


def hkdf_sha256(ikm: bytes, info: bytes, length: int = 32, salt: bytes = b"") -> bytes:
    """RFC 5869. An empty salt stands for HASHLEN zero bytes."""
    prk = hmac.new(salt or bytes(HASHLEN), ikm, hashlib.sha256).digest()
    out, block, counter = b"", b"", 1
    while len(out) < length:
        block = hmac.new(prk, block + info + bytes([counter]), hashlib.sha256).digest()
        out += block
        counter += 1
    return out[:length]


def psk(binding: dict[str, Any]) -> bytes:
    """HKDF-SHA256 over the offer's and the answer's nonce, or over the invite's key."""
    if binding["kind"] == "webrtc":
        ikm = bytes.fromhex(binding["offer_nonce_hex"]) + bytes.fromhex(binding["answer_nonce_hex"])
    else:
        ikm = bytes.fromhex(binding["key_hex"])
    if len(ikm) not in (32, 64):
        raise ValueError("nonces and keys are 32 bytes")
    return hkdf_sha256(ikm, PSK_INFO[binding["kind"]])


# ---------------------------------------------------------------------------
# Noise (specification revision 34, sections 4 to 9)


def _hash(data: bytes) -> bytes:
    return hashlib.sha256(data).digest()


def _hmac(key: bytes, data: bytes) -> bytes:
    return hmac.new(key, data, hashlib.sha256).digest()


def _noise_hkdf(chaining_key: bytes, ikm: bytes, outputs: int) -> tuple[bytes, ...]:
    temp = _hmac(chaining_key, ikm)
    out1 = _hmac(temp, b"\x01")
    out2 = _hmac(temp, out1 + b"\x02")
    if outputs == 2:
        return out1, out2
    return out1, out2, _hmac(temp, out2 + b"\x03")


def public_key(private: bytes) -> bytes:
    return X25519PrivateKey.from_private_bytes(private).public_key().public_bytes(Encoding.Raw, PublicFormat.Raw)


def _dh(private: bytes, public: bytes) -> bytes:
    return X25519PrivateKey.from_private_bytes(private).exchange(X25519PublicKey.from_public_bytes(public))


@dataclass
class CipherState:
    k: bytes | None = None
    n: int = 0

    def _nonce(self, n: int) -> bytes:
        return bytes(4) + struct.pack("<Q", n)

    def encrypt_with_ad(self, ad: bytes, plaintext: bytes) -> bytes:
        if self.k is None:
            return plaintext
        out = ChaCha20Poly1305(self.k).encrypt(self._nonce(self.n), plaintext, ad)
        self.n += 1
        return out

    def decrypt_with_ad(self, ad: bytes, ciphertext: bytes) -> bytes:
        if self.k is None:
            return ciphertext
        try:
            out = ChaCha20Poly1305(self.k).decrypt(self._nonce(self.n), ciphertext, ad)
        except InvalidTag as e:
            raise HandshakeFailed("does not authenticate") from e
        self.n += 1
        return out

    def encrypt_at(self, n: int, plaintext: bytes) -> bytes:
        """A transport message with an explicit nonce and no associated data."""
        assert self.k is not None
        return ChaCha20Poly1305(self.k).encrypt(self._nonce(n), plaintext, b"")

    def decrypt_at(self, n: int, ciphertext: bytes) -> bytes | None:
        assert self.k is not None
        try:
            return ChaCha20Poly1305(self.k).decrypt(self._nonce(n), ciphertext, b"")
        except InvalidTag:
            return None


@dataclass
class SymmetricState:
    h: bytes = b""
    ck: bytes = b""
    cs: CipherState = field(default_factory=CipherState)

    @classmethod
    def initialize(cls, protocol_name: bytes) -> SymmetricState:
        h = protocol_name.ljust(HASHLEN, b"\0") if len(protocol_name) <= HASHLEN else _hash(protocol_name)
        return cls(h=h, ck=h)

    def mix_key(self, ikm: bytes) -> None:
        self.ck, k = _noise_hkdf(self.ck, ikm, 2)
        self.cs = CipherState(k)

    def mix_hash(self, data: bytes) -> None:
        self.h = _hash(self.h + data)

    def mix_key_and_hash(self, ikm: bytes) -> None:
        self.ck, temp_h, k = _noise_hkdf(self.ck, ikm, 3)
        self.mix_hash(temp_h)
        self.cs = CipherState(k)

    def encrypt_and_hash(self, plaintext: bytes) -> bytes:
        ciphertext = self.cs.encrypt_with_ad(self.h, plaintext)
        self.mix_hash(ciphertext)
        return ciphertext

    def decrypt_and_hash(self, ciphertext: bytes) -> bytes:
        plaintext = self.cs.decrypt_with_ad(self.h, ciphertext)
        self.mix_hash(ciphertext)
        return plaintext

    def split(self) -> tuple[CipherState, CipherState]:
        k1, k2 = _noise_hkdf(self.ck, b"", 2)
        return CipherState(k1), CipherState(k2)


class Handshake:
    """One side of NNpsk0 (-> psk, e  <- e, ee) or of NKpsk0 (<- s ... -> psk, e, es  <- e, ee).

    NKpsk0 when the responder has a static key: `s` on the responder, its public
    key `rs` on the initiator.
    """

    def __init__(
        self,
        initiator: bool,
        prologue_bytes: bytes,
        psk_bytes: bytes,
        ephemeral: bytes,
        s: bytes | None = None,
        rs: bytes | None = None,
    ):
        self.initiator = initiator
        self.nk = s is not None or rs is not None
        if self.nk and (initiator != (rs is not None) or initiator == (s is not None)):
            raise ValueError("NK: the responder has s, the initiator rs")
        self.state = SymmetricState.initialize(PROTOCOL_NAMES["local" if self.nk else "webrtc"])
        self.state.mix_hash(prologue_bytes)
        self.s, self.rs = s, rs
        if self.nk:
            self.state.mix_hash(rs if rs is not None else public_key(s))  # <- s
        self.psk = psk_bytes
        self.e = ephemeral
        self.re: bytes | None = None
        self.position = 0  # messages through so far

    def _e_out(self) -> bytes:
        e_pub = public_key(self.e)
        self.state.mix_hash(e_pub)
        self.state.mix_key(e_pub)  # PSK handshakes mix every ephemeral key
        return e_pub

    def _e_in(self, re: bytes) -> None:
        self.re = re
        self.state.mix_hash(re)
        self.state.mix_key(re)

    def write_message(self, payload: bytes = b"") -> bytes:
        if self.position == 0 and self.initiator:
            self.state.mix_key_and_hash(self.psk)
            out = self._e_out()
            if self.nk:
                assert self.rs is not None
                self.state.mix_key(_dh(self.e, self.rs))  # es
        elif self.position == 1 and not self.initiator:
            out = self._e_out()
            assert self.re is not None
            self.state.mix_key(_dh(self.e, self.re))
        else:
            raise ValueError("not this side's turn")
        self.position += 1
        return out + self.state.encrypt_and_hash(payload)

    def read_message(self, message: bytes, allow_payload: bool = False) -> bytes:
        """Version 1 accepts exactly the two keys and the empty payload."""
        if len(message) < HANDSHAKE_MESSAGE_LEN or (not allow_payload and len(message) != HANDSHAKE_MESSAGE_LEN):
            raise HandshakeFailed("not a version 1 handshake message")
        if self.position == 0 and not self.initiator:
            self.state.mix_key_and_hash(self.psk)
            self._e_in(message[:DHLEN])
            if self.nk:
                assert self.s is not None
                self.state.mix_key(_dh(self.s, message[:DHLEN]))  # es
        elif self.position == 1 and self.initiator:
            self._e_in(message[:DHLEN])
            self.state.mix_key(_dh(self.e, message[:DHLEN]))
        else:
            raise ValueError("not the peer's turn")
        payload = self.state.decrypt_and_hash(message[DHLEN:])
        self.position += 1
        return payload

    def finish(self) -> tuple[CipherState, CipherState, bytes]:
        """(sending, receiving, handshake hash) of this side."""
        if self.position != 2:
            raise ValueError("the handshake is not finished")
        c1, c2 = self.state.split()
        return (c1, c2, self.state.h) if self.initiator else (c2, c1, self.state.h)


def sides(
    binding: dict[str, Any], initiator_e: bytes, responder_e: bytes, responder_s: bytes | None = None,
    initiator_binding: dict[str, Any] | None = None,
) -> tuple[Handshake, Handshake]:
    """The initiator (with its own view of the binding, if given) and the responder."""
    mine = initiator_binding or binding
    rs = bytes.fromhex(mine["public_key_hex"]) if mine["kind"] == "local" else None
    initiator = Handshake(True, prologue(mine), psk(mine), initiator_e, rs=rs)
    responder = Handshake(False, prologue(binding), psk(binding), responder_e, s=responder_s)
    return initiator, responder


def run(binding: dict[str, Any], initiator_e: bytes, responder_e: bytes, responder_s: bytes | None = None) -> dict[str, Any]:
    """Both sides with the same binding: the messages, the hash and the keys."""
    pro, key = prologue(binding), psk(binding)
    initiator, responder = sides(binding, initiator_e, responder_e, responder_s)
    m1 = initiator.write_message()
    responder.read_message(m1)
    m2 = responder.write_message()
    initiator.read_message(m2)
    i_send, i_recv, i_hash = initiator.finish()
    r_send, r_recv, r_hash = responder.finish()
    assert i_hash == r_hash
    return {
        "prologue": pro,
        "psk": key,
        "messages": [m1, m2],
        "hash": i_hash,
        "initiator": (i_send, i_recv),
        "responder": (r_send, r_recv),
    }
