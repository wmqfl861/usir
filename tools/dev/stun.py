# SPDX-License-Identifier: AGPL-3.0-only
"""A minimal TURN client over UDP (standard library only), for the smoke test.

It does one thing: allocate a relay with long-term credentials (RFC 8656) and
release it again, which shows that coturn accepts the credentials of the TURN
REST convention. ``turn_rest_credentials`` makes such credentials from the
shared secret.
"""

from __future__ import annotations

import base64
import hashlib
import hmac
import ipaddress
import os
import socket
import struct
import time
import zlib
from dataclasses import dataclass

MAGIC = 0x2112A442
ALLOCATE, REFRESH = 0x0003, 0x0004
SUCCESS, ERROR = 0x0100, 0x0110
ATTR_USERNAME = 0x0006
ATTR_MESSAGE_INTEGRITY = 0x0008
ATTR_ERROR_CODE = 0x0009
ATTR_LIFETIME = 0x000D
ATTR_REALM = 0x0014
ATTR_NONCE = 0x0015
ATTR_XOR_RELAYED_ADDRESS = 0x0016
ATTR_REQUESTED_TRANSPORT = 0x0019
ATTR_XOR_MAPPED_ADDRESS = 0x0020
ATTR_FINGERPRINT = 0x8028
UDP = 17


class TurnError(Exception):
    def __init__(self, code: int, reason: str) -> None:
        super().__init__(f"TURN error {code} {reason}")
        self.code = code


@dataclass
class Allocation:
    relayed: tuple[str, int]
    mapped: tuple[str, int]
    lifetime_s: int


def turn_rest_credentials(secret: str, name: str, valid_s: int = 600) -> tuple[str, str]:
    """User name "<expiry>:<name>" and password base64(HMAC-SHA1(secret, user name))."""
    username = f"{int(time.time()) + valid_s}:{name}"
    digest = hmac.new(secret.encode(), username.encode(), hashlib.sha1).digest()
    return username, base64.b64encode(digest).decode()


def _attr(kind: int, value: bytes) -> bytes:
    padding = (4 - len(value) % 4) % 4
    return struct.pack("!HH", kind, len(value)) + value + b"\0" * padding


def _message(kind: int, txid: bytes, attrs: bytes, key: bytes | None) -> bytes:
    if key is not None:
        # The length in the header covers MESSAGE-INTEGRITY when it is computed.
        header = struct.pack("!HHI", kind, len(attrs) + 24, MAGIC) + txid
        mac = hmac.new(key, header + attrs, hashlib.sha1).digest()
        attrs += _attr(ATTR_MESSAGE_INTEGRITY, mac)
    header = struct.pack("!HHI", kind, len(attrs) + 8, MAGIC) + txid
    crc = (zlib.crc32(header + attrs) ^ 0x5354554E) & 0xFFFFFFFF
    attrs += _attr(ATTR_FINGERPRINT, struct.pack("!I", crc))
    return struct.pack("!HHI", kind, len(attrs), MAGIC) + txid + attrs


def _parse(data: bytes, txid: bytes) -> tuple[int, dict[int, bytes]]:
    kind, length, magic = struct.unpack("!HHI", data[:8])
    if magic != MAGIC or data[8:20] != txid:
        raise TurnError(0, "response does not match the request")
    attrs: dict[int, bytes] = {}
    pos = 20
    while pos + 4 <= 20 + length:
        attr_kind, attr_len = struct.unpack("!HH", data[pos : pos + 4])
        attrs.setdefault(attr_kind, data[pos + 4 : pos + 4 + attr_len])
        pos += 4 + attr_len + (4 - attr_len % 4) % 4
    return kind, attrs


def _xor_address(value: bytes) -> tuple[str, int]:
    family, xport = struct.unpack("!xBH", value[:4])
    port = xport ^ (MAGIC >> 16)
    if family != 1:
        raise TurnError(0, "only IPv4 relay addresses are expected here")
    (xaddr,) = struct.unpack("!I", value[4:8])
    return str(ipaddress.IPv4Address(xaddr ^ MAGIC)), port


def _error(attrs: dict[int, bytes]) -> TurnError:
    value = attrs.get(ATTR_ERROR_CODE, b"\0\0\0\0")
    code = (value[2] & 0x7) * 100 + value[3]
    return TurnError(code, value[4:].decode(errors="replace"))


class _Exchange:
    def __init__(self, host: str, port: int, timeout_s: float) -> None:
        self._sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        self._sock.settimeout(timeout_s)
        self._target = (host, port)

    def send(self, kind: int, attrs: bytes, key: bytes | None) -> tuple[int, dict[int, bytes]]:
        txid = os.urandom(12)
        request = _message(kind, txid, attrs, key)
        for _ in range(3):
            self._sock.sendto(request, self._target)
            try:
                data, _ = self._sock.recvfrom(2048)
            except TimeoutError:
                continue
            return _parse(data, txid)
        raise TurnError(0, f"no answer from {self._target[0]}:{self._target[1]}")

    def close(self) -> None:
        self._sock.close()


def allocate_and_release(
    host: str, port: int, username: str, password: str, timeout_s: float = 2.0
) -> Allocation:
    """Allocate a UDP relay, then release it. Raises TurnError when refused."""
    exchange = _Exchange(host, port, timeout_s)
    try:
        transport = _attr(ATTR_REQUESTED_TRANSPORT, bytes([UDP, 0, 0, 0]))
        kind, attrs = exchange.send(ALLOCATE, transport, None)
        if kind != ALLOCATE | ERROR or ATTR_NONCE not in attrs or ATTR_REALM not in attrs:
            raise TurnError(0, "expected a 401 challenge with realm and nonce")
        realm, nonce = attrs[ATTR_REALM], attrs[ATTR_NONCE]
        key = hashlib.md5(f"{username}:{realm.decode()}:{password}".encode()).digest()
        auth = (
            _attr(ATTR_USERNAME, username.encode())
            + _attr(ATTR_REALM, realm)
            + _attr(ATTR_NONCE, nonce)
        )
        kind, attrs = exchange.send(ALLOCATE, transport + auth, key)
        if kind != ALLOCATE | SUCCESS:
            raise _error(attrs)
        allocation = Allocation(
            relayed=_xor_address(attrs[ATTR_XOR_RELAYED_ADDRESS]),
            mapped=_xor_address(attrs[ATTR_XOR_MAPPED_ADDRESS]),
            lifetime_s=struct.unpack("!I", attrs[ATTR_LIFETIME])[0],
        )
        kind, attrs = exchange.send(REFRESH, _attr(ATTR_LIFETIME, struct.pack("!I", 0)) + auth, key)
        if kind != REFRESH | SUCCESS:
            raise _error(attrs)
        return allocation
    finally:
        exchange.close()
