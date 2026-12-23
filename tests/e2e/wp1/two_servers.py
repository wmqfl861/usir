# SPDX-License-Identifier: AGPL-3.0-only
"""What phones and other computers do with two freshly installed servers, for two_servers.sh.

It runs in a container of its own on the network of the two machines, and knows of the
servers what their operators and users do: their names, and the invite codes and login
links that install.sh printed at the end (``/out/<machine>.txt``). Its steps:

``first``  the login links open each server's backend, once, and it lists the printed
    invite codes; a code registers one account, and without one there is none. Alice on
    the first server and Bob on the second then write to each other in a direct chat,
    device to device and in a community of the first server, which Bob looks at and
    joins from his; he gets a file of hers, and what one sends through the relay of her
    server reaches the other through the relay of his, by each of the addresses that a
    relay has: UDP, TCP, and TCP on the port of the web server. Neither relay forwards
    to addresses inside. From outside there is nothing but the web server and the relay:
    no other TCP port is open, and no way of writing the path gets to Synapse's admin
    API or to what the module answers the ingress proxy only. At the end it asks each
    server for more than one address may, and claims to be another one;
``other``  a phone on another address, right after that, is not held up;
``away``   the second server is gone, and Alice writes to Bob;
``moved``  the second server is back on another machine and address, from its backup:
    Bob's device is still logged in, he gets what Alice wrote meanwhile, and they go on
    writing in both rooms.

Usage: ``two_servers.py STEP --ca ROOT_CERTIFICATE HS1 HS2 <state >next-state``; the
state holds access tokens. What passed goes to standard error, without tokens, codes
or addresses.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import secrets
import socket
import struct
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from collections.abc import Callable
from concurrent.futures import ThreadPoolExecutor
from dataclasses import asdict, dataclass
from pathlib import Path
from typing import TYPE_CHECKING, Any, TypeVar

# The directory of this script is on Python's path when it runs.
from mainland_probe import (
    ALLOCATE,
    MAGIC,
    NONCE,
    REALM,
    REQUESTED_TRANSPORT,
    UDP_PROTOCOL,
    USERNAME,
    XOR_RELAYED_ADDRESS,
    HttpError,
    StunLink,
    Target,
    connection,
    encode,
    parse_turn_uri,
    register,
    tls_context,
)

if TYPE_CHECKING:
    import ssl

T = TypeVar("T")
MEGOLM = "m.megolm.v1.aes-sha2"
WAIT_S = 60.0
#: For a message sent while its server was away: the sender's Synapse is still trying to
#: deliver it, with up to 84 seconds between two tries (60 times a random 0.8 to 1.4).
AWAY_WAIT_S = 150.0
#: The web server and the relay (README.md of server/deploy, "需要准备的").
OPEN_TCP_PORTS = {80, 443, 3478}
#: Ways of writing a path that some servers take for the same one.
SPELLINGS = (
    "/{0}/{1}",
    "//{0}/{1}",
    "/{0}//{1}",
    "/{0}/./{1}",
    "/x/../{0}/{1}",
    "/{0}/x/../{1}",
    "/{0}/%2e/{1}",
    "/x/%2e%2e/{0}/{1}",
    "/{0}%2F{1}",
    "/%5F{2}/{1}",
    "/{0};x/{1}",
    "/{0}/{1}?x=/_matrix/client/versions",
    "/{0}/{1}/..%2f..%2f..%2f..%2fx",
)
#: Addresses behind the relay: this machine, Docker's network, private and cloud ones.
INSIDE = ("127.0.0.1", "172.17.0.1", "10.0.0.1", "192.168.0.1", "169.254.169.254")
# TURN (RFC 8656): what two allocations need to exchange something.
CREATE_PERMISSION, SEND, DATA_INDICATION = 0x0008, 0x0016, 0x0017
XOR_PEER_ADDRESS, DATA = 0x0012, 0x0013
#: The addresses of a relay, in the order that a phone tries them.
WAYS = ("turn:{}:3478?transport=udp", "turn:{}:3478?transport=tcp", "turn:{}:443?transport=tcp")
#: What anyone may ask for, as often as the limit for one address allows: 20 times at
#: once, then every two seconds.
CHALLENGE = ("POST", "/_usir/client/v1/auth/challenge", {"v": 1, "method": "key"})


def check(condition: bool, message: str) -> None:
    if not condition:
        sys.exit(f"没通过 {message}")


def passed(message: str) -> None:
    print(f"        通过  {message}", file=sys.stderr, flush=True)


def q(value: str) -> str:
    return urllib.parse.quote(value, safe="")


@dataclass
class Answer:
    status: int
    headers: dict[str, str]
    body: bytes

    @property
    def json(self) -> Any:
        return json.loads(self.body or b"{}")


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *_: Any) -> None:
        return None


class Server:
    def __init__(self, name: str, ca: Path) -> None:
        self.name = name
        self.context: ssl.SSLContext = tls_context(ca)
        self._opener = urllib.request.build_opener(
            urllib.request.HTTPSHandler(context=self.context),
            urllib.request.ProxyHandler({}),
            NoRedirect,
        )

    def ask(
        self, method: str, path: str, body: Any = None, *, patient: bool = True, **headers: str
    ) -> Answer:
        """The answer, whatever its status; if ``patient``, waits when the server says so."""
        data = body if isinstance(body, bytes | None) else json.dumps(body).encode()
        url = path if "://" in path else f"https://{self.name}{path}"
        while True:
            request = urllib.request.Request(url, data=data, method=method)  # noqa: S310
            if data is not None:
                request.add_header("Content-Type", "application/json")
            for name, value in headers.items():
                request.add_header(name.replace("_", "-"), value)
            try:
                with self._opener.open(request, timeout=90) as response:
                    return Answer(response.status, dict(response.headers), response.read())
            except urllib.error.HTTPError as e:
                answer = Answer(e.code, dict(e.headers), e.read())
            if answer.status != 429 or not patient:
                return answer
            time.sleep(max(int(answer.json.get("retry_after_ms", 1000)), 50) / 1000)

    def register(self, code: str | None) -> str:
        conn = connection(Target(self.name, 443, None, self.context))
        try:
            return register(conn, self.name, code)[0]
        finally:
            conn.close()


@dataclass
class Phone:
    """One device of an account; it talks to the account's own server only."""

    server: str
    user_id: str
    device_id: str
    token: str
    since: str | None = None

    def ok(self, method: str, path: str, body: Any = None) -> Any:
        return self.raw(method, path, body).json

    def raw(self, method: str, path: str, body: Any = None) -> Answer:
        answer = SERVERS[self.server].ask(method, path, body, Authorization=f"Bearer {self.token}")
        check(
            answer.status == 200,
            f"{method} {path.split('?')[0].split('/!')[0]}：{answer.status}"
            f" {answer.body[:200].decode(errors='replace')}",
        )
        return answer

    def until(self, what: str, find: Callable[[Any], T | None], wait_s: float = WAIT_S) -> T:
        """Syncs until ``find`` makes something of an answer."""
        deadline = time.monotonic() + wait_s
        while time.monotonic() < deadline:
            path = "/_matrix/client/v3/sync?timeout=5000"
            if self.since:
                path += f"&since={q(self.since)}"
            answer = self.ok("GET", path)
            self.since = answer["next_batch"]
            found = find(answer)
            if found is not None:
                return found
        sys.exit(f"没通过 {what}：等了 {wait_s:.0f} 秒没有等到")

    def join(self, room: str, via: str) -> None:
        self.ok("POST", f"/_matrix/client/v3/join/{q(room)}?via={q(via)}", {})

    def write(self, room: str, kind: str, content: dict[str, Any]) -> None:
        path = f"/_matrix/client/v3/rooms/{q(room)}/send/{kind}/{secrets.token_hex(8)}"
        self.ok("PUT", path, content)

    def reads(self, room: str, text: str, what: str, wait_s: float = WAIT_S) -> None:
        """Waits for the event with this text in the room."""

        def find(answer: Any) -> bool | None:
            joined = answer.get("rooms", {}).get("join", {}).get(room, {})
            events = joined.get("timeline", {}).get("events", [])
            contents = [event.get("content", {}) for event in events]
            return any(text in (c.get("ciphertext"), c.get("body")) for c in contents) or None

        self.until(what, find, wait_s)


SERVERS: dict[str, Server] = {}


def secret_text(text: str) -> dict[str, Any]:
    """An event as end-to-end encryption makes them; the servers do not look into it."""
    return {"algorithm": MEGOLM, "ciphertext": text}


def exchange(one: Phone, other: Phone, room: str, where: str, stamp: str) -> None:
    """Each writes in the room and reads what the other wrote."""
    encrypted = where == "私聊"
    for sender, reader in ((one, other), (other, one)):
        text = f"{stamp} {sender.user_id}"
        content = secret_text(text) if encrypted else {"msgtype": "m.text", "body": text}
        sender.write(room, "m.room.encrypted" if encrypted else "m.room.message", content)
        reader.reads(room, text, f"{sender.server} 的人在{where}里发的消息")


# -- the backend -----------------------------------------------------------------------


def printed(machine: str) -> tuple[list[str], str]:
    """The invite codes and the login link that install.sh printed."""
    text = Path(f"/out/{machine}.txt").read_text(encoding="utf-8")
    codes = re.findall(r"^  ([0-9A-Z]{4}(?:-[0-9A-Z]{4})+)$", text, re.MULTILINE)
    links = re.findall(r"^  (https://\S+/admin/#link=\S+)$", text, re.MULTILINE)
    check(len(codes) == 5, f"{machine} 应该打印 5 个邀请码，打印了 {len(codes)} 个")
    check(len(links) == 1, f"{machine} 应该打印 1 个后台的登录链接，打印了 {len(links)} 个")
    return codes, links[0]


def backend(server: Server, codes: list[str], link: str) -> str:
    """Opens the login link as the page in the browser does; the session's cookie."""
    page, _, fragment = link.partition("#link=")
    check(page == f"https://{server.name}/admin/", "登录链接不是这台服务器的后台")
    shown = server.ask("GET", page)
    check(
        shown.status == 200 and shown.headers.get("Content-Type", "").startswith("text/html"),
        f"后台的网页打不开：{shown.status}",
    )
    body = {"v": 1, "link_token": fragment}
    session = server.ask("POST", "/_usir/admin/v1/session", body)
    check(session.status == 200, f"登录链接打不开后台：{session.status}")
    cookie = session.headers["Set-Cookie"].split(";")[0]
    again = server.ask("POST", "/_usir/admin/v1/session", body)
    check(again.status == 401, f"用过的登录链接又能用：{again.status}")
    check(set(uses(server, cookie)) == set(codes), "后台列出的邀请码不是打印的那些")
    return cookie


def uses(server: Server, cookie: str) -> dict[str, int]:
    """How often each invite code was used, from the backend."""
    listing = server.ask("GET", "/_usir/admin/v1/invite_codes", Cookie=cookie)
    check(listing.status == 200, f"后台看不了邀请码：{listing.status}")
    return {item["code"]: item["uses"] for item in listing.json["items"]}


def newcomer(server: Server, code: str) -> Phone:
    token = server.register(code)
    me = server.ask(
        "GET", "/_matrix/client/v3/account/whoami", Authorization=f"Bearer {token}"
    ).json
    return Phone(server.name, me["user_id"], me["device_id"], token)


def refused_registration(server: Server, code: str | None) -> bool:
    try:
        server.register(code)
    except HttpError as e:
        return e.status == 403
    return False


# -- the relay ---------------------------------------------------------------------------


def xor_peer(host: str, port: int) -> bytes:
    address = int.from_bytes(socket.inet_aton(host), "big") ^ MAGIC
    return struct.pack("!BBHI", 0, 1, port ^ (MAGIC >> 16), address)


def xor_address(value: bytes) -> tuple[str, int]:
    _, family, port, address = struct.unpack("!BBHI", value[:8])
    check(family == 1, "中继给的不是 IPv4 地址")
    return socket.inet_ntoa((address ^ MAGIC).to_bytes(4, "big")), port ^ (MAGIC >> 16)


class Relayed:
    """An allocation on the relay of a phone's own server, by the address ``way``."""

    def __init__(self, phone: Phone, way: int) -> None:
        answer = phone.ok("GET", "/_usir/client/v1/relay/credentials")
        ways = [uri.format(phone.server) for uri in WAYS]
        check(answer["uris"] == ways, f"中继的地址不是 {ways}：{answer['uris']}")
        _, host, port, transport = parse_turn_uri(answer["uris"][way])
        self.link = StunLink(transport, (host, port), None)
        want = [(REQUESTED_TRANSPORT, struct.pack("!B3x", UDP_PROTOCOL))]
        first = self.link.exchange(encode(ALLOCATE, want, None))
        realm, nonce = first.attributes.get(REALM, b""), first.attributes.get(NONCE, b"")
        login = f"{answer['username']}:{realm.decode()}:{answer['password']}"
        self._key = hashlib.md5(login.encode()).digest()  # noqa: S324 # TURN's own
        self._auth = [(USERNAME, answer["username"].encode()), (REALM, realm), (NONCE, nonce)]
        made = self.link.exchange(encode(ALLOCATE, [*want, *self._auth], self._key))
        check(XOR_RELAYED_ADDRESS in made.attributes, f"中继没有给地址：{made.error}")
        self.address = xor_address(made.attributes[XOR_RELAYED_ADDRESS])

    def permit(self, host: str) -> int | None:
        """Lets the other end send to this allocation; the error, if it is refused."""
        body = [(XOR_PEER_ADDRESS, xor_peer(host, 0)), *self._auth]
        return self.link.exchange(encode(CREATE_PERMISSION, body, self._key)).error

    def send(self, to: tuple[str, int], data: bytes) -> None:
        body = [(XOR_PEER_ADDRESS, xor_peer(*to)), (DATA, data)]
        self.link.sock.sendall(encode(SEND, body, None))

    def receive(self) -> tuple[tuple[str, int], bytes]:
        message = self.link.receive()
        check(message.kind == DATA_INDICATION, "中继送来的不是数据")
        return xor_address(message.attributes[XOR_PEER_ADDRESS]), message.attributes[DATA]


def relays(alice: Phone, bob: Phone, ways: tuple[int, int]) -> None:
    ends = Relayed(alice, ways[0]), Relayed(bob, ways[1])
    for end in ends:
        for host in INSIDE:
            check(end.permit(host) == 403, "中继肯转发到内网或者本机的地址")
    for end, other in (ends, ends[::-1]):
        check(end.permit(other.address[0]) is None, "中继不肯转发到另一台服务器的中继")
    for end, other in (ends, ends[::-1]):
        data = secrets.token_bytes(900)
        for attempt in range(3):  # UDP may lose one, between the relays at the latest
            end.send(other.address, data)
            try:
                sender, received = other.receive()
                break
            except TimeoutError:
                check(attempt < 2, "经两台服务器的中继，一头发的另一头收不到")
        check((sender, received) == (end.address, data), "经两台服务器的中继，收到的不是发的")
    for end in ends:
        end.link.close()


# -- from outside -----------------------------------------------------------------------


def used_up(server: Server) -> None:
    """Asks for more than one address may, and claims to be another one: in the headers,
    and in front of the connection, as the program on port 443 tells the ingress proxy."""
    method, path, body = CHALLENGE
    statuses = {200}
    for _ in range(60):
        if 429 in statuses:
            break
        statuses.add(server.ask(method, path, body, patient=False).status)
    check(statuses == {200, 429}, f"{server.name} 不限制一个地址问多少次：{statuses}")
    claimed = "44.128.7.99"
    for name in ("X_Usir_Client_Address", "X_Forwarded_For", "X_Real_IP"):
        status = server.ask(method, path, body, patient=False, **{name: claimed}).status
        check(status == 429, f"{server.name} 相信客户端在 {name} 里自称的地址")
    addresses = socket.inet_aton(claimed) + socket.inet_aton(socket.gethostbyname(server.name))
    for claim in (
        f"PROXY TCP4 {claimed} {claimed} 50000 443\r\n".encode(),
        b"\r\n\r\n\x00\r\nQUIT\n\x21\x11\x00\x0c" + addresses + struct.pack("!HH", 50000, 443),
    ):
        with socket.create_connection((server.name, 443), timeout=10) as sock:
            sock.sendall(claim)
            try:
                server.context.wrap_socket(sock, server_hostname=server.name)
            except OSError:  # no TLS: taken for data
                continue
            check(False, f"{server.name} 的 443 端口收下了客户端自己写的 PROXY 头")


def open_ports(host: str) -> set[int]:
    address = socket.gethostbyname(host)

    def is_open(port: int) -> bool:
        with socket.socket() as sock:
            sock.settimeout(3)
            return sock.connect_ex((address, port)) == 0

    ports = range(1, 65536)
    with ThreadPoolExecutor(16) as pool:
        return {port for port, yes in zip(ports, pool.map(is_open, ports), strict=True) if yes}


def closed(server: Server) -> None:
    # Synapse itself answers both with 200, without a login; the second also with "//"
    # and "%5F" in front, and with anything behind it.
    for prefix, rest in (
        ("_synapse", "admin/v1/server_version"),
        ("_usir", "internal/v1/federation_check"),
    ):
        for spelling in SPELLINGS:
            path = spelling.format(prefix, rest, prefix.removeprefix("_"))
            status = server.ask("GET", path).status
            check(status == 404, f"{server.name} 从外面访问得到 {path}：{status}")
    # Synapse takes the dots for a name: 401. The proxy would take them for a way out of
    # what it does not pass on, or asks the module about first.
    for path in ("/_synapse/admin/v1/rooms/", "/_matrix/federation/v1/event/"):
        status = server.ask("GET", path + "..%2f..%2f..%2f..%2fx").status
        check(status == 404, f"{server.name} 的 {path} 用 .. 绕得过入口代理的规则：{status}")
    plain = server.ask("GET", f"http://{server.name}/_synapse/admin/v1/server_version")
    check(
        plain.status == 308 and plain.headers["Location"].startswith(f"https://{server.name}/"),
        f"{server.name} 的 80 端口答的不是转到 HTTPS：{plain.status}",
    )
    found = open_ports(server.name)
    check(found == OPEN_TCP_PORTS, f"{server.name} 从外面连得到的 TCP 端口是 {sorted(found)}")


# -- the steps -------------------------------------------------------------------------


def step_first(state: dict[str, Any]) -> None:
    hs1, hs2 = SERVERS.values()
    phones = []
    for server, machine in ((hs1, "m1"), (hs2, "m2")):
        codes, link = printed(machine)
        cookie = backend(server, codes, link)
        check(refused_registration(server, None), f"{server.name} 没有邀请码也能注册")
        phones.append(newcomer(server, codes[0]))
        check(refused_registration(server, codes[0]), f"{server.name} 用过的邀请码又能注册")
        check(
            uses(server, cookie) == {code: int(code == codes[0]) for code in codes},
            f"{server.name} 的后台记的邀请码用了几次不对",
        )
    alice, bob = phones
    passed("打印的登录链接打得开后台，只能用一次；打印的邀请码每个注册一个账号，没有就注册不了")

    initial = [
        {"type": "m.room.encryption", "state_key": "", "content": {"algorithm": MEGOLM}},
        {"type": "org.usir.dm", "state_key": "", "content": {"v": 1}},
    ]
    body = {"invite": [bob.user_id], "is_direct": True, "initial_state": initial}
    dm = alice.ok("POST", "/_matrix/client/v3/createRoom", body)["room_id"]
    bob.until(
        "另一台服务器收到私聊的邀请",
        lambda answer: answer.get("rooms", {}).get("invite", {}).get(dm),
    )
    bob.join(dm, hs1.name)
    exchange(alice, bob, dm, "私聊", "first")
    for sender, reader in ((alice, bob), (bob, alice)):
        text = secrets.token_hex(8)
        messages = {reader.user_id: {reader.device_id: secret_text(text)}}
        path = f"/_matrix/client/v3/sendToDevice/m.room.encrypted/{text}"
        sender.ok("PUT", path, {"messages": messages})
        reader.until(
            "直接发给另一台服务器上的设备的密钥消息",
            lambda answer, text=text: (
                any(
                    event["content"].get("ciphertext") == text
                    for event in answer.get("to_device", {}).get("events", [])
                )
                or None
            ),
        )
    passed("两台服务器上的人开了私聊，双方的消息和设备之间的密钥消息都送得到")

    body = {"v": 1, "name": "两台服务器", "join_mode": "open"}
    space = alice.ok("POST", "/_usir/client/v1/communities", body)["space_id"]
    query = f"server_name={q(hs1.name)}&space_id={q(space)}"
    preview = bob.ok("GET", f"/_usir/client/v1/communities/preview?{query}")
    check(preview["name"] == "两台服务器", "经自己的服务器预览另一台上的社群，名字不对")
    channel = first_channel(alice, space)
    bob.join(space, hs1.name)
    bob.join(channel, hs1.name)
    exchange(alice, bob, channel, "社群", "first")
    data = secrets.token_bytes(20_000)
    path = "/_matrix/media/v3/upload?filename=file"
    uri = (
        SERVERS[alice.server]
        .ask("POST", path, data, Authorization=f"Bearer {alice.token}")
        .json["content_uri"]
    )
    path = f"/_matrix/client/v1/media/download/{uri.removeprefix('mxc://')}"
    check(bob.raw("GET", path).body == data, "从自己的服务器取到的另一台上的文件不一样")
    passed("另一台服务器上的人预览、加入社群，双方在频道里收发消息，取得到对方的文件")

    for way in range(len(WAYS)):
        relays(alice, bob, (way, (way + 1) % len(WAYS)))
    passed(
        "一头经自己服务器的中继发，另一头经对方服务器的中继收，UDP 3478、TCP 3478、TCP 443 都行；"
        "两个中继都不转发到里面的地址"
    )

    for server in (hs1, hs2):
        closed(server)
    passed("从外面只连得到 TCP 80、443、3478；换着写法也访问不到 /_synapse/admin")
    for server in (hs1, hs2):
        used_up(server)
    state.update(alice=asdict(alice), bob=asdict(bob), dm=dm, channel=channel)


def first_channel(owner: Phone, space: str) -> str:
    """The room of the first channel that the server makes for a new community."""
    deadline = time.monotonic() + WAIT_S
    while time.monotonic() < deadline:
        rooms = [
            event["state_key"]
            for event in owner.ok("GET", f"/_matrix/client/v3/rooms/{q(space)}/state")
            if event["type"] == "m.space.child" and event["content"].get("via")
        ]
        joined = owner.ok("GET", "/_matrix/client/v3/joined_rooms")["joined_rooms"]
        for room in rooms:
            if room in joined:
                return str(room)
        time.sleep(0.5)
    sys.exit("没通过 新的社群没有频道")


def step_other(_: dict[str, Any]) -> None:
    method, path, body = CHALLENGE
    for server in SERVERS.values():
        for _ in range(10):  # the address that used up its share would get one or two
            status = server.ask(method, path, body, patient=False).status
            check(status == 200, f"{server.name} 把两个地址算成了一个：{status}")
    passed("一个地址问得太多被拒绝，自称别的地址也没有用；同时另一个地址不受影响")


def step_away(state: dict[str, Any]) -> None:
    alice = Phone(**state["alice"])
    alice.write(state["dm"], "m.room.encrypted", secret_text("while away"))
    state["alice"] = asdict(alice)
    passed("另一台服务器不在的时候，照样发得出消息")


def step_moved(state: dict[str, Any]) -> None:
    alice, bob = Phone(**state["alice"]), Phone(**state["bob"])
    bob.write(state["dm"], "m.room.encrypted", secret_text("moved"))
    alice.reads(state["dm"], "moved", "搬家以后发的消息")
    bob.reads(state["dm"], "while away", "搬家的时候对方发的消息", AWAY_WAIT_S)
    exchange(alice, bob, state["dm"], "私聊", "after")
    exchange(alice, bob, state["channel"], "社群", "after")
    state.update(alice=asdict(alice), bob=asdict(bob))
    passed("搬家以后设备还登录着，这段时间里对方发的消息收得到，私聊和社群里照常收发")


def main() -> None:
    steps = {"first": step_first, "other": step_other, "away": step_away, "moved": step_moved}
    parser = argparse.ArgumentParser(description="the outside of two_servers.sh")
    parser.add_argument("step", choices=steps)
    parser.add_argument("--ca", type=Path, required=True)
    parser.add_argument("servers", nargs=2)
    args = parser.parse_args()
    SERVERS.update({name: Server(name, args.ca) for name in args.servers})
    state = json.loads(sys.stdin.read() or "{}")
    steps[args.step](state)
    print(json.dumps(state))


if __name__ == "__main__":
    main()
