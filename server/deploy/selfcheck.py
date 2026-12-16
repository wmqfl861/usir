# SPDX-License-Identifier: AGPL-3.0-only
"""Self-check of an installed U社 server, run inside its Synapse container.

``selfcheck.sh`` (installed as ``<USIR_HOME>/bin/selfcheck``) pipes this file into
``python -I -`` in the Synapse container, as Synapse's user, with these variables:

    USIR_CHECK_DOMAIN     the server name
    USIR_CHECK_TLS        acme or internal
    USIR_CHECK_CA         internal only: Caddy's root certificate (PEM)
    USIR_CHECK_RELAY_IP   the address of this host that relay clients reach
    USIR_CHECK_PUBLIC_IP  the public address the relay must hand out

Every request goes to the ingress proxy on this host (127.0.0.1:443, with the server
name for SNI and the certificate check) or to the relay on USIR_CHECK_RELAY_IP, so
the check needs no DNS and leaves this host only through its own addresses. It
prints one line per check and exits 1 if any failed. It prints no secret.
"""

from __future__ import annotations

import hashlib
import hmac
import http.client
import importlib.util
import ipaddress
import json
import os
import secrets
import socket
import ssl
import struct
import sys
import time
from collections.abc import Callable
from dataclasses import dataclass, field
from typing import Any

# Read again by main(); empty when the file is imported by its tests
# (server/synapse-modules/tests/deploy/).
DOMAIN = os.environ.get("USIR_CHECK_DOMAIN", "")
TLS = os.environ.get("USIR_CHECK_TLS", "acme")
CA = os.environ.get("USIR_CHECK_CA") or None
RELAY_IP = os.environ.get("USIR_CHECK_RELAY_IP", "")
PUBLIC_IP = os.environ.get("USIR_CHECK_PUBLIC_IP", "")
TURN_PORT = 3478
TURN_SECRET_PATH = "/run/usir/turn_secret"  # noqa: S105 - a path
#: Let's Encrypt usually answers within a minute of the first start.
CERTIFICATE_WAIT_S = 180

failures: list[str] = []


def report(ok: bool, text: str) -> None:
    print(("通过  " if ok else "没通过 ") + text, flush=True)
    if not ok:
        failures.append(text)


# ---- HTTPS through the ingress proxy ------------------------------------------------


def tls_context() -> ssl.SSLContext:
    if TLS == "internal":
        return ssl.create_default_context(cadata=CA)
    return ssl.create_default_context()


class LocalHTTPS(http.client.HTTPSConnection):
    """To the ingress proxy on this host, checked against the server name."""

    def connect(self) -> None:
        sock = socket.create_connection(("127.0.0.1", 443), self.timeout)
        self.sock = self._context.wrap_socket(sock, server_hostname=DOMAIN)


def fetch(method: str, path: str, data: str | None = None) -> tuple[int, dict[str, str], bytes]:
    """Status, headers (lower-case names) and body of one request through the ingress."""
    conn = LocalHTTPS(DOMAIN, 443, timeout=15, context=tls_context())
    headers = {"Host": DOMAIN}
    if data is not None:
        headers["Content-Type"] = "application/json"
    try:
        conn.request(method, path, body=data, headers=headers)
        response = conn.getresponse()
        raw = response.read()
    finally:
        conn.close()
    return response.status, {k.lower(): v for k, v in response.getheaders()}, raw


def request(method: str, path: str, body: Any = None) -> tuple[int, Any]:
    status, _, raw = fetch(method, path, None if body is None else json.dumps(body))
    try:
        answer = json.loads(raw) if raw else None
    except ValueError:
        answer = None
    return status, answer


def wait_for_certificate() -> bool:
    deadline = time.monotonic() + CERTIFICATE_WAIT_S
    while True:
        try:
            status, answer = request("GET", "/_matrix/client/versions")
        except (OSError, http.client.HTTPException) as e:
            if time.monotonic() > deadline:
                report(False, f"经入口代理连不上，或者证书不对：{type(e).__name__}: {e}")
                return False
            time.sleep(5)
            continue
        ok = status == 200 and isinstance(answer, dict) and "versions" in answer
        report(ok, f"客户端接口经入口代理可以访问，证书有效（{status}）")
        return ok


def http_checks() -> None:
    status, answer = request("GET", "/.well-known/matrix/server")
    expected = f"{DOMAIN}:443"
    got = answer.get("m.server") if isinstance(answer, dict) else None
    report(status == 200 and got == expected, f"联邦走 443 端口（.well-known 答 {got}）")

    status, answer = request("GET", "/_matrix/key/v2/server")
    name = answer.get("server_name") if isinstance(answer, dict) else None
    report(status == 200 and name == DOMAIN, f"服务器的签名公钥可以取到（server_name {name}）")

    status, _ = request("GET", "/_matrix/federation/v1/version")
    report(status == 200, f"联邦接口可以访问（{status}）")

    status, answer = request("GET", "/_usir/client/v1/server_info")
    info = answer if isinstance(answer, dict) else {}
    report(status == 200 and bool(info), f"服务器信息接口可以访问（{status}）")
    registration = info.get("registration") or {}
    methods = registration.get("methods") or []
    report(bool(methods), f"开放的注册方式：{'、'.join(methods) if methods else '没有'}")
    required = registration.get("invite_code_required")
    print(f"      注册{'要' if required else '不要'}邀请码（可调数值 auth.invite_code_required）")
    relay = info.get("relay") or {}
    report(relay.get("available") is True, "服务器信息里有中继")

    status, headers, body = fetch("GET", "/admin/")
    page = (
        status == 200
        and headers.get("content-type", "").startswith("text/html")
        and "frame-ancestors 'none'" in headers.get("content-security-policy", "")
        and b"<html" in body.lower()
    )
    report(page, f"后台的网页可以打开（/admin/，{status}）")

    status, _ = request("POST", "/_usir/client/v1/auth/dev/login", {"v": 1})
    report(status == 404, f"开发登录的路径不存在（{status}）")

    status, _ = request("GET", "/_synapse/admin/v1/server_version")
    report(status == 404, f"Synapse 的管理接口不对外（{status}）")

    status, _ = request("POST", "/_matrix/client/v3/register", {})
    report(status == 403, f"Synapse 自己的注册接口关闭（{status}）")

    status, answer = request("GET", "/_matrix/client/v3/login")
    flows = answer.get("flows", []) if isinstance(answer, dict) else []
    types = sorted({flow.get("type") for flow in flows if isinstance(flow, dict)})
    report(
        status == 200 and "m.login.password" not in types,
        f"没有密码登录（登录方式：{'、'.join(t for t in types if t) or '无'}）",
    )


def image_checks() -> None:
    absent = importlib.util.find_spec("usir_synapse_dev") is None
    report(absent, "镜像里没有开发登录的包 usir_synapse_dev")


# ---- STUN and TURN (RFC 8489, RFC 8656) -------------------------------------------

MAGIC = 0x2112A442
BINDING, ALLOCATE, REFRESH, CREATE_PERMISSION = 0x001, 0x003, 0x004, 0x008
REQUEST, SUCCESS, ERROR = 0x000, 0x100, 0x110
USERNAME, MESSAGE_INTEGRITY, ERROR_CODE, LIFETIME = 0x0006, 0x0008, 0x0009, 0x000D
XOR_PEER_ADDRESS, REALM, NONCE, XOR_RELAYED_ADDRESS = 0x0012, 0x0014, 0x0015, 0x0016
REQUESTED_TRANSPORT, XOR_MAPPED_ADDRESS = 0x0019, 0x0020
UDP_PROTOCOL = 17


@dataclass
class Message:
    kind: int
    attributes: dict[int, bytes] = field(default_factory=dict)

    @property
    def error(self) -> int | None:
        value = self.attributes.get(ERROR_CODE)
        if value is None or len(value) < 4:
            return None
        return value[2] * 100 + value[3]


def _attribute(kind: int, value: bytes) -> bytes:
    padding = b"\0" * (-len(value) % 4)
    return struct.pack("!HH", kind, len(value)) + value + padding


def encode(
    method: int,
    attributes: list[tuple[int, bytes]],
    key: bytes | None,
    txid: bytes | None = None,
) -> bytes:
    """A request; with ``key`` (long-term credentials) it ends with MESSAGE-INTEGRITY."""
    txid = txid or secrets.token_bytes(12)
    body = b"".join(_attribute(kind, value) for kind, value in attributes)
    if key is None:
        return struct.pack("!HHI", method | REQUEST, len(body), MAGIC) + txid + body
    # MESSAGE-INTEGRITY covers the header with the length that includes it.
    header = struct.pack("!HHI", method | REQUEST, len(body) + 24, MAGIC) + txid
    digest = hmac.new(key, header + body, hashlib.sha1).digest()
    return header + body + _attribute(MESSAGE_INTEGRITY, digest)


def decode(data: bytes) -> Message:
    kind, length, magic = struct.unpack("!HHI", data[:8])
    if magic != MAGIC or len(data) < 20 + length:
        raise ValueError("not a STUN message")
    attributes: dict[int, bytes] = {}
    offset = 20
    while offset + 4 <= 20 + length:
        attr, size = struct.unpack("!HH", data[offset : offset + 4])
        attributes.setdefault(attr, data[offset + 4 : offset + 4 + size])
        offset += 4 + size + (-size % 4)
    return Message(kind, attributes)


def xor_address(value: bytes) -> tuple[str, int]:
    family, port = value[1], struct.unpack("!H", value[2:4])[0] ^ (MAGIC >> 16)
    if family == 1:
        raw = struct.unpack("!I", value[4:8])[0] ^ MAGIC
        return str(ipaddress.IPv4Address(raw)), port
    raise ValueError("only IPv4 addresses are checked")


def peer(address: str) -> bytes:
    raw = int(ipaddress.IPv4Address(address)) ^ MAGIC
    return struct.pack("!BBHI", 0, 1, 0 ^ (MAGIC >> 16), raw)


class Udp:
    def __init__(self, address: tuple[str, int]) -> None:
        self.sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        self.sock.settimeout(2)
        self.address = address

    def exchange(self, data: bytes) -> Message:
        for _ in range(3):
            self.sock.sendto(data, self.address)
            try:
                return decode(self.sock.recv(65535))
            except TimeoutError:
                continue
        raise TimeoutError("no answer over UDP")

    def close(self) -> None:
        self.sock.close()


class Tcp:
    def __init__(self, address: tuple[str, int]) -> None:
        self.sock = socket.create_connection(address, timeout=5)

    def _read(self, size: int) -> bytes:
        data = b""
        while len(data) < size:
            chunk = self.sock.recv(size - len(data))
            if not chunk:
                raise ConnectionError("the relay closed the connection")
            data += chunk
        return data

    def exchange(self, data: bytes) -> Message:
        self.sock.sendall(data)
        header = self._read(20)
        length = struct.unpack("!H", header[2:4])[0]
        return decode(header + self._read(length))

    def close(self) -> None:
        self.sock.close()


def stun_check() -> None:
    udp = Udp((RELAY_IP, TURN_PORT))
    try:
        answer = udp.exchange(encode(BINDING, [], None))
        mapped = xor_address(answer.attributes[XOR_MAPPED_ADDRESS])
        report(answer.kind == BINDING | SUCCESS, f"地址探测（STUN）有应答，看到的是 {mapped[0]}")
    except (OSError, KeyError, ValueError) as e:
        report(False, f"地址探测（STUN）没有应答：{type(e).__name__}: {e}")
    finally:
        udp.close()


def turn_credentials() -> tuple[str, str]:
    from usir_synapse.relay.service import turn_password

    with open(TURN_SECRET_PATH, encoding="utf-8") as f:
        secret = f.read().strip().encode("utf-8")
    username = f"{int(time.time()) + 600}:selfcheck"
    return username, turn_password(secret, username)


def long_term_key(username: str, realm: str, password: str) -> bytes:
    """RFC 8489 section 9.2.2; the values here need no SASLprep."""
    return hashlib.md5(f"{username}:{realm}:{password}".encode()).digest()  # noqa: S324


def turn_check(name: str, connect: Callable[[], Udp | Tcp], check_peers: bool) -> None:
    try:
        username, password = turn_credentials()
    except OSError as e:
        report(False, f"读不到中继的共享密钥：{e.strerror}")
        return
    transport = struct.pack("!B3x", UDP_PROTOCOL)
    try:
        link = connect()
    except OSError as e:
        report(False, f"中继（{name}）连不上：{e}")
        return
    try:
        first = link.exchange(encode(ALLOCATE, [(REQUESTED_TRANSPORT, transport)], None))
        realm, nonce = first.attributes.get(REALM, b""), first.attributes.get(NONCE, b"")
        if first.error != 401 or not nonce:
            report(False, f"中继（{name}）没有要求凭据（{first.error}）")
            return
        report(realm.decode() == DOMAIN, f"中继（{name}）的 realm 是服务器名（{realm.decode()}）")
        key = long_term_key(username, realm.decode(), password)
        auth = [(USERNAME, username.encode()), (REALM, realm), (NONCE, nonce)]
        answer = link.exchange(encode(ALLOCATE, [(REQUESTED_TRANSPORT, transport), *auth], key))
        if answer.kind != ALLOCATE | SUCCESS:
            report(False, f"中继（{name}）不认模块签发的凭据（{answer.error}）")
            return
        relayed = xor_address(answer.attributes[XOR_RELAYED_ADDRESS])[0]
        report(
            relayed == PUBLIC_IP,
            f"中继（{name}）接受模块签发的凭据，转发地址是 {relayed}（应为 {PUBLIC_IP}）",
        )
        if check_peers:
            for address in ("10.1.2.3", "127.0.0.1", "192.168.1.1"):
                refused = link.exchange(
                    encode(CREATE_PERMISSION, [(XOR_PEER_ADDRESS, peer(address)), *auth], key)
                )
                report(refused.error == 403, f"中继拒绝转发到 {address}（{refused.error}）")
            if ipaddress.ip_address(PUBLIC_IP).is_global:
                allowed = link.exchange(
                    encode(CREATE_PERMISSION, [(XOR_PEER_ADDRESS, peer(PUBLIC_IP)), *auth], key)
                )
                report(
                    allowed.kind == CREATE_PERMISSION | SUCCESS,
                    f"中继可以转发到本服务器的公网地址（{allowed.error or '成功'}）",
                )
        link.exchange(encode(REFRESH, [(LIFETIME, struct.pack("!I", 0)), *auth], key))
    except (OSError, KeyError, ValueError) as e:
        report(False, f"中继（{name}）的应答不对：{type(e).__name__}: {e}")
    finally:
        link.close()


def main() -> int:
    missing = [
        name
        for name in ("USIR_CHECK_DOMAIN", "USIR_CHECK_RELAY_IP", "USIR_CHECK_PUBLIC_IP")
        if not os.environ.get(name)
    ]
    if missing:
        print(f"缺少环境变量 {'、'.join(missing)}：请用 selfcheck.sh 运行", file=sys.stderr)
        return 2
    print(f"自检 {DOMAIN}", flush=True)
    image_checks()
    if wait_for_certificate():
        try:
            http_checks()
        except (OSError, http.client.HTTPException) as e:
            report(False, f"经入口代理的请求出错：{type(e).__name__}: {e}")
    stun_check()
    turn_check("UDP", lambda: Udp((RELAY_IP, TURN_PORT)), check_peers=True)
    turn_check("TCP", lambda: Tcp((RELAY_IP, TURN_PORT)), check_peers=False)
    if failures:
        print(f"{len(failures)} 项没通过。", flush=True)
        return 1
    print("全部通过。", flush=True)
    return 0


if __name__ == "__main__":
    sys.exit(main())
