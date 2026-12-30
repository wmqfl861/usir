# SPDX-License-Identifier: AGPL-3.0-only
"""Web pushes through the push gateway of an installed server, for push_gateway.sh.

One process is both neighbours of the gateway (ADR 0012): a homeserver somewhere else,
which posts notifications to it over HTTPS, and the push service of a UnifiedPush
distributor, which the gateway sends them on to. It is also the phone at the end: it made
the keys of the subscription, so it can decrypt what arrives (RFC 8291), and it checks the
gateway's signature (RFC 8292). What must hold:

* what arrives are the IDs of the event and its room, encrypted for the phone, signed with
  the key whose public half install.sh printed, kept for three days, and nothing in the
  request around it names the room or the event;
* a notification without an event (Synapse sends them with the unread count alone) goes
  nowhere, and an app the gateway does not know is rejected;
* a subscription that has ended is rejected, so that the homeserver forgets it; a push
  service in trouble is not taken for that, and the homeserver hears that it has to try again;
* a push service that is not on the gateway's list gets nothing, nor does anything else a
  request names: this container, the gateway's own port, addresses in private networks;
* a subscription that no phone could have made does not stop the gateway;
* under the gateway's name there is nothing but the one path, and no large request.

The names, keys and IDs in it are made up. They are printed at the end, one per line, on
standard output: none of them may be in the logs of the gateway or the ingress proxy, which
push_gateway.sh looks through. What passed goes to standard error.

Environment: PUSH_DOMAIN, PUSH_CA (the test CA's certificate), PUSH_VAPID_KEY (as printed by
install.sh), PUSH_SERVICE (this container's name on the gateway's network), PUSH_APP_ID (the app
ID of a phone with a UnifiedPush distributor, one that the gateway knows).
"""

from __future__ import annotations

import base64
import hashlib
import hmac
import http.client
import json
import os
import secrets
import ssl
import sys
import threading
import time
from collections.abc import Callable
from dataclasses import dataclass, field
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from typing import Any

from cryptography.exceptions import InvalidSignature
from cryptography.hazmat.primitives import hashes
from cryptography.hazmat.primitives.asymmetric import ec
from cryptography.hazmat.primitives.asymmetric.utils import encode_dss_signature
from cryptography.hazmat.primitives.ciphers.aead import AESGCM
from cryptography.hazmat.primitives.serialization import Encoding, PublicFormat

DOMAIN = os.environ["PUSH_DOMAIN"]
SERVICE = os.environ["PUSH_SERVICE"]
#: The push service listens on both; install.sh was given the first one only.
PORT, OTHER_PORT = 8080, 8081
NOTIFY = "/_matrix/push/v1/notify"
APP_ID = os.environ["PUSH_APP_ID"]
TTL_S = 3 * 24 * 3600
#: How long a push may take, and how long to wait for one that must not come.
ARRIVES_S, STAYS_AWAY_S = 15, 3
#: The longest body a push service has to take (RFC 8030, UnifiedPush).
MAX_BODY = 4096


def b64(raw: bytes) -> str:
    return base64.urlsafe_b64encode(raw).rstrip(b"=").decode()


def unb64(text: str) -> bytes:
    return base64.urlsafe_b64decode(text + "=" * (-len(text) % 4))


def check(condition: bool, message: str) -> None:
    if not condition:
        sys.exit(f"没通过 {message}")


def passed(message: str) -> None:
    print(f"通过  {message}", file=sys.stderr, flush=True)


# ---- the phone ------------------------------------------------------------------------


def _hmac(key: bytes, data: bytes) -> bytes:
    return hmac.new(key, data, hashlib.sha256).digest()


@dataclass
class Subscription:
    """What a UnifiedPush distributor and the app agree on, and the keys of the app."""

    port: int = PORT
    #: The path of the endpoint: whoever knows it can send to this phone.
    token: str = field(default_factory=lambda: "up" + secrets.token_urlsafe(24))
    #: What the push service answers for it.
    status: int = 201
    key: ec.EllipticCurvePrivateKey = field(
        default_factory=lambda: ec.generate_private_key(ec.SECP256R1())
    )
    auth: bytes = field(default_factory=lambda: secrets.token_bytes(16))

    @property
    def endpoint(self) -> str:
        return f"http://{SERVICE}:{self.port}/{self.token}"

    @property
    def p256dh(self) -> bytes:
        return self.key.public_key().public_bytes(Encoding.X962, PublicFormat.UncompressedPoint)

    def device(self, **changes: Any) -> dict[str, Any]:
        """The device of a notification, as Synapse sends the pusher the app set up."""
        data = {
            "format": "event_id_only",
            "org.matrix.msc4076.disable_badge_count": True,
            "events_only": True,
            "endpoint": self.endpoint,
            "auth": b64(self.auth),
        }
        data.update(changes)
        return {
            "app_id": APP_ID,
            "pushkey": b64(self.p256dh),
            "pushkey_ts": int(time.time()),
            "data": data,
        }

    def decrypt(self, body: bytes) -> bytes:
        """RFC 8291 over RFC 8188: one record, encrypted for this subscription."""
        salt, size, id_length = body[:16], int.from_bytes(body[16:20], "big"), body[20]
        sender = body[21 : 21 + id_length]
        record = body[21 + id_length :]
        check(id_length == 65 and len(record) <= size, "加密的消息头是 RFC 8291 的格式")
        shared = self.key.exchange(
            ec.ECDH(), ec.EllipticCurvePublicKey.from_encoded_point(ec.SECP256R1(), sender)
        )
        ikm = _hmac(_hmac(self.auth, shared), b"WebPush: info\0" + self.p256dh + sender + b"\1")
        prk = _hmac(salt, ikm)
        key = _hmac(prk, b"Content-Encoding: aes128gcm\0\1")[:16]
        nonce = _hmac(prk, b"Content-Encoding: nonce\0\1")[:12]
        padded = AESGCM(key).decrypt(nonce, record, None).rstrip(b"\0")
        check(padded.endswith(b"\2"), "加密的消息只有一条记录")
        return padded[:-1]


# ---- the push service -----------------------------------------------------------------


@dataclass
class Request:
    port: int
    path: str
    headers: dict[str, str]
    body: bytes


class PushService:
    """Takes every request on both ports and answers what the subscription says."""

    def __init__(self) -> None:
        self.requests: list[Request] = []
        self.status: dict[str, int] = {}
        self._news = threading.Condition()
        for port in (PORT, OTHER_PORT):
            server = ThreadingHTTPServer(("0.0.0.0", port), self._handler(port))  # noqa: S104
            threading.Thread(target=server.serve_forever, daemon=True).start()

    def _handler(self, port: int) -> type[BaseHTTPRequestHandler]:
        service = self

        class Handler(BaseHTTPRequestHandler):
            # Keeps the connection open, as real push services do: closed right after
            # the answer, it can end before the gateway has seen its request through.
            protocol_version = "HTTP/1.1"

            def answer(self) -> None:
                body = self.rfile.read(int(self.headers.get("Content-Length") or 0))
                headers = {name.lower(): value for name, value in self.headers.items()}
                self.send_response(service.status.get(self.path, 404))
                self.send_header("Content-Length", "0")
                self.end_headers()
                with service._news:
                    service.requests.append(Request(port, self.path, headers, body))
                    service._news.notify_all()

            do_GET = do_POST = do_PUT = answer

            def log_message(self, *args: Any) -> None:
                pass

        return Handler

    def expect(self, subscription: Subscription) -> None:
        self.status["/" + subscription.token] = subscription.status

    def take(self, seconds: float) -> list[Request]:
        """The requests since the last call: waits until there is one, or ``seconds``."""
        with self._news:
            self._news.wait_for(lambda: bool(self.requests), timeout=seconds)
            taken, self.requests = self.requests, []
        return taken


# ---- the homeserver ------------------------------------------------------------------


def request(
    method: str, path: str, body: bytes | None = None, timeout: float = 60
) -> tuple[int, bytes]:
    context = ssl.create_default_context(cadata=os.environ["PUSH_CA"])
    connection = http.client.HTTPSConnection(DOMAIN, 443, timeout=timeout, context=context)
    try:
        connection.request(method, path, body=body, headers={"Content-Type": "application/json"})
        response = connection.getresponse()
        return response.status, response.read()
    finally:
        connection.close()


def event(room_id: str | None = None) -> dict[str, Any]:
    """A notification as Synapse writes it for a pusher with event_id_only and no counts."""
    return {
        "event_id": "$" + secrets.token_urlsafe(32),
        "room_id": room_id or "!" + secrets.token_urlsafe(32),
        "prio": "high",
    }


def post(notification: dict[str, Any], *devices: dict[str, Any]) -> tuple[int, bytes]:
    body = json.dumps({"notification": {**notification, "devices": list(devices)}}).encode()
    return request("POST", NOTIFY, body)


def notify(notification: dict[str, Any], *devices: dict[str, Any]) -> list[str]:
    status, answer = post(notification, *devices)
    check(status == 200, f"推送网关收下通知（{status}）")
    rejected: list[str] = json.loads(answer)["rejected"]
    return rejected


# ---- what must hold ------------------------------------------------------------------


def verify_vapid(header: str) -> dict[str, Any]:
    """The claims of an ``Authorization: vapid t=…, k=…`` header (RFC 8292)."""
    scheme, _, rest = header.partition(" ")
    parts = dict(part.strip().split("=", 1) for part in rest.split(","))
    check(scheme == "vapid" and set(parts) == {"t", "k"}, "推送带着 VAPID 签名")
    check(parts["k"] == os.environ["PUSH_VAPID_KEY"], "签名的公钥是安装脚本打印的那个")
    signed, _, signature = parts["t"].rpartition(".")
    raw = unb64(signature)
    der = encode_dss_signature(int.from_bytes(raw[:32], "big"), int.from_bytes(raw[32:], "big"))
    public = ec.EllipticCurvePublicKey.from_encoded_point(ec.SECP256R1(), unb64(parts["k"]))
    try:
        public.verify(der, signed.encode(), ec.ECDSA(hashes.SHA256()))
    except InvalidSignature:
        sys.exit("没通过 VAPID 的签名是对的")
    claims: dict[str, Any] = json.loads(unb64(signed.split(".")[1]))
    return claims


def main() -> None:
    service = PushService()
    used: list[Subscription] = []
    names: list[str] = []

    def subscription(**options: Any) -> Subscription:
        made = Subscription(**options)
        service.expect(made)
        used.append(made)
        return made

    def sent(room_id: str | None = None) -> dict[str, Any]:
        made = event(room_id)
        names.extend((made["event_id"], made["room_id"]))
        return made

    # 1. An event arrives as its IDs, encrypted and signed.
    phone = subscription()
    note = sent()
    check(notify(note, phone.device()) == [], "推送网关没有退回这台手机的推送标识")
    arrived = service.take(ARRIVES_S)
    check(len(arrived) == 1, f"推送服务收到一次请求（{len(arrived)} 次）")
    push = arrived[0]
    check(push.port == PORT and push.path == "/" + phone.token, "请求发到了这台手机的地址")
    check(push.headers.get("content-encoding") == "aes128gcm", "内容按 RFC 8291 加密")
    check(len(push.body) <= MAX_BODY, f"加密后不超过 {MAX_BODY} 字节（{len(push.body)}）")
    payload = json.loads(phone.decrypt(push.body))
    check(
        payload == {"event_id": note["event_id"], "room_id": note["room_id"]},
        f"手机解开的只有消息编号和房间编号（{sorted(payload)}）",
    )
    visible = json.dumps([push.path, push.headers]) + push.body.decode("latin-1")
    check(
        not any(note[name] in visible for name in ("event_id", "room_id")),
        "推送服务看得到的部分里没有这两个编号",
    )
    check("topic" not in push.headers, "请求里没有能对出同一个房间的 Topic")
    check(push.headers.get("ttl") == str(TTL_S), f"推送服务留 3 天（{push.headers.get('ttl')} 秒）")
    check(push.headers.get("urgency") == "high", f"标成紧急，手机睡着也马上送（{push.headers.get('urgency')}）")
    passed("消息的两个编号加密送到手机，推送服务看不到，手机不在线时留 3 天，推送标成紧急")

    # Each push carries its own salt and ephemeral key (RFC 8291 §2); the receiver cannot
    # enforce it, so the gateway must. A second push to the same phone must not repeat them.
    check(notify(sent(), phone.device()) == [], "第二条推送也没有退回")
    again = service.take(ARRIVES_S)
    check(len(again) == 1, f"第二条推送收到一次（{len(again)} 次）")
    second = again[0]
    phone.decrypt(second.body)  # well-formed: one record, 65-byte ephemeral key
    check(
        second.body[:16] != push.body[:16] and second.body[21:86] != push.body[21:86],
        "每条推送换新的盐和临时公钥",
    )
    passed("每条推送都换新的盐和临时公钥（RFC 8291），以后换网关镜像这一句替我们盯着")

    claims = verify_vapid(push.headers.get("authorization", ""))
    check(claims["aud"] == f"http://{SERVICE}:{PORT}", "签名只对这家推送服务有效")
    check(0 < claims["exp"] - time.time() <= 24 * 3600 + 60, "签名一天之内过期")
    check(claims["sub"].startswith("mailto:"), "签名里有运营者的联系邮箱")
    passed("推送带着安装脚本打印的那个公钥的签名（VAPID），别家推送服务用不了")

    # 2. What goes nowhere.
    counts = {"id": "", "type": None, "sender": "", "counts": {"unread": 7}}
    check(notify(counts, phone.device()) == [], "只带未读数的通知没有被退回")
    stranger = subscription()
    device = {**stranger.device(), "app_id": "org.example.other"}
    check(notify(sent(), device) == [device["pushkey"]], "不认识的 App 被退回")
    check(service.take(STAYS_AWAY_S) == [], "只带未读数的、不认识的 App 的，都没有发出去")
    passed("只带未读数的通知不往下发，不认识的 App 被退回")

    # 3. A subscription that has ended, and a push service in trouble.
    for status in (410, 404):
        ended = subscription(status=status)
        rejected = notify(sent(), ended.device())
        check(len(service.take(ARRIVES_S)) == 1, f"发到了答 {status} 的推送服务")
        check(rejected == [b64(ended.p256dh)], f"推送服务答 {status} 时退回推送标识")
    for status in (429, 503, 403):
        answer, _ = post(sent(), subscription(status=status).device())
        check(len(service.take(ARRIVES_S)) == 1, f"发到了答 {status} 的推送服务")
        check(answer == 502, f"推送服务答 {status} 时推送网关答 502（{answer}）")
    passed(
        "推送服务说手机退订了（404、410）就退回推送标识，"
        "忙、出错或者不认密钥（429、503、403）就答 502，服务器过一会儿再送"
    )

    # 4. Hosts that are not on the list. The gateway answers as if it had sent them.
    refused: dict[str, Callable[[Subscription], str]] = {
        "同一台机器的另一个端口": lambda s: s.endpoint,
        "推送网关自己": lambda s: f"http://127.0.0.1:5000/{s.token}",
        "云主机的元数据地址": lambda s: f"http://169.254.169.254/{s.token}",
        "冒充名单里的主机": lambda s: f"http://{SERVICE}:{PORT}@{SERVICE}:{OTHER_PORT}/{s.token}",
        "以名单里的主机开头": lambda s: f"http://{SERVICE}:{PORT}.example.org/{s.token}",
    }
    for what, endpoint in refused.items():
        blocked = subscription(port=OTHER_PORT)
        device = blocked.device(endpoint=endpoint(blocked))
        started = time.monotonic()
        check(notify(sent(), device) == [], f"名单外的地址（{what}）没有被退回")
        check(time.monotonic() - started < STAYS_AWAY_S, f"名单外的地址（{what}）没有去连")
    check(service.take(STAYS_AWAY_S) == [], "名单外的地址什么也没有收到")
    passed(f"名单外的地址一个也不去连（{'、'.join(refused)}）")

    # 5. Many phones in one request, and the gateway still answers afterwards.
    phones = [subscription() for _ in range(10)]
    note = sent()
    check(notify(note, *(p.device() for p in phones)) == [], "一次 10 台手机，一台也没有退回")
    seen = {r.path for r in service.take(0)}
    check(seen == {"/" + p.token for p in phones}, f"10 台手机都收到了（{len(seen)} 台）")
    passed("一个请求里的 10 台手机都收到了")

    # 6. Broken subscriptions, and the next phone still gets its push.
    broken: dict[str, dict[str, Any]] = {
        "公钥不是 base64": {"pushkey": "!!" + secrets.token_urlsafe(24)},
        "公钥不在曲线上": {"pushkey": b64(b"\4" + secrets.token_bytes(64))},
        "没有 auth": {"data": {"auth": None}},
        "地址里有空格": {"data": {"endpoint": f"http://{SERVICE}:{PORT}/ {secrets.token_hex(16)}"}},
        "地址不是网址": {
            "data": {"endpoint": f"mailto://{SERVICE}:{PORT}/{secrets.token_hex(16)}"}
        },
        "地址是数字": {"data": {"endpoint": 5}},
    }
    for what, change in broken.items():
        device = subscription().device(**change.get("data", {}))
        device["pushkey"] = change.get("pushkey", device["pushkey"])
        names += [device["pushkey"], str(device["data"]["endpoint"])]
        status, _ = post(sent(), device)
        check(status in (200, 500), f"登记坏了（{what}）时推送网关有应答（{status}）")
    check(service.take(STAYS_AWAY_S) == [], "登记坏了的什么也没有发出去")
    phone = subscription()
    check(notify(sent(), phone.device()) == [], "登记坏了的之后，下一台手机没有被退回")
    check(len(service.take(ARRIVES_S)) == 1, "登记坏了的之后，下一台手机照常收到")
    passed(f"登记坏了的（{'、'.join(broken)}）不影响别的手机")

    # 7. Nothing but the one path under the gateway's name, and no large request.
    for method, path in (
        ("GET", "/"),
        ("GET", "/health"),
        ("GET", NOTIFY),
        ("POST", NOTIFY + "/"),
        ("GET", "/_matrix/client/versions"),
        ("GET", "/_synapse/admin/v1/server_version"),
        ("GET", "/_usir/client/v1/server_info"),
        ("GET", "/admin/"),
    ):
        status, _ = request(method, path, b"{}" if method == "POST" else None)
        check(status == 404, f"推送网关的域名上没有 {method} {path}（{status}）")
    large = json.dumps({"notification": {"devices": [], "room_name": "x" * 9000}}).encode()
    status, _ = request("POST", NOTIFY, large)
    check(status == 413, f"9 KB 的请求被拒绝（{status}）")
    status, _ = request("POST", NOTIFY, b"not json")
    check(status == 400, f"不是 JSON 的请求被拒绝（{status}）")
    passed("推送网关的域名上只有收通知的一个路径，超过 8 KB 的请求不收")

    for one in used:
        names += [one.token, b64(one.p256dh), b64(one.auth)]
    print("\n".join(name for name in names if len(name) > 5))


if __name__ == "__main__":
    main()
